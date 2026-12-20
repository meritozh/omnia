//! macOS Accessibility and Microphone permission checks and prompts.

use std::process::Command;

use nsh_core::prelude::*;

/// Current macOS privacy permission states required by Omnia.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct PermissionStatus {
    /// Whether macOS Accessibility (`AXIsProcessTrusted`) is granted.
    pub accessibility: bool,
    /// Microphone status: `"authorized"`, `"not_determined"`, `"denied"`, `"restricted"`, or `"unknown"`.
    pub microphone: String,
    /// Convenience flag: true when `microphone == "authorized"`.
    pub microphone_granted: bool,
}

pub fn check_permissions() -> PermissionStatus {
    let accessibility = is_accessibility_trusted();
    let microphone = microphone_status_string();
    let microphone_granted = microphone == "authorized";
    PermissionStatus {
        accessibility,
        microphone,
        microphone_granted,
    }
}

pub fn open_accessibility_settings() -> Result<(), String> {
    open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
}

pub fn open_microphone_settings() -> Result<(), String> {
    open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
}

fn open_url(url: &str) -> Result<(), String> {
    let status = Command::new("/usr/bin/open")
        .arg(url)
        .status()
        .map_err(|e| format!("Failed to open System Settings: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("Failed to open {url}"))
    }
}

#[cfg(target_os = "macos")]
pub fn is_accessibility_trusted() -> bool {
    unsafe { macos::AXIsProcessTrusted() }
}

#[cfg(not(target_os = "macos"))]
pub fn is_accessibility_trusted() -> bool {
    true
}

#[cfg(target_os = "macos")]
pub fn request_accessibility_prompt() -> bool {
    unsafe { macos::request_accessibility_with_prompt() }
}

#[cfg(not(target_os = "macos"))]
pub fn request_accessibility_prompt() -> bool {
    true
}

#[cfg(target_os = "macos")]
pub fn microphone_status_string() -> String {
    match unsafe { macos::av_audio_auth_status() } {
        0 => "not_determined".to_owned(),
        1 => "restricted".to_owned(),
        2 => "denied".to_owned(),
        3 => "authorized".to_owned(),
        _ => "unknown".to_owned(),
    }
}

#[cfg(not(target_os = "macos"))]
pub fn microphone_status_string() -> String {
    "authorized".to_owned()
}

/// Triggers the macOS Microphone permission flow.
///
/// If status is `"not_determined"`, briefly probing the default audio input
/// via `cpal` (or opening Settings if denied) causes macOS to present the
/// native microphone consent sheet.
pub fn request_microphone_permission() -> PermissionStatus {
    let current = microphone_status_string();
    if current == "denied" || current == "restricted" {
        let _ = open_microphone_settings();
        return check_permissions();
    }
    if current == "not_determined" {
        // Opening a short input stream via CoreAudio prompts macOS TCC on apps
        // with NSMicrophoneUsageDescription.
        let _ = crate::audio::probe_microphone_permission();
    }
    check_permissions()
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::{CStr, c_void};

    type CFStringRef = *const c_void;
    type CFDictionaryRef = *const c_void;
    type CFBooleanRef = *const c_void;
    type CFAllocatorRef = *const c_void;
    type CFIndex = isize;
    type ObjcId = *mut c_void;
    type ObjcClass = *mut c_void;
    type ObjcSel = *mut c_void;

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        pub fn AXIsProcessTrusted() -> bool;
        fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> bool;
        static kAXTrustedCheckOptionPrompt: CFStringRef;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFAllocatorDefault: CFAllocatorRef;
        static kCFBooleanTrue: CFBooleanRef;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        fn CFDictionaryCreate(
            allocator: CFAllocatorRef,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: CFIndex,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> CFDictionaryRef;
        fn CFRelease(cf: *const c_void);
    }

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeAudio: ObjcId;
    }

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const std::ffi::c_char) -> ObjcClass;
        fn sel_registerName(name: *const std::ffi::c_char) -> ObjcSel;
        fn objc_msgSend();
    }

    pub unsafe fn request_accessibility_with_prompt() -> bool {
        let keys = [unsafe { kAXTrustedCheckOptionPrompt }];
        let values = [unsafe { kCFBooleanTrue }];
        let dict = unsafe {
            CFDictionaryCreate(
                kCFAllocatorDefault,
                keys.as_ptr(),
                values.as_ptr(),
                1,
                &kCFTypeDictionaryKeyCallBacks as *const c_void,
                &kCFTypeDictionaryValueCallBacks as *const c_void,
            )
        };
        if dict.is_null() {
            return unsafe { AXIsProcessTrusted() };
        }
        let trusted = unsafe { AXIsProcessTrustedWithOptions(dict) };
        unsafe { CFRelease(dict) };
        trusted
    }

    pub unsafe fn av_audio_auth_status() -> isize {
        let cls_name = CStr::from_bytes_with_nul(b"AVCaptureDevice\0").unwrap();
        let sel_name = CStr::from_bytes_with_nul(b"authorizationStatusForMediaType:\0").unwrap();
        let cls = unsafe { objc_getClass(cls_name.as_ptr()) };
        if cls.is_null() {
            return -1;
        }
        let sel = unsafe { sel_registerName(sel_name.as_ptr()) };
        let media_type = unsafe { AVMediaTypeAudio };
        if media_type.is_null() {
            return -1;
        }
        let msg: unsafe extern "C" fn(ObjcClass, ObjcSel, ObjcId) -> isize =
            unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
        unsafe { msg(cls, sel, media_type) }
    }
}
