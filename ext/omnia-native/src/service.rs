//! Process-global Omnia runtime coordinator.
//!
//! Orchestrates the Right Option dual-mode hotkey controller, microphone
//! capture, Magpie inference (ASR + Pinyin-to-Chinese), text injection,
//! configuration persistence, and live status snapshots for the TSX UI + HUD.

use std::{
    sync::{Arc, Mutex, OnceLock, mpsc},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nsh_core::prelude::*;

use crate::{
    audio,
    config::{self, OmniaConfig},
    hotkey::{HotkeyAction, HotkeyController, TriggerKey},
    magpie::{self, MagpieModelInfo, MagpieStatus},
    permissions::{self, PermissionStatus},
    text_io,
};

/// Single completed voice dictation or Pinyin conversion item.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct HistoryEntry {
    pub id: u64,
    /// `"voice"` or `"pinyin"`
    pub kind: String,
    pub input_preview: String,
    pub output_text: String,
    pub model: String,
    pub latency_ms: u32,
    pub timestamp_ms: u64,
}

/// Real-time runtime state snapshot consumed by both the main popover and floating HUD.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct RuntimeSnapshot {
    /// `"idle"`, `"arming"`, `"recording"`, `"transcribing"`, `"converting"`, `"done"`, or `"error"`
    pub phase: String,
    /// True when the global macOS event tap is active and listening.
    pub listening: bool,
    /// Current microphone visual level `[0.0..1.0]` during recording.
    pub audio_level: f32,
    /// Elapsed milliseconds since recording started (or arming progress).
    pub elapsed_ms: u32,
    /// Hold progress `[0.0..1.0]` while holding Right Option before crossing the 1s threshold.
    pub hold_progress: f32,
    /// Concise user-facing message shown in the floating HUD.
    pub hud_title: String,
    /// Secondary preview/detail text shown in the floating HUD.
    pub hud_detail: String,
    /// Whether the floating HUD should currently be visible.
    pub hud_visible: bool,
    /// Last error message (empty when healthy).
    pub last_error: String,
    /// Recent completed entries (newest first, up to 15).
    pub history: Vec<HistoryEntry>,
}

struct InnerState {
    config: OmniaConfig,
    magpie_status: MagpieStatus,
    phase: String,
    recording_started_at: Option<Instant>,
    hud_title: String,
    hud_detail: String,
    hud_expires_at: Option<Instant>,
    last_error: String,
    history: Vec<HistoryEntry>,
    next_id: u64,
    busy: bool,
}

struct OmniaRuntime {
    state: Arc<Mutex<InnerState>>,
    hotkey: Arc<HotkeyController>,
}

static RUNTIME: OnceLock<OmniaRuntime> = OnceLock::new();

fn runtime() -> &'static OmniaRuntime {
    RUNTIME.get_or_init(|| {
        let cfg = config::load_config();
        let (action_tx, action_rx) = mpsc::channel::<HotkeyAction>();
        let hotkey = HotkeyController::start(
            cfg.enabled,
            cfg.hold_threshold_ms,
            TriggerKey::from_str(&cfg.trigger_key),
            action_tx,
        );

        let state = Arc::new(Mutex::new(InnerState {
            config: cfg.clone(),
            magpie_status: MagpieStatus::default(),
            phase: "idle".to_owned(),
            recording_started_at: None,
            hud_title: String::new(),
            hud_detail: String::new(),
            hud_expires_at: None,
            last_error: String::new(),
            history: Vec::new(),
            next_id: 1,
            busy: false,
        }));

        // Initial background probe of Magpie gateway & model catalog.
        let probe_state = Arc::clone(&state);
        thread::Builder::new()
            .name("omnia-magpie-init".into())
            .spawn(move || {
                let st = magpie::probe_status(&cfg);
                apply_magpie_status(&probe_state, st);
            })
            .ok();

        // Main event-dispatch worker.
        let worker_state = Arc::clone(&state);
        let worker_hotkey = Arc::clone(&hotkey);
        thread::Builder::new()
            .name("omnia-worker".into())
            .spawn(move || action_loop(action_rx, worker_state, worker_hotkey))
            .expect("failed to spawn omnia-worker thread");

        OmniaRuntime { state, hotkey }
    })
}

fn apply_magpie_status(state: &Arc<Mutex<InnerState>>, status: MagpieStatus) {
    if let Ok(mut s) = state.lock() {
        let mut changed = false;
        if s.config.voice_model.is_empty() && !status.recommended_voice_model.is_empty() {
            s.config.voice_model = status.recommended_voice_model.clone();
            changed = true;
        }
        if s.config.pinyin_model.is_empty() && !status.recommended_pinyin_model.is_empty() {
            s.config.pinyin_model = status.recommended_pinyin_model.clone();
            changed = true;
        }
        if changed {
            let _ = config::save_config(&s.config);
        }
        s.magpie_status = status;
    }
}

fn action_loop(
    rx: mpsc::Receiver<HotkeyAction>,
    state: Arc<Mutex<InnerState>>,
    hotkey: Arc<HotkeyController>,
) {
    while let Ok(action) = rx.recv() {
        match action {
            HotkeyAction::VoiceStart => handle_voice_start(&state),
            HotkeyAction::VoiceStop => handle_voice_stop(&state),
            HotkeyAction::VoiceCancel => handle_voice_cancel(&state),
            HotkeyAction::PinyinConvert { fallback_typed } => {
                handle_pinyin_convert(&state, &hotkey, fallback_typed);
            }
        }
    }
}

fn handle_voice_start(state: &Arc<Mutex<InnerState>>) {
    {
        let Ok(mut s) = state.lock() else { return };
        if s.busy || s.phase == "recording" {
            return;
        }
        s.busy = true;
        s.phase = "recording".to_owned();
        s.recording_started_at = Some(Instant::now());
        s.hud_title = "正在聆听…".to_owned();
        s.hud_detail = "松开 Right ⌥ 识别 · Esc 取消".to_owned();
        s.hud_expires_at = None;
        s.last_error.clear();
    }

    if let Err(err) = audio::start_recording() {
        set_error(state, &err);
    }
}

fn handle_voice_cancel(state: &Arc<Mutex<InnerState>>) {
    audio::cancel_recording();
    if let Ok(mut s) = state.lock() {
        s.busy = false;
        s.phase = "idle".to_owned();
        s.recording_started_at = None;
        s.hud_title = "已取消录音".to_owned();
        s.hud_detail.clear();
        s.hud_expires_at = Some(Instant::now() + Duration::from_millis(800));
    }
}

fn handle_voice_stop(state: &Arc<Mutex<InnerState>>) {
    let (cfg, catalog) = {
        let Ok(mut s) = state.lock() else { return };
        if s.phase != "recording" {
            return;
        }
        s.recording_started_at = None;
        s.phase = "transcribing".to_owned();
        s.hud_title = "正在识别语音…".to_owned();
        s.hud_detail = active_voice_model_label(&s.config, &s.magpie_status.models);
        s.hud_expires_at = None;
        (s.config.clone(), s.magpie_status.models.clone())
    };

    let recorded = match audio::stop_recording() {
        Ok(r) => r,
        Err(err) => {
            set_error(state, &err);
            return;
        }
    };

    if recorded.duration_ms < 220 {
        if let Ok(mut s) = state.lock() {
            s.busy = false;
            s.phase = "idle".to_owned();
            s.hud_expires_at = None;
        }
        return;
    }

    if recorded.peak_level < 0.0015 {
        set_error(state, "未检测到声音，请检查麦克风输入");
        return;
    }

    let state_ref = Arc::clone(state);
    thread::spawn(move || {
        let t0 = Instant::now();
        match magpie::transcribe_audio(recorded.wav_bytes, &cfg, &catalog) {
            Ok(text) if !text.is_empty() => {
                let latency_ms = t0.elapsed().as_millis() as u32;
                if let Err(err) = text_io::insert_text_at_cursor(&text, cfg.restore_clipboard) {
                    set_error(&state_ref, &err);
                    return;
                }
                let model = active_voice_model_label(&cfg, &catalog);
                record_success(
                    &state_ref,
                    "voice",
                    format!("{:.1}s 语音", recorded.duration_ms as f32 / 1000.0),
                    text,
                    model,
                    latency_ms,
                );
            }
            Ok(_) => {
                set_error(&state_ref, "未识别到有效语音内容");
            }
            Err(err) => {
                set_error(&state_ref, &err);
            }
        }
    });
}

fn handle_pinyin_convert(
    state: &Arc<Mutex<InnerState>>,
    hotkey: &Arc<HotkeyController>,
    fallback_typed: String,
) {
    let (cfg, catalog) = {
        let Ok(mut s) = state.lock() else { return };
        if s.busy || s.phase == "recording" {
            return;
        }
        s.busy = true;
        s.phase = "converting".to_owned();
        s.hud_title = "正在转换拼音…".to_owned();
        s.hud_detail = active_pinyin_model_label(&s.config, &s.magpie_status.models);
        s.hud_expires_at = None;
        s.last_error.clear();
        (s.config.clone(), s.magpie_status.models.clone())
    };

    let captured = match text_io::capture_pinyin_target(&fallback_typed) {
        Ok(c) => c,
        Err(err) => {
            set_error(state, &err);
            return;
        }
    };

    if let Ok(mut s) = state.lock() {
        s.hud_detail = truncate_preview(&captured.text, 36);
    }

    let state_ref = Arc::clone(state);
    let hotkey_ref = Arc::clone(hotkey);
    thread::spawn(move || {
        let t0 = Instant::now();
        match magpie::convert_pinyin(&captured.text, &cfg, &catalog) {
            Ok(converted) if !converted.is_empty() => {
                let latency_ms = t0.elapsed().as_millis() as u32;
                if let Err(err) =
                    text_io::replace_captured_text(&captured, &converted, cfg.restore_clipboard)
                {
                    set_error(&state_ref, &err);
                    return;
                }
                hotkey_ref.clear_typed_buffer();
                let model = active_pinyin_model_label(&cfg, &catalog);
                record_success(
                    &state_ref,
                    "pinyin",
                    captured.text,
                    converted,
                    model,
                    latency_ms,
                );
            }
            Ok(_) => {
                set_error(&state_ref, "模型返回为空");
            }
            Err(err) => {
                set_error(&state_ref, &err);
            }
        }
    });
}

fn record_success(
    state: &Arc<Mutex<InnerState>>,
    kind: &str,
    input_preview: String,
    output_text: String,
    model: String,
    latency_ms: u32,
) {
    if let Ok(mut s) = state.lock() {
        let id = s.next_id;
        s.next_id += 1;
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        s.history.insert(
            0,
            HistoryEntry {
                id,
                kind: kind.to_owned(),
                input_preview,
                output_text: output_text.clone(),
                model,
                latency_ms,
                timestamp_ms: ts,
            },
        );
        s.history.truncate(15);
        s.busy = false;
        s.phase = "done".to_owned();
        s.hud_title = if kind == "voice" {
            "语音已输入".to_owned()
        } else {
            "拼音已转换".to_owned()
        };
        s.hud_detail = truncate_preview(&output_text, 44);
        s.hud_expires_at = Some(Instant::now() + Duration::from_millis(1200));
        s.last_error.clear();
    }
}

fn set_error(state: &Arc<Mutex<InnerState>>, msg: &str) {
    if let Ok(mut s) = state.lock() {
        s.busy = false;
        s.phase = "error".to_owned();
        s.recording_started_at = None;
        s.hud_title = "处理失败".to_owned();
        s.hud_detail = truncate_preview(msg, 64);
        s.hud_expires_at = Some(Instant::now() + Duration::from_millis(2600));
        s.last_error = msg.to_owned();
    }
}

fn active_voice_model_label(cfg: &OmniaConfig, catalog: &[MagpieModelInfo]) -> String {
    if !cfg.voice_model.is_empty() {
        cfg.voice_model.clone()
    } else {
        magpie::pick_recommended_voice_model(catalog)
    }
}

fn active_pinyin_model_label(cfg: &OmniaConfig, catalog: &[MagpieModelInfo]) -> String {
    if !cfg.pinyin_model.is_empty() {
        cfg.pinyin_model.clone()
    } else {
        magpie::pick_recommended_pinyin_model(catalog)
    }
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    let single = s.replace('\n', " ");
    let trimmed = single.trim();
    if trimmed.chars().count() > max_chars {
        let mut out: String = trimmed.chars().take(max_chars).collect();
        out.push('…');
        out
    } else {
        trimmed.to_owned()
    }
}

// ---------------------------------------------------------------------------
// Public API called from `lib.rs` native modules
// ---------------------------------------------------------------------------

pub fn get_config() -> OmniaConfig {
    runtime()
        .state
        .lock()
        .map(|s| s.config.clone())
        .unwrap_or_default()
}

pub fn save_config(next: OmniaConfig) -> Result<OmniaConfig, String> {
    let normalized = next.normalized();
    config::save_config(&normalized)?;
    let rt = runtime();
    rt.hotkey.update_settings(
        normalized.enabled,
        normalized.hold_threshold_ms,
        TriggerKey::from_str(&normalized.trigger_key),
    );
    if let Ok(mut s) = rt.state.lock() {
        s.config = normalized.clone();
    }
    Ok(normalized)
}

pub fn get_snapshot() -> RuntimeSnapshot {
    let rt = runtime();
    let listening = rt.hotkey.is_tap_active() && get_config().enabled;
    let holding = rt.hotkey.is_holding_for_voice();

    let Ok(mut s) = rt.state.lock() else {
        return RuntimeSnapshot::default();
    };

    // Expire transient done/error toasts back to idle.
    if let Some(exp) = s.hud_expires_at {
        if Instant::now() >= exp && matches!(s.phase.as_str(), "done" | "error" | "idle") {
            s.phase = "idle".to_owned();
            s.hud_title.clear();
            s.hud_detail.clear();
            s.hud_expires_at = None;
        }
    }

    let mut phase = s.phase.clone();
    let mut hud_title = s.hud_title.clone();
    let mut hud_detail = s.hud_detail.clone();
    let mut elapsed_ms = 0u32;
    let mut hold_progress = 0.0f32;
    let mut audio_level = 0.0f32;

    if phase == "recording" {
        audio_level = audio::current_level();
        elapsed_ms = s
            .recording_started_at
            .map(|t| t.elapsed().as_millis() as u32)
            .unwrap_or(0);
    } else if phase == "idle" {
        if let Some((held_ms, threshold_ms)) = holding {
            // Show subtle arming progress once held > 180ms so short taps don't flicker the HUD.
            if held_ms >= 180 && threshold_ms > 0 {
                phase = "arming".to_owned();
                elapsed_ms = held_ms as u32;
                hold_progress = (held_ms as f32 / threshold_ms as f32).clamp(0.0, 1.0);
                hud_title = "继续按住进入语音输入…".to_owned();
                hud_detail = "松开则转换拼音".to_owned();
            }
        }
    }

    let hud_visible = s.config.show_hud
        && (matches!(
            phase.as_str(),
            "arming" | "recording" | "transcribing" | "converting" | "done" | "error"
        ) || s.hud_expires_at.is_some());

    RuntimeSnapshot {
        phase,
        listening,
        audio_level,
        elapsed_ms,
        hold_progress,
        hud_title,
        hud_detail,
        hud_visible,
        last_error: s.last_error.clone(),
        history: s.history.clone(),
    }
}

pub fn refresh_magpie() -> MagpieStatus {
    let rt = runtime();
    let cfg = get_config();
    let st = magpie::probe_status(&cfg);
    apply_magpie_status(&rt.state, st.clone());
    st
}

pub fn cached_magpie_status() -> MagpieStatus {
    runtime()
        .state
        .lock()
        .map(|s| s.magpie_status.clone())
        .unwrap_or_default()
}

/// Interactive sandbox helper so the user can test Pinyin conversion right inside the UI.
pub fn test_pinyin_convert(input: String) -> Result<String, String> {
    let rt = runtime();
    let (cfg, catalog) = {
        let s = rt
            .state
            .lock()
            .map_err(|_| "Runtime lock poisoned".to_owned())?;
        (s.config.clone(), s.magpie_status.models.clone())
    };
    let t0 = Instant::now();
    let converted = magpie::convert_pinyin(&input, &cfg, &catalog)?;
    let latency_ms = t0.elapsed().as_millis() as u32;
    let model = active_pinyin_model_label(&cfg, &catalog);
    record_success(
        &rt.state,
        "pinyin",
        input,
        converted.clone(),
        model,
        latency_ms,
    );
    Ok(converted)
}

pub fn copy_text(text: String) -> Result<(), String> {
    text_io::write_clipboard_string(&text)
}

pub fn clear_history() {
    if let Ok(mut s) = runtime().state.lock() {
        s.history.clear();
    }
}

pub fn get_permissions() -> PermissionStatus {
    permissions::check_permissions()
}
