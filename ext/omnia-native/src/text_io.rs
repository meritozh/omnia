//! macOS cross-app text capture, in-place Pinyin replacement, and dictation insertion.
//!
//! Strategy:
//! - Reading for Pinyin conversion:
//!   1. If the focused element has a non-empty `AXSelectedText`, convert that selection.
//!   2. Otherwise read `AXValue` + `AXSelectedTextRange` and extract the active
//!      ASCII/Pinyin segment before the caret (back to the previous newline or CJK character).
//!   3. Fallback: use the passive typed ASCII buffer tracked by the event tap (for
//!      terminals, Electron canvases, or apps that don't expose `AXValue`).
//! - Writing / Replacement:
//!   - For `AxRange` / `Selection`: set `AXSelectedTextRange` (when applicable) and
//!     try direct `AXSelectedText` replacement; if the target app ignores AX writes
//!     (common in Electron/Chromium), fall back to clipboard-preserving `Cmd+V`.
//!   - For `TypedBuffer`: select backward `char_count` chars via `Shift+Left` and paste.
//!   - For voice dictation: clipboard-preserving `Cmd+V` (fast, universal, Cmd+Z undoable).

use std::{
    process::{Command, Stdio},
    thread,
    time::Duration,
};

#[derive(Debug, Clone)]
pub enum CaptureStrategy {
    /// User had explicitly highlighted text in the focused control.
    Selection,
    /// Extracted a UTF-16 range before the caret from `AXValue`.
    AxRange { location: isize, length: isize },
    /// Captured via the passive event-tap ASCII buffer.
    TypedBuffer { char_count: usize },
}

#[derive(Debug, Clone)]
pub struct CapturedText {
    pub text: String,
    pub strategy: CaptureStrategy,
}

/// Given a text field's full contents and a UTF-16 caret position, extracts the
/// trailing ASCII/Pinyin clause right before the caret.
///
/// Returns `(utf16_start, utf16_len, slice)` if a convertible segment exists.
pub fn extract_pinyin_segment_before_cursor(
    full_text: &str,
    cursor_utf16: usize,
) -> Option<(usize, usize, String)> {
    // Convert UTF-16 cursor offset to a UTF-8 byte boundary.
    let mut utf16_seen = 0usize;
    let mut cursor_byte = full_text.len();
    for (byte_idx, ch) in full_text.char_indices() {
        if utf16_seen >= cursor_utf16 {
            cursor_byte = byte_idx;
            break;
        }
        utf16_seen += ch.len_utf16();
    }

    let before = &full_text[..cursor_byte];
    if before.trim().is_empty() {
        return None;
    }

    // Walk backward from the caret until hitting a newline or CJK character.
    let mut start_byte = 0usize;
    for (byte_idx, ch) in before.char_indices().rev() {
        if ch == '\n' || ch == '\r' || is_cjk_boundary(ch) {
            start_byte = byte_idx + ch.len_utf8();
            break;
        }
    }

    let raw_slice = &before[start_byte..];
    // Preserve leading whitespace right after a CJK boundary or newline so
    // replacing the Pinyin doesn't eat intentional spacing.
    let trimmed_leading_bytes = raw_slice.len() - raw_slice.trim_start_matches([' ', '\t']).len();
    let final_start_byte = start_byte + trimmed_leading_bytes;
    let segment = &before[final_start_byte..];

    if segment.trim().is_empty() {
        return None;
    }
    // Must contain at least one ASCII letter to be worth sending for Pinyin conversion.
    if !segment.chars().any(|c| c.is_ascii_alphabetic()) {
        return None;
    }

    let utf16_start: usize = full_text[..final_start_byte]
        .chars()
        .map(char::len_utf16)
        .sum();
    let utf16_len: usize = segment.chars().map(char::len_utf16).sum();

    Some((utf16_start, utf16_len, segment.to_owned()))
}

fn is_cjk_boundary(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF   // CJK Unified Ideographs
        | 0x3400..=0x4DBF // CJK Extension A
        | 0x3000..=0x303F // CJK Symbols & Punctuation (。、，「」…)
        | 0xFF01..=0xFF1F // Fullwidth punctuation (！，？：；…)
    )
}

/// Captures the target Pinyin text in the currently focused macOS app.
pub fn capture_pinyin_target(fallback_typed: &str) -> Result<CapturedText, String> {
    #[cfg(target_os = "macos")]
    {
        if let Some(captured) = macos::capture_via_ax() {
            return Ok(captured);
        }
    }

    let fallback_trimmed = fallback_typed.trim_start_matches([' ', '\t']);
    if !fallback_trimmed.trim().is_empty()
        && fallback_trimmed.chars().any(|c| c.is_ascii_alphabetic())
    {
        return Ok(CapturedText {
            text: fallback_trimmed.to_owned(),
            strategy: CaptureStrategy::TypedBuffer {
                char_count: fallback_trimmed.chars().count(),
            },
        });
    }

    Err("光标前未检测到可转换的拼音（也可以先选中一段拼音再短按快捷键）".to_owned())
}

/// Replaces the previously captured Pinyin segment with converted Hanzi text.
pub fn replace_captured_text(
    captured: &CapturedText,
    replacement: &str,
    restore_clipboard: bool,
) -> Result<(), String> {
    if replacement.is_empty() {
        return Ok(());
    }

    #[cfg(target_os = "macos")]
    {
        match &captured.strategy {
            CaptureStrategy::Selection => {
                if macos::set_ax_selected_text(replacement) {
                    return Ok(());
                }
                return paste_via_clipboard(replacement, restore_clipboard);
            }
            CaptureStrategy::AxRange { location, length } => {
                if macos::select_and_replace_ax_range(*location, *length, replacement) {
                    return Ok(());
                }
                // If AX set selection succeeded, Cmd+V will overwrite it cleanly.
                if macos::set_ax_selected_range(*location, *length) {
                    thread::sleep(Duration::from_millis(18));
                    return paste_via_clipboard(replacement, restore_clipboard);
                }
                // Ultimate fallback: select backward char-by-char and paste.
                let chars = captured.text.chars().count();
                macos::select_backward_chars(chars);
                thread::sleep(Duration::from_millis(20));
                return paste_via_clipboard(replacement, restore_clipboard);
            }
            CaptureStrategy::TypedBuffer { char_count } => {
                macos::select_backward_chars(*char_count);
                thread::sleep(Duration::from_millis(24));
                return paste_via_clipboard(replacement, restore_clipboard);
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (captured, replacement, restore_clipboard);
        Ok(())
    }
}

/// Inserts transcribed voice text at the active cursor position via clipboard-safe `Cmd+V`.
pub fn insert_text_at_cursor(text: &str, restore_clipboard: bool) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    paste_via_clipboard(text, restore_clipboard)
}

fn read_clipboard_string() -> Option<String> {
    let out = Command::new("/usr/bin/pbpaste").output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

pub fn write_clipboard_string(text: &str) -> Result<(), String> {
    let mut child = Command::new("/usr/bin/pbcopy")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to spawn pbcopy: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| format!("Failed to write clipboard: {e}"))?;
    }
    let status = child
        .wait()
        .map_err(|e| format!("Failed waiting for pbcopy: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("pbcopy returned non-zero status".to_owned())
    }
}

fn paste_via_clipboard(text: &str, restore_clipboard: bool) -> Result<(), String> {
    let previous = if restore_clipboard {
        read_clipboard_string()
    } else {
        None
    };

    write_clipboard_string(text)?;
    thread::sleep(Duration::from_millis(16));

    #[cfg(target_os = "macos")]
    macos::post_cmd_v();

    if let Some(prev) = previous {
        let injected = text.to_owned();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(240));
            // Only restore if the user hasn't copied something else in the meantime.
            if read_clipboard_string().as_deref() == Some(injected.as_str()) {
                let _ = write_clipboard_string(&prev);
            }
        });
    }

    Ok(())
}

#[cfg(target_os = "macos")]
mod macos {
    use std::{
        ffi::{CString, c_char, c_void},
        ptr,
        thread,
        time::Duration,
    };

    use super::{CaptureStrategy, CapturedText, extract_pinyin_segment_before_cursor};

    type CFTypeRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFAllocatorRef = *const c_void;
    type AXUIElementRef = *const c_void;
    type AXValueRef = *const c_void;
    type AXError = i32;
    type CGEventRef = *mut c_void;
    type CGEventSourceRef = *const c_void;
    type CGKeyCode = u16;
    type CGEventFlags = u64;

    const K_AX_ERROR_SUCCESS: AXError = 0;
    const K_AX_VALUE_CF_RANGE_TYPE: u32 = 4;
    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const K_CG_HID_EVENT_TAP: u32 = 0;
    const K_CG_EVENT_FLAG_MASK_COMMAND: CGEventFlags = 0x0010_0000;
    const K_CG_EVENT_FLAG_MASK_SHIFT: CGEventFlags = 0x0002_0000;
    const K_VK_ANSI_V: CGKeyCode = 0x09;
    const K_VK_LEFT_ARROW: CGKeyCode = 0x7B;

    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    struct CFRange {
        location: isize,
        length: isize,
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXUIElementCreateSystemWide() -> AXUIElementRef;
        fn AXUIElementCopyAttributeValue(
            element: AXUIElementRef,
            attribute: CFStringRef,
            value: *mut CFTypeRef,
        ) -> AXError;
        fn AXUIElementSetAttributeValue(
            element: AXUIElementRef,
            attribute: CFStringRef,
            value: CFTypeRef,
        ) -> AXError;
        fn AXValueCreate(value_type: u32, value_ptr: *const c_void) -> AXValueRef;
        fn AXValueGetValue(
            value: AXValueRef,
            value_type: u32,
            value_ptr: *mut c_void,
        ) -> bool;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFAllocatorDefault: CFAllocatorRef;
        fn CFRelease(cf: CFTypeRef);
        fn CFGetTypeID(cf: CFTypeRef) -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFStringCreateWithCString(
            alloc: CFAllocatorRef,
            c_str: *const c_char,
            encoding: u32,
        ) -> CFStringRef;
        fn CFStringGetLength(the_string: CFStringRef) -> isize;
        fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
        fn CFStringGetCString(
            the_string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: isize,
            encoding: u32,
        ) -> bool;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreateKeyboardEvent(
            source: CGEventSourceRef,
            virtual_key: CGKeyCode,
            key_down: bool,
        ) -> CGEventRef;
        fn CGEventSetFlags(event: CGEventRef, flags: CGEventFlags);
        fn CGEventPost(tap: u32, event: CGEventRef);
    }

    struct CfGuard(CFTypeRef);
    impl Drop for CfGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) };
            }
        }
    }

    fn cf_str(s: &str) -> Option<CfGuard> {
        let c = CString::new(s).ok()?;
        let ptr = unsafe {
            CFStringCreateWithCString(kCFAllocatorDefault, c.as_ptr(), K_CF_STRING_ENCODING_UTF8)
        };
        if ptr.is_null() {
            None
        } else {
            Some(CfGuard(ptr))
        }
    }

    fn cf_to_string(cf: CFTypeRef) -> Option<String> {
        if cf.is_null() {
            return None;
        }
        unsafe {
            if CFGetTypeID(cf) != CFStringGetTypeID() {
                return None;
            }
            let len = CFStringGetLength(cf);
            let max_size = CFStringGetMaximumSizeForEncoding(len, K_CF_STRING_ENCODING_UTF8) + 1;
            let mut buf = vec![0u8; max_size.max(1) as usize];
            if CFStringGetCString(
                cf,
                buf.as_mut_ptr() as *mut c_char,
                max_size,
                K_CF_STRING_ENCODING_UTF8,
            ) {
                let nul_pos = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                String::from_utf8(buf[..nul_pos].to_vec()).ok()
            } else {
                None
            }
        }
    }

    fn focused_element() -> Option<CfGuard> {
        let sys = unsafe { AXUIElementCreateSystemWide() };
        if sys.is_null() {
            return None;
        }
        let _sys_guard = CfGuard(sys);
        let attr = cf_str("AXFocusedUIElement")?;
        let mut focused: CFTypeRef = ptr::null();
        let err = unsafe { AXUIElementCopyAttributeValue(sys, attr.0, &mut focused) };
        if err == K_AX_ERROR_SUCCESS && !focused.is_null() {
            Some(CfGuard(focused))
        } else {
            None
        }
    }

    fn copy_attr_string(el: AXUIElementRef, attr_name: &str) -> Option<String> {
        let attr = cf_str(attr_name)?;
        let mut val: CFTypeRef = ptr::null();
        let err = unsafe { AXUIElementCopyAttributeValue(el, attr.0, &mut val) };
        if err != K_AX_ERROR_SUCCESS || val.is_null() {
            return None;
        }
        let guard = CfGuard(val);
        cf_to_string(guard.0)
    }

    fn copy_selected_range(el: AXUIElementRef) -> Option<CFRange> {
        let attr = cf_str("AXSelectedTextRange")?;
        let mut val: CFTypeRef = ptr::null();
        let err = unsafe { AXUIElementCopyAttributeValue(el, attr.0, &mut val) };
        if err != K_AX_ERROR_SUCCESS || val.is_null() {
            return None;
        }
        let guard = CfGuard(val);
        let mut range = CFRange::default();
        let ok = unsafe {
            AXValueGetValue(
                guard.0,
                K_AX_VALUE_CF_RANGE_TYPE,
                &mut range as *mut CFRange as *mut c_void,
            )
        };
        if ok && range.location >= 0 && range.length >= 0 {
            Some(range)
        } else {
            None
        }
    }

    pub fn capture_via_ax() -> Option<CapturedText> {
        let el = focused_element()?;

        // 1. Explicit text selection always takes priority.
        if let Some(selected) = copy_attr_string(el.0, "AXSelectedText") {
            if !selected.trim().is_empty() {
                return Some(CapturedText {
                    text: selected,
                    strategy: CaptureStrategy::Selection,
                });
            }
        }

        // 2. Extract trailing Pinyin clause before the caret from AXValue.
        let full_text = copy_attr_string(el.0, "AXValue")?;
        let range = copy_selected_range(el.0)?;
        if range.length > 0 {
            return None;
        }
        let (start, len, segment) =
            extract_pinyin_segment_before_cursor(&full_text, range.location as usize)?;
        Some(CapturedText {
            text: segment,
            strategy: CaptureStrategy::AxRange {
                location: start as isize,
                length: len as isize,
            },
        })
    }

    pub fn set_ax_selected_range(location: isize, length: isize) -> bool {
        let Some(el) = focused_element() else {
            return false;
        };
        let Some(attr) = cf_str("AXSelectedTextRange") else {
            return false;
        };
        let range = CFRange { location, length };
        let ax_val = unsafe {
            AXValueCreate(
                K_AX_VALUE_CF_RANGE_TYPE,
                &range as *const CFRange as *const c_void,
            )
        };
        if ax_val.is_null() {
            return false;
        }
        let guard = CfGuard(ax_val);
        unsafe { AXUIElementSetAttributeValue(el.0, attr.0, guard.0) == K_AX_ERROR_SUCCESS }
    }

    pub fn set_ax_selected_text(replacement: &str) -> bool {
        let Some(el) = focused_element() else {
            return false;
        };
        let Some(attr) = cf_str("AXSelectedText") else {
            return false;
        };
        let Some(val) = cf_str(replacement) else {
            return false;
        };
        unsafe { AXUIElementSetAttributeValue(el.0, attr.0, val.0) == K_AX_ERROR_SUCCESS }
    }

    pub fn select_and_replace_ax_range(location: isize, length: isize, replacement: &str) -> bool {
        if !set_ax_selected_range(location, length) {
            return false;
        }
        set_ax_selected_text(replacement)
    }

    pub fn post_cmd_v() {
        post_key(K_VK_ANSI_V, K_CG_EVENT_FLAG_MASK_COMMAND);
    }

    pub fn select_backward_chars(count: usize) {
        let clamped = count.min(260);
        for _ in 0..clamped {
            post_key(K_VK_LEFT_ARROW, K_CG_EVENT_FLAG_MASK_SHIFT);
            thread::sleep(Duration::from_micros(900));
        }
    }

    fn post_key(keycode: CGKeyCode, flags: CGEventFlags) {
        unsafe {
            let down = CGEventCreateKeyboardEvent(ptr::null(), keycode, true);
            if !down.is_null() {
                CGEventSetFlags(down, flags);
                CGEventPost(K_CG_HID_EVENT_TAP, down);
                CFRelease(down as CFTypeRef);
            }
            let up = CGEventCreateKeyboardEvent(ptr::null(), keycode, false);
            if !up.is_null() {
                CGEventSetFlags(up, flags);
                CGEventPost(K_CG_HID_EVENT_TAP, up);
                CFRelease(up as CFTypeRef);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_mixed_pinyin_after_chinese_prefix() {
        let text = "你好，zhe ban poster zai Figma li tiao hao le";
        let cursor_utf16: usize = text.chars().map(char::len_utf16).sum();
        let (start, len, seg) = extract_pinyin_segment_before_cursor(text, cursor_utf16).unwrap();
        assert_eq!(seg, "zhe ban poster zai Figma li tiao hao le");
        assert_eq!(start, 3); // "你好，" is 3 UTF-16 code units
        assert_eq!(len, seg.len());
    }

    #[test]
    fn extracts_current_line_after_newline_and_preserves_leading_space() {
        let text = "line 1\n  ni hao a";
        let cursor_utf16: usize = text.chars().map(char::len_utf16).sum();
        let (start, len, seg) = extract_pinyin_segment_before_cursor(text, cursor_utf16).unwrap();
        assert_eq!(seg, "ni hao a");
        assert_eq!(start, 9); // "line 1\n  "
        assert_eq!(len, 8);
    }

    #[test]
    fn handles_utf16_surrogate_pair_emoji_before_pinyin() {
        let text = "😀 nihao";
        let cursor_utf16: usize = text.chars().map(char::len_utf16).sum();
        let (start, len, seg) = extract_pinyin_segment_before_cursor(text, cursor_utf16).unwrap();
        assert_eq!(seg, "😀 nihao");
        assert_eq!(start, 0);
        assert_eq!(len, 2 + 1 + 5);
    }

    #[test]
    fn returns_none_when_only_chinese_or_punctuation() {
        let text = "今天天气很好！";
        let cursor_utf16: usize = text.chars().map(char::len_utf16).sum();
        assert!(extract_pinyin_segment_before_cursor(text, cursor_utf16).is_none());
    }
}
