//! Global macOS keyboard tap implementing the mutually-exclusive dual-mode
//! Right Option state machine:
//!
//! - Short press (< `hold_threshold_ms`, uncontaminated by other keys) -> `PinyinConvert`
//! - Hold (>= `hold_threshold_ms`, uncontaminated) -> `VoiceStart`, then release -> `VoiceStop`
//! - Press `Escape` while recording -> `VoiceCancel`
//! - Any other key combo (e.g. `Right Option + Space`) -> cancels both actions cleanly.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum TriggerKey {
    RightOption = 0,
    LeftOption = 1,
    RightCommand = 2,
}

impl TriggerKey {
    pub fn from_str(s: &str) -> Self {
        match s {
            "left_option" => Self::LeftOption,
            "right_command" => Self::RightCommand,
            _ => Self::RightOption,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::LeftOption,
            2 => Self::RightCommand,
            _ => Self::RightOption,
        }
    }

    pub fn keycode(self) -> u16 {
        match self {
            Self::RightOption => 0x3D,  // kVK_RightOption
            Self::LeftOption => 0x3A,   // kVK_Option
            Self::RightCommand => 0x36, // kVK_RightCommand
        }
    }

    pub fn modifier_mask(self) -> u64 {
        match self {
            Self::RightOption | Self::LeftOption => 0x0008_0000, // kCGEventFlagMaskAlternate
            Self::RightCommand => 0x0010_0000,                   // kCGEventFlagMaskCommand
        }
    }

    pub fn other_modifiers_mask(self) -> u64 {
        const SHIFT: u64 = 0x0002_0000;
        const CTRL: u64 = 0x0004_0000;
        const ALT: u64 = 0x0008_0000;
        const CMD: u64 = 0x0010_0000;
        match self {
            Self::RightOption | Self::LeftOption => SHIFT | CTRL | CMD,
            Self::RightCommand => SHIFT | CTRL | ALT,
        }
    }
}

#[derive(Debug, Clone)]
pub enum HotkeyAction {
    PinyinConvert { fallback_typed: String },
    VoiceStart,
    VoiceStop,
    VoiceCancel,
}

/// Core pure-Rust state machine so every transition is atomic and unit-testable.
#[derive(Debug, Default)]
pub struct DualModeState {
    pub is_down: bool,
    pub contaminated: bool,
    pub entered_voice: bool,
    pub press_id: u64,
    pub pressed_at: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseOutcome {
    None,
    PinyinConvert,
    VoiceStop,
}

impl DualModeState {
    /// Records trigger-key press down. Returns `Some(press_id)` when a hold timer should be scheduled.
    pub fn on_trigger_down(&mut self, now: Instant, has_other_modifiers: bool) -> Option<u64> {
        if self.is_down {
            return None;
        }
        self.press_id = self.press_id.wrapping_add(1);
        self.is_down = true;
        self.entered_voice = false;
        self.contaminated = has_other_modifiers;
        self.pressed_at = Some(now);
        if has_other_modifiers {
            None
        } else {
            Some(self.press_id)
        }
    }

    /// Fires when the hold timer elapses for `timer_press_id`.
    /// Returns `true` iff this press cleanly transitions into Voice Recording.
    pub fn on_hold_timer(&mut self, timer_press_id: u64) -> bool {
        if self.is_down
            && self.press_id == timer_press_id
            && !self.contaminated
            && !self.entered_voice
        {
            self.entered_voice = true;
            true
        } else {
            false
        }
    }

    /// Called when any non-trigger key is pressed down while the trigger may be held.
    /// Returns `true` if Escape canceled an active voice recording.
    pub fn on_other_key_down(&mut self, is_escape: bool) -> bool {
        if !self.is_down {
            return false;
        }
        if self.entered_voice && is_escape {
            self.entered_voice = false;
            self.contaminated = true;
            return true;
        }
        if !self.entered_voice {
            self.contaminated = true;
        }
        false
    }

    /// Records trigger-key release. Guaranteed never to emit both VoiceStop and PinyinConvert.
    pub fn on_trigger_up(&mut self, now: Instant) -> ReleaseOutcome {
        if !self.is_down {
            return ReleaseOutcome::None;
        }
        self.is_down = false;
        self.press_id = self.press_id.wrapping_add(1);
        let was_voice = self.entered_voice;
        let was_contaminated = self.contaminated;
        let elapsed = self
            .pressed_at
            .take()
            .map(|t| now.saturating_duration_since(t))
            .unwrap_or_default();
        self.entered_voice = false;
        self.contaminated = false;

        if was_voice {
            ReleaseOutcome::VoiceStop
        } else if !was_contaminated && elapsed >= Duration::from_millis(15) {
            ReleaseOutcome::PinyinConvert
        } else {
            ReleaseOutcome::None
        }
    }
}

pub struct HotkeyController {
    enabled: Arc<AtomicBool>,
    hold_threshold_ms: Arc<AtomicU32>,
    trigger_key: Arc<AtomicU8>,
    tap_active: Arc<AtomicBool>,
    typed_buffer: Arc<Mutex<String>>,
    press_state: Arc<Mutex<DualModeState>>,
}

impl HotkeyController {
    pub fn start(
        enabled: bool,
        hold_threshold_ms: u32,
        trigger_key: TriggerKey,
        action_tx: mpsc::Sender<HotkeyAction>,
    ) -> Arc<Self> {
        let ctrl = Arc::new(Self {
            enabled: Arc::new(AtomicBool::new(enabled)),
            hold_threshold_ms: Arc::new(AtomicU32::new(hold_threshold_ms)),
            trigger_key: Arc::new(AtomicU8::new(trigger_key as u8)),
            tap_active: Arc::new(AtomicBool::new(false)),
            typed_buffer: Arc::new(Mutex::new(String::new())),
            press_state: Arc::new(Mutex::new(DualModeState::default())),
        });

        #[cfg(target_os = "macos")]
        {
            let bg = Arc::clone(&ctrl);
            thread::Builder::new()
                .name("omnia-hotkey-tap".into())
                .spawn(move || macos::run_event_tap_supervisor(bg, action_tx))
                .expect("failed to spawn omnia-hotkey-tap thread");
        }

        #[cfg(not(target_os = "macos"))]
        {
            let _ = action_tx;
        }

        ctrl
    }

    pub fn update_settings(&self, enabled: bool, hold_threshold_ms: u32, trigger_key: TriggerKey) {
        self.enabled.store(enabled, Ordering::Relaxed);
        self.hold_threshold_ms
            .store(hold_threshold_ms.clamp(250, 3000), Ordering::Relaxed);
        self.trigger_key.store(trigger_key as u8, Ordering::Relaxed);
    }

    pub fn is_tap_active(&self) -> bool {
        self.tap_active.load(Ordering::Relaxed)
    }

    pub fn is_holding_for_voice(&self) -> Option<(u64, u32)> {
        let guard = self.press_state.lock().ok()?;
        if guard.is_down && !guard.contaminated && !guard.entered_voice {
            let elapsed = guard.pressed_at?.elapsed().as_millis() as u64;
            let threshold = self.hold_threshold_ms.load(Ordering::Relaxed);
            return Some((elapsed, threshold));
        }
        None
    }

    pub fn clear_typed_buffer(&self) {
        if let Ok(mut buf) = self.typed_buffer.lock() {
            buf.clear();
        }
    }

    pub fn take_typed_buffer(&self) -> String {
        self.typed_buffer
            .lock()
            .map(|buf| buf.clone())
            .unwrap_or_default()
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::{
        ffi::c_void,
        ptr,
        sync::{Arc, atomic::Ordering, mpsc},
        thread,
        time::{Duration, Instant},
    };

    use super::{HotkeyAction, HotkeyController, ReleaseOutcome, TriggerKey};

    type CFMachPortRef = *mut c_void;
    type CFRunLoopSourceRef = *mut c_void;
    type CFRunLoopRef = *mut c_void;
    type CFStringRef = *const c_void;
    type CFAllocatorRef = *const c_void;
    type CGEventTapProxy = *mut c_void;
    type CGEventRef = *mut c_void;
    type CGEventType = u32;
    type CGEventMask = u64;
    type CGEventFlags = u64;

    const K_CG_SESSION_EVENT_TAP: u32 = 1;
    const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
    const K_CG_EVENT_TAP_OPTION_LISTEN_ONLY: u32 = 1;

    const K_CG_EVENT_LEFT_MOUSE_DOWN: CGEventType = 1;
    const K_CG_EVENT_RIGHT_MOUSE_DOWN: CGEventType = 3;
    const K_CG_EVENT_KEY_DOWN: CGEventType = 10;
    const K_CG_EVENT_FLAGS_CHANGED: CGEventType = 12;
    const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: CGEventType = 0xFFFF_FFFE;
    const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: CGEventType = 0xFFFF_FFFF;

    const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;
    const K_VK_RETURN: u16 = 0x24;
    const K_VK_TAB: u16 = 0x30;
    const K_VK_DELETE: u16 = 0x33;
    const K_VK_ESCAPE: u16 = 0x35;
    const K_VK_LEFT_ARROW: u16 = 0x7B;
    const K_VK_RIGHT_ARROW: u16 = 0x7C;
    const K_VK_DOWN_ARROW: u16 = 0x7D;
    const K_VK_UP_ARROW: u16 = 0x7E;

    const K_CG_FLAG_CMD: CGEventFlags = 0x0010_0000;
    const K_CG_FLAG_CTRL: CGEventFlags = 0x0004_0000;
    const K_CG_FLAG_ALT: CGEventFlags = 0x0008_0000;

    type CGEventTapCallBack = unsafe extern "C" fn(
        proxy: CGEventTapProxy,
        event_type: CGEventType,
        event: CGEventRef,
        user_info: *mut c_void,
    ) -> CGEventRef;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventTapCreate(
            tap: u32,
            place: u32,
            options: u32,
            events_of_interest: CGEventMask,
            callback: CGEventTapCallBack,
            user_info: *mut c_void,
        ) -> CFMachPortRef;
        fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
        fn CGEventGetFlags(event: CGEventRef) -> CGEventFlags;
        fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
        fn CGEventKeyboardGetUnicodeString(
            event: CGEventRef,
            max_string_length: usize,
            actual_string_length: *mut usize,
            unicode_string: *mut u16,
        );
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFAllocatorDefault: CFAllocatorRef;
        static kCFRunLoopCommonModes: CFStringRef;
        fn CFMachPortCreateRunLoopSource(
            allocator: CFAllocatorRef,
            port: CFMachPortRef,
            order: isize,
        ) -> CFRunLoopSourceRef;
        fn CFRunLoopGetCurrent() -> CFRunLoopRef;
        fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
        fn CFRunLoopRun();
        fn CFRelease(cf: *const c_void);
    }

    struct TapContext {
        ctrl: Arc<HotkeyController>,
        action_tx: mpsc::Sender<HotkeyAction>,
        tap_port: CFMachPortRef,
    }

    pub fn run_event_tap_supervisor(
        ctrl: Arc<HotkeyController>,
        action_tx: mpsc::Sender<HotkeyAction>,
    ) {
        let mask: CGEventMask = (1 << K_CG_EVENT_FLAGS_CHANGED)
            | (1 << K_CG_EVENT_KEY_DOWN)
            | (1 << K_CG_EVENT_LEFT_MOUSE_DOWN)
            | (1 << K_CG_EVENT_RIGHT_MOUSE_DOWN);

        loop {
            // Wait until Accessibility permission is available so CGEventTapCreate succeeds.
            if !crate::permissions::is_accessibility_trusted() {
                ctrl.tap_active.store(false, Ordering::Relaxed);
                thread::sleep(Duration::from_millis(800));
                continue;
            }

            let ctx = Box::new(TapContext {
                ctrl: Arc::clone(&ctrl),
                action_tx: action_tx.clone(),
                tap_port: ptr::null_mut(),
            });
            let ctx_ptr = Box::into_raw(ctx);

            let tap = unsafe {
                CGEventTapCreate(
                    K_CG_SESSION_EVENT_TAP,
                    K_CG_HEAD_INSERT_EVENT_TAP,
                    K_CG_EVENT_TAP_OPTION_LISTEN_ONLY,
                    mask,
                    event_tap_callback,
                    ctx_ptr as *mut c_void,
                )
            };

            if tap.is_null() {
                unsafe { drop(Box::from_raw(ctx_ptr)) };
                ctrl.tap_active.store(false, Ordering::Relaxed);
                thread::sleep(Duration::from_secs(1));
                continue;
            }

            unsafe {
                (*ctx_ptr).tap_port = tap;
                let source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, tap, 0);
                if source.is_null() {
                    CFRelease(tap as *const c_void);
                    drop(Box::from_raw(ctx_ptr));
                    ctrl.tap_active.store(false, Ordering::Relaxed);
                    thread::sleep(Duration::from_secs(1));
                    continue;
                }
                let rl = CFRunLoopGetCurrent();
                CFRunLoopAddSource(rl, source, kCFRunLoopCommonModes);
                CGEventTapEnable(tap, true);
                ctrl.tap_active.store(true, Ordering::Relaxed);
                CFRunLoopRun();
                ctrl.tap_active.store(false, Ordering::Relaxed);
                CFRelease(source as *const c_void);
                CFRelease(tap as *const c_void);
                drop(Box::from_raw(ctx_ptr));
            }
            thread::sleep(Duration::from_secs(1));
        }
    }

    unsafe extern "C" fn event_tap_callback(
        _proxy: CGEventTapProxy,
        event_type: CGEventType,
        event: CGEventRef,
        user_info: *mut c_void,
    ) -> CGEventRef {
        if user_info.is_null() || event.is_null() {
            return event;
        }
        let ctx = unsafe { &*(user_info as *const TapContext) };

        if event_type == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT
            || event_type == K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT
        {
            if !ctx.tap_port.is_null() {
                unsafe { CGEventTapEnable(ctx.tap_port, true) };
            }
            return event;
        }

        match event_type {
            K_CG_EVENT_LEFT_MOUSE_DOWN | K_CG_EVENT_RIGHT_MOUSE_DOWN => {
                ctx.ctrl.clear_typed_buffer();
            }
            K_CG_EVENT_FLAGS_CHANGED => {
                handle_flags_changed(ctx, event);
            }
            K_CG_EVENT_KEY_DOWN => {
                handle_key_down(ctx, event);
            }
            _ => {}
        }

        event
    }

    fn handle_flags_changed(ctx: &TapContext, event: CGEventRef) {
        if !ctx.ctrl.enabled.load(Ordering::Relaxed) {
            return;
        }

        let keycode = unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) } as u16;
        let flags = unsafe { CGEventGetFlags(event) };
        let trigger = TriggerKey::from_u8(ctx.ctrl.trigger_key.load(Ordering::Relaxed));

        if keycode != trigger.keycode() {
            // Another modifier was toggled while trigger key is held -> contaminate.
            if let Ok(mut st) = ctx.ctrl.press_state.lock() {
                st.on_other_key_down(false);
            }
            return;
        }

        let is_pressed = (flags & trigger.modifier_mask()) != 0;
        let has_others = (flags & trigger.other_modifiers_mask()) != 0;
        let now = Instant::now();

        if is_pressed {
            let scheduled = ctx
                .ctrl
                .press_state
                .lock()
                .ok()
                .and_then(|mut st| st.on_trigger_down(now, has_others));

            if let Some(press_id) = scheduled {
                let threshold_ms = ctx.ctrl.hold_threshold_ms.load(Ordering::Relaxed);
                let press_state = Arc::clone(&ctx.ctrl.press_state);
                let tx = ctx.action_tx.clone();
                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(threshold_ms as u64));
                    let should_start = press_state
                        .lock()
                        .map(|mut st| st.on_hold_timer(press_id))
                        .unwrap_or(false);
                    if should_start {
                        let _ = tx.send(HotkeyAction::VoiceStart);
                    }
                });
            }
        } else {
            let outcome = ctx
                .ctrl
                .press_state
                .lock()
                .map(|mut st| st.on_trigger_up(now))
                .unwrap_or(ReleaseOutcome::None);

            match outcome {
                ReleaseOutcome::VoiceStop => {
                    let _ = ctx.action_tx.send(HotkeyAction::VoiceStop);
                }
                ReleaseOutcome::PinyinConvert => {
                    let fallback_typed = ctx.ctrl.take_typed_buffer();
                    let _ = ctx
                        .action_tx
                        .send(HotkeyAction::PinyinConvert { fallback_typed });
                }
                ReleaseOutcome::None => {}
            }
        }
    }

    fn handle_key_down(ctx: &TapContext, event: CGEventRef) {
        let keycode = unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) } as u16;
        let flags = unsafe { CGEventGetFlags(event) };

        // Notify dual-mode press state (handles Escape cancel or combo contamination).
        let canceled_voice = ctx
            .ctrl
            .press_state
            .lock()
            .map(|mut st| st.on_other_key_down(keycode == K_VK_ESCAPE))
            .unwrap_or(false);
        if canceled_voice {
            let _ = ctx.action_tx.send(HotkeyAction::VoiceCancel);
            return;
        }

        // Maintain passive ASCII buffer for apps without AXValue support.
        if (flags & (K_CG_FLAG_CMD | K_CG_FLAG_CTRL | K_CG_FLAG_ALT)) != 0 {
            ctx.ctrl.clear_typed_buffer();
            return;
        }

        match keycode {
            K_VK_RETURN | K_VK_TAB | K_VK_ESCAPE | K_VK_LEFT_ARROW | K_VK_RIGHT_ARROW
            | K_VK_UP_ARROW | K_VK_DOWN_ARROW => {
                ctx.ctrl.clear_typed_buffer();
            }
            K_VK_DELETE => {
                if let Ok(mut buf) = ctx.ctrl.typed_buffer.lock() {
                    buf.pop();
                }
            }
            _ => {
                let mut units = [0u16; 8];
                let mut actual = 0usize;
                unsafe {
                    CGEventKeyboardGetUnicodeString(
                        event,
                        units.len(),
                        &mut actual,
                        units.as_mut_ptr(),
                    );
                }
                if actual > 0 {
                    if let Ok(s) = String::from_utf16(&units[..actual.min(units.len())]) {
                        if s.chars().all(|c| c.is_ascii() && !c.is_ascii_control()) {
                            if let Ok(mut buf) = ctx.ctrl.typed_buffer.lock() {
                                buf.push_str(&s);
                                if buf.len() > 240 {
                                    let drain = buf.len() - 240;
                                    buf.drain(..drain);
                                }
                            }
                        } else {
                            ctx.ctrl.clear_typed_buffer();
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_press_triggers_only_pinyin_and_cancels_timer() {
        let mut st = DualModeState::default();
        let t0 = Instant::now();
        let id = st.on_trigger_down(t0, false).unwrap();

        // User releases after 120ms (< 1000ms).
        let outcome = st.on_trigger_up(t0 + Duration::from_millis(120));
        assert_eq!(outcome, ReleaseOutcome::PinyinConvert);

        // Hold timer firing later MUST NOT enter voice mode.
        assert!(!st.on_hold_timer(id));
    }

    #[test]
    fn long_hold_triggers_only_voice_and_never_pinyin() {
        let mut st = DualModeState::default();
        let t0 = Instant::now();
        let id = st.on_trigger_down(t0, false).unwrap();

        // Hold timer fires at 1000ms.
        assert!(st.on_hold_timer(id));

        // Releasing emits VoiceStop, never PinyinConvert.
        let outcome = st.on_trigger_up(t0 + Duration::from_millis(2400));
        assert_eq!(outcome, ReleaseOutcome::VoiceStop);
    }

    #[test]
    fn combo_key_contaminates_short_press_and_hold() {
        let mut st = DualModeState::default();
        let t0 = Instant::now();
        let id = st.on_trigger_down(t0, false).unwrap();

        // User presses another key (e.g. Right Option + Space).
        assert!(!st.on_other_key_down(false));
        assert!(!st.on_hold_timer(id));
        assert_eq!(st.on_trigger_up(t0 + Duration::from_millis(200)), ReleaseOutcome::None);
    }

    #[test]
    fn escape_cancels_active_voice_recording() {
        let mut st = DualModeState::default();
        let t0 = Instant::now();
        let id = st.on_trigger_down(t0, false).unwrap();
        assert!(st.on_hold_timer(id));

        // Pressing Escape during voice recording cancels it cleanly.
        assert!(st.on_other_key_down(true));
        // Subsequent release of Right Option does nothing.
        assert_eq!(st.on_trigger_up(t0 + Duration::from_millis(1600)), ReleaseOutcome::None);
    }
}
