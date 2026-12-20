//! Omnia native bridge (`omnia-native` nshm).
//!
//! Exposes macOS global hotkey dual-mode input (Right Option tap -> Pinyin to
//! Chinese; Right Option hold >= 1s -> Voice dictation), Magpie gateway
//! discovery/inference, and macOS privacy permission helpers to TSX.

mod audio;
mod config;
mod hotkey;
mod magpie;
mod permissions;
mod service;
mod text_io;

use nsh_core::prelude::*;

pub use config::OmniaConfig;
pub use magpie::{MagpieModelInfo, MagpieStatus};
pub use permissions::PermissionStatus;
pub use service::{HistoryEntry, RuntimeSnapshot};

#[native_module("omnia-native")]
fn native(registry: &mut Registry) {
    registry
        .module::<Omnia>()
        .module::<Magpie>()
        .module::<Permissions>();
}

/// Core Omnia runtime controls, configuration, and live state snapshots.
#[module]
pub struct Omnia;

#[module]
impl Omnia {
    /// Returns the persisted Omnia configuration (initializes the background runtime on first call).
    pub fn config() -> OmniaConfig {
        service::get_config()
    }

    /// Saves updated configuration and live-reloads the hotkey controller.
    pub fn save_config(next: OmniaConfig) -> Result<OmniaConfig, String> {
        service::save_config(next)
    }

    /// Returns the live runtime state snapshot (phase, audio level, HUD state, history).
    pub fn status() -> RuntimeSnapshot {
        service::get_snapshot()
    }

    /// Runs a Pinyin-to-Chinese conversion via Magpie directly (for the in-app sandbox).
    pub fn convert_pinyin(input: String) -> Result<String, String> {
        service::test_pinyin_convert(input)
    }

    /// Copies text to the macOS clipboard.
    pub fn copy_text(text: String) -> Result<(), String> {
        service::copy_text(text)
    }

    /// Clears recent in-memory history entries.
    pub fn clear_history() {
        service::clear_history();
    }
}

/// Magpie unified model gateway bridge.
#[module]
pub struct Magpie;

#[module]
impl Magpie {
    /// Returns the last probed Magpie status without blocking on network I/O.
    pub fn cached_status() -> MagpieStatus {
        service::cached_magpie_status()
    }

    /// Actively probes Magpie status and refreshes the live `/v1/models` catalog.
    pub fn refresh() -> MagpieStatus {
        service::refresh_magpie()
    }

    /// Opens `/Applications/magpie.app`.
    pub fn open_app() -> Result<(), String> {
        magpie::open_app()
    }
}

/// macOS Accessibility and Microphone permission helpers.
#[module]
pub struct Permissions;

#[module]
impl Permissions {
    /// Checks current Accessibility and Microphone authorization status.
    pub fn status() -> PermissionStatus {
        service::get_permissions()
    }

    /// Prompts macOS Accessibility authorization dialog.
    pub fn request_accessibility() -> bool {
        permissions::request_accessibility_prompt()
    }

    /// Requests macOS Microphone permission (or opens Privacy settings if denied).
    pub fn request_microphone() -> PermissionStatus {
        permissions::request_microphone_permission()
    }

    /// Opens macOS System Settings -> Privacy & Security -> Accessibility.
    pub fn open_accessibility_settings() -> Result<(), String> {
        permissions::open_accessibility_settings()
    }

    /// Opens macOS System Settings -> Privacy & Security -> Microphone.
    pub fn open_microphone_settings() -> Result<(), String> {
        permissions::open_microphone_settings()
    }
}
