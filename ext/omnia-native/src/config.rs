//! Persistent user configuration for Omnia (`~/.config/omnia/config.json`).

use std::{
    fs,
    path::PathBuf,
};

use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};

/// Persisted configuration shared between the Rust runtime and TSX UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsObject)]
#[serde(default)]
pub struct OmniaConfig {
    /// Master switch for global hotkey listening.
    pub enabled: bool,
    /// Hold duration in milliseconds before Right Option enters voice recording.
    /// Releasing before this threshold triggers Pinyin-to-Chinese conversion.
    pub hold_threshold_ms: u32,
    /// Which modifier key drives the dual-mode shortcut:
    /// `"right_option"` (default), `"left_option"`, or `"right_command"`.
    pub trigger_key: String,
    /// Optional explicit Magpie gateway URL. Empty string means auto-discover.
    pub magpie_gateway_url: String,
    /// Optional Bearer key for Magpie gateway (usually empty on local loopback).
    pub magpie_api_key: String,
    /// Selected Magpie model slug for voice transcription (e.g. `provider/model`).
    pub voice_model: String,
    /// Voice request protocol: `"auto"`, `"audio_transcriptions"`, or `"chat_audio"`.
    pub voice_protocol: String,
    /// Preferred speech recognition language: `"auto"`, `"zh"`, or `"en"`.
    pub voice_language: String,
    /// Selected Magpie model slug for Pinyin-to-Chinese conversion.
    pub pinyin_model: String,
    /// Optional custom vocabulary / domain hints (comma-separated).
    pub custom_vocabulary: String,
    /// Whether to display the floating non-activating status HUD.
    pub show_hud: bool,
    /// Whether to restore previous clipboard contents after pasting text.
    pub restore_clipboard: bool,
}

impl Default for OmniaConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            hold_threshold_ms: 1000,
            trigger_key: "right_option".to_owned(),
            magpie_gateway_url: String::new(),
            magpie_api_key: String::new(),
            voice_model: String::new(),
            voice_protocol: "auto".to_owned(),
            voice_language: "auto".to_owned(),
            pinyin_model: String::new(),
            custom_vocabulary: String::new(),
            show_hud: true,
            restore_clipboard: true,
        }
    }
}

impl OmniaConfig {
    /// Clamps and normalizes fields so persisted or UI-edited configs stay valid.
    pub fn normalized(mut self) -> Self {
        self.hold_threshold_ms = self.hold_threshold_ms.clamp(250, 3000);
        if !matches!(
            self.trigger_key.as_str(),
            "right_option" | "left_option" | "right_command"
        ) {
            self.trigger_key = "right_option".to_owned();
        }
        if !matches!(
            self.voice_protocol.as_str(),
            "auto" | "audio_transcriptions" | "chat_audio"
        ) {
            self.voice_protocol = "auto".to_owned();
        }
        if !matches!(self.voice_language.as_str(), "auto" | "zh" | "en") {
            self.voice_language = "auto".to_owned();
        }
        self.magpie_gateway_url = self.magpie_gateway_url.trim().trim_end_matches('/').to_owned();
        self.magpie_api_key = self.magpie_api_key.trim().to_owned();
        self.voice_model = self.voice_model.trim().to_owned();
        self.pinyin_model = self.pinyin_model.trim().to_owned();
        self.custom_vocabulary = self.custom_vocabulary.trim().to_owned();
        self
    }
}

pub fn config_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".config").join("omnia").join("config.json")
}

pub fn load_config() -> OmniaConfig {
    let path = config_path();
    let Ok(bytes) = fs::read(&path) else {
        return OmniaConfig::default();
    };
    serde_json::from_slice::<OmniaConfig>(&bytes)
        .map(OmniaConfig::normalized)
        .unwrap_or_default()
}

pub fn save_config(cfg: &OmniaConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create config directory: {e}"))?;
    }
    let normalized = cfg.clone().normalized();
    let json = serde_json::to_vec_pretty(&normalized)
        .map_err(|e| format!("Failed to serialize config: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| format!("Failed to write temp config: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("Failed to commit config: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_bounds_and_invalid_enums() {
        let cfg = OmniaConfig {
            hold_threshold_ms: 50,
            trigger_key: "invalid".into(),
            voice_protocol: "weird".into(),
            voice_language: "jp".into(),
            magpie_gateway_url: " http://127.0.0.1:3425/ ".into(),
            ..OmniaConfig::default()
        }
        .normalized();

        assert_eq!(cfg.hold_threshold_ms, 250);
        assert_eq!(cfg.trigger_key, "right_option");
        assert_eq!(cfg.voice_protocol, "auto");
        assert_eq!(cfg.voice_language, "auto");
        assert_eq!(cfg.magpie_gateway_url, "http://127.0.0.1:3425");
    }
}
