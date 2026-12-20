//! Magpie unified gateway client.
//!
//! Omnia delegates all model routing (local engines like Tensamo/Ollama or
//! cloud providers) to the local Magpie gateway (`http://127.0.0.1:3425` by
//! default, auto-discovered via `~/.config/magpie/gateway.json` or `magpie status --json`).

use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use nsh_core::prelude::*;
use reqwest::blocking::{Client, multipart};
use serde_json::{Value, json};

use crate::config::OmniaConfig;

const DEFAULT_GATEWAY_URL: &str = "http://127.0.0.1:3425";
const MAGPIE_APP_BIN: &str = "/Applications/magpie.app/Contents/MacOS/magpie";

/// Summary of a model exposed by Magpie's `/v1/models` endpoint.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct MagpieModelInfo {
    pub id: String,
    pub display_name: String,
    pub owned_by: String,
    pub supports_audio_transcription: bool,
    pub supports_audio_chat: bool,
    pub supports_text_chat: bool,
}

/// Live connection status and catalog snapshot from Magpie.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct MagpieStatus {
    pub installed: bool,
    pub running: bool,
    pub version: String,
    pub gateway_url: String,
    pub binary_path: String,
    pub models: Vec<MagpieModelInfo>,
    pub recommended_voice_model: String,
    pub recommended_pinyin_model: String,
    pub last_error: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceProtocol {
    AudioTranscriptions,
    ChatAudio,
}

pub fn find_magpie_binary() -> Option<PathBuf> {
    let mut candidates = vec![PathBuf::from(MAGPIE_APP_BIN)];
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(PathBuf::from(&home).join(".local/bin/magpie"));
    }
    candidates.push(PathBuf::from("/opt/homebrew/bin/magpie"));
    candidates.push(PathBuf::from("/usr/local/bin/magpie"));
    candidates.into_iter().find(|p| p.is_file())
}

fn read_gateway_json() -> Option<(String, String)> {
    let home = std::env::var("HOME").ok()?;
    let path = PathBuf::from(home).join(".config/magpie/gateway.json");
    let raw = fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let url = v
        .get("url")
        .and_then(|x| x.as_str())
        .map(|s| s.trim_end_matches('/').to_owned())
        .or_else(|| {
            v.get("addr")
                .and_then(|x| x.as_str())
                .map(|a| format!("http://{}", a.trim_end_matches('/')))
        })?;
    let version = v
        .get("version")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_owned();
    Some((url, version))
}

fn cli_status_json(bin: &PathBuf) -> Option<(bool, String, String)> {
    let out = Command::new(bin).args(["status", "--json"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    let running = v.get("running").and_then(|x| x.as_bool()).unwrap_or(false);
    let url = v
        .get("url")
        .and_then(|x| x.as_str())
        .unwrap_or(DEFAULT_GATEWAY_URL)
        .trim_end_matches('/')
        .to_owned();
    let version = v
        .get("version")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_owned();
    Some((running, url, version))
}

/// Resolves the active Magpie gateway URL using user override -> gateway.json -> CLI -> default.
pub fn resolve_gateway_url(cfg: &OmniaConfig) -> String {
    if !cfg.magpie_gateway_url.trim().is_empty() {
        return cfg.magpie_gateway_url.trim().trim_end_matches('/').to_owned();
    }
    if let Some((url, _)) = read_gateway_json() {
        return url;
    }
    if let Some(bin) = find_magpie_binary() {
        if let Some((_, url, _)) = cli_status_json(&bin) {
            return url;
        }
    }
    DEFAULT_GATEWAY_URL.to_owned()
}

fn build_client(timeout_secs: u64) -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

fn looks_like_asr_model_id(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    [
        "whisper",
        "transcribe",
        "asr",
        "parakeet",
        "sensevoice",
        "funasr",
        "stt",
        "speech-to-text",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

pub fn parse_models_response(v: &Value) -> Vec<MagpieModelInfo> {
    let Some(items) = v.get("data").and_then(|d| d.as_array()) else {
        return Vec::new();
    };
    let mut models = Vec::with_capacity(items.len());
    for item in items {
        let Some(id) = item.get("id").and_then(|x| x.as_str()) else {
            continue;
        };
        let display_name = item
            .get("magpie_label")
            .and_then(|x| x.as_str())
            .or_else(|| item.get("display_name").and_then(|x| x.as_str()))
            .unwrap_or(id)
            .to_owned();
        let owned_by = item
            .get("owned_by")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_owned();

        let input_mods: Vec<&str> = item
            .get("modalities")
            .and_then(|m| m.get("input"))
            .and_then(|a| a.as_array())
            .map(|arr| arr.iter().filter_map(|x| x.as_str()).collect())
            .unwrap_or_default();

        let endpoints: Vec<&str> = item
            .get("native_endpoints")
            .and_then(|a| a.as_array())
            .map(|arr| arr.iter().filter_map(|x| x.as_str()).collect())
            .unwrap_or_default();

        let supports_audio_transcription = endpoints
            .iter()
            .any(|e| e.contains("/audio/transcriptions"))
            || looks_like_asr_model_id(id);
        let supports_audio_chat = input_mods.iter().any(|m| *m == "audio");
        let supports_text_chat = !supports_audio_transcription
            || input_mods.iter().any(|m| *m == "text")
            || endpoints.iter().any(|e| {
                e.contains("/chat/completions")
                    || e.contains("/messages")
                    || e.contains("/responses")
            });

        models.push(MagpieModelInfo {
            id: id.to_owned(),
            display_name,
            owned_by,
            supports_audio_transcription,
            supports_audio_chat,
            supports_text_chat,
        });
    }
    models
}

pub fn pick_recommended_voice_model(models: &[MagpieModelInfo]) -> String {
    if let Some(m) = models.iter().find(|m| m.supports_audio_transcription) {
        return m.id.clone();
    }
    if let Some(m) = models.iter().find(|m| m.supports_audio_chat) {
        return m.id.clone();
    }
    models.first().map(|m| m.id.clone()).unwrap_or_default()
}

pub fn pick_recommended_pinyin_model(models: &[MagpieModelInfo]) -> String {
    let fast_keywords = [
        "haiku",
        "highspeed",
        "flash",
        "mini",
        "nano",
        "fast",
        "lite",
        "small",
        "turbo",
        "4b",
        "7b",
        "8b",
    ];
    if let Some(m) = models.iter().find(|m| {
        m.supports_text_chat
            && fast_keywords
                .iter()
                .any(|kw| m.id.to_ascii_lowercase().contains(kw))
    }) {
        return m.id.clone();
    }
    models
        .iter()
        .find(|m| m.supports_text_chat)
        .or_else(|| models.first())
        .map(|m| m.id.clone())
        .unwrap_or_default()
}

/// Probes Magpie status and fetches the live model catalog.
pub fn probe_status(cfg: &OmniaConfig) -> MagpieStatus {
    let bin = find_magpie_binary();
    let mut st = MagpieStatus {
        installed: bin.is_some(),
        binary_path: bin
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        gateway_url: resolve_gateway_url(cfg),
        ..MagpieStatus::default()
    };

    if let Some((_, ver)) = read_gateway_json() {
        st.version = ver;
    }
    if let Some(ref b) = bin {
        if let Some((running, url, ver)) = cli_status_json(b) {
            st.running = running;
            if cfg.magpie_gateway_url.trim().is_empty() {
                st.gateway_url = url;
            }
            if !ver.is_empty() {
                st.version = ver;
            }
        }
    }

    match fetch_models(&st.gateway_url, &cfg.magpie_api_key) {
        Ok(models) => {
            st.running = true;
            st.recommended_voice_model = pick_recommended_voice_model(&models);
            st.recommended_pinyin_model = pick_recommended_pinyin_model(&models);
            st.models = models;
        }
        Err(err) => {
            if !st.running {
                st.last_error = if st.installed {
                    "Magpie gateway is not running".to_owned()
                } else {
                    format!("Cannot reach Magpie gateway ({err})")
                };
            } else {
                st.last_error = err;
            }
        }
    }

    st
}

pub fn fetch_models(gateway_url: &str, api_key: &str) -> Result<Vec<MagpieModelInfo>, String> {
    let client = build_client(4)?;
    let url = format!("{}/v1/models", gateway_url.trim_end_matches('/'));
    let mut req = client.get(&url);
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }
    let resp = req
        .send()
        .map_err(|e| format!("Failed to reach {url}: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().unwrap_or_default();
        return Err(format!("GET /v1/models failed ({code}): {}", truncate_err(&body)));
    }
    let val: Value = resp
        .json()
        .map_err(|e| format!("Invalid /v1/models JSON: {e}"))?;
    Ok(parse_models_response(&val))
}

pub fn choose_voice_protocol(
    configured: &str,
    model_id: &str,
    catalog: &[MagpieModelInfo],
) -> VoiceProtocol {
    match configured {
        "audio_transcriptions" => VoiceProtocol::AudioTranscriptions,
        "chat_audio" => VoiceProtocol::ChatAudio,
        _ => {
            if let Some(info) = catalog.iter().find(|m| m.id == model_id) {
                if info.supports_audio_transcription {
                    return VoiceProtocol::AudioTranscriptions;
                }
                if info.supports_audio_chat {
                    return VoiceProtocol::ChatAudio;
                }
            }
            if looks_like_asr_model_id(model_id) {
                VoiceProtocol::AudioTranscriptions
            } else {
                VoiceProtocol::ChatAudio
            }
        }
    }
}

/// Transcribes WAV audio through Magpie using either `/v1/audio/transcriptions`
/// or multimodal `/v1/chat/completions` (`input_audio`).
pub fn transcribe_audio(
    wav_bytes: Vec<u8>,
    cfg: &OmniaConfig,
    catalog: &[MagpieModelInfo],
) -> Result<String, String> {
    let model = if !cfg.voice_model.is_empty() {
        cfg.voice_model.clone()
    } else {
        pick_recommended_voice_model(catalog)
    };
    if model.is_empty() {
        return Err("未配置语音模型，请先在 Omnia 中选择一个 Magpie 模型".to_owned());
    }

    let gateway_url = resolve_gateway_url(cfg);
    let protocol = choose_voice_protocol(&cfg.voice_protocol, &model, catalog);

    match protocol {
        VoiceProtocol::AudioTranscriptions => {
            transcribe_via_audio_endpoint(&gateway_url, &cfg.magpie_api_key, &model, cfg, wav_bytes)
        }
        VoiceProtocol::ChatAudio => {
            transcribe_via_chat_audio(&gateway_url, &cfg.magpie_api_key, &model, cfg, &wav_bytes)
        }
    }
}

fn transcribe_via_audio_endpoint(
    gateway_url: &str,
    api_key: &str,
    model: &str,
    cfg: &OmniaConfig,
    wav_bytes: Vec<u8>,
) -> Result<String, String> {
    let client = build_client(45)?;
    let url = format!("{}/v1/audio/transcriptions", gateway_url.trim_end_matches('/'));

    let file_part = multipart::Part::bytes(wav_bytes)
        .file_name("audio.wav")
        .mime_str("audio/wav")
        .map_err(|e| format!("Multipart error: {e}"))?;

    let mut form = multipart::Form::new()
        .text("model", model.to_owned())
        .part("file", file_part);

    if cfg.voice_language != "auto" && !cfg.voice_language.is_empty() {
        form = form.text("language", cfg.voice_language.clone());
    }
    if !cfg.custom_vocabulary.is_empty() {
        form = form.text("prompt", cfg.custom_vocabulary.clone());
    }

    let mut req = client.post(&url).multipart(form);
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }

    let resp = req
        .send()
        .map_err(|e| format!("Magpie 语音请求失败: {e}"))?;
    let status = resp.status();
    let body = resp.text().unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "Magpie ASR ({model}) 返回 {status}: {}",
            extract_api_error(&body)
        ));
    }

    if let Ok(v) = serde_json::from_str::<Value>(&body) {
        if let Some(text) = v.get("text").and_then(|x| x.as_str()) {
            return Ok(clean_model_output(text));
        }
    }
    Ok(clean_model_output(&body))
}

fn transcribe_via_chat_audio(
    gateway_url: &str,
    api_key: &str,
    model: &str,
    cfg: &OmniaConfig,
    wav_bytes: &[u8],
) -> Result<String, String> {
    let client = build_client(45)?;
    let url = format!("{}/v1/chat/completions", gateway_url.trim_end_matches('/'));

    let mut sys = String::from(
        "You are a precise speech-to-text dictation engine. Transcribe the spoken audio verbatim with natural punctuation. \
         Support mixed Chinese and English naturally. Output ONLY the transcribed text — no explanations, no quotes, no prefixes.",
    );
    if cfg.voice_language == "zh" {
        sys.push_str(" The primary language is Simplified Chinese.");
    } else if cfg.voice_language == "en" {
        sys.push_str(" The primary language is English.");
    }
    if !cfg.custom_vocabulary.is_empty() {
        sys.push_str(" Prefer these domain terms/spellings when heard: ");
        sys.push_str(&cfg.custom_vocabulary);
        sys.push('.');
    }

    let b64 = BASE64.encode(wav_bytes);
    let payload = json!({
        "model": model,
        "temperature": 0.0,
        "stream": false,
        "messages": [
            { "role": "system", "content": sys },
            {
                "role": "user",
                "content": [
                    {
                        "type": "text",
                        "text": "Transcribe this audio."
                    },
                    {
                        "type": "input_audio",
                        "input_audio": {
                            "data": b64,
                            "format": "wav"
                        }
                    }
                ]
            }
        ]
    });

    let mut req = client.post(&url).json(&payload);
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }

    let resp = req
        .send()
        .map_err(|e| format!("Magpie 语音请求失败: {e}"))?;
    let status = resp.status();
    let body = resp.text().unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "Magpie 语音模型 ({model}) 返回 {status}: {}",
            extract_api_error(&body)
        ));
    }

    parse_chat_completion_text(&body)
}

/// Converts a Pinyin / mixed Chinese-English string into Simplified Chinese via Magpie.
pub fn convert_pinyin(
    input: &str,
    cfg: &OmniaConfig,
    catalog: &[MagpieModelInfo],
) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("没有检测到可转换的拼音文本".to_owned());
    }

    let model = if !cfg.pinyin_model.is_empty() {
        cfg.pinyin_model.clone()
    } else {
        pick_recommended_pinyin_model(catalog)
    };
    if model.is_empty() {
        return Err("未配置拼音转换模型，请先在 Omnia 中选择一个 Magpie 模型".to_owned());
    }

    let gateway_url = resolve_gateway_url(cfg);
    let client = build_client(25)?;
    let url = format!("{}/v1/chat/completions", gateway_url.trim_end_matches('/'));

    let mut sys = String::from(
        "You are an ultra-fast Chinese Pinyin-to-Hanzi input method engine (similar to UnimeType).\n\
         Rules:\n\
         1. Convert Mandarin Chinese Pinyin (with or without spaces, including casual abbreviations/typos) into natural Simplified Chinese.\n\
         2. Keep real English words, brand names, acronyms, file names, code identifiers, URLs, and numbers completely intact.\n\
         3. Convert ASCII punctuation (, . ? ! ; :) adjacent to Chinese text into Chinese full-width punctuation when natural; preserve ASCII punctuation inside English, code, paths, or URLs.\n\
         4. If the input contains no Chinese Pinyin (pure English or code), return it unchanged.\n\
         5. Output ONLY the converted text. Never add explanations, quotes, markdown fences, or extra whitespace.",
    );
    if !cfg.custom_vocabulary.is_empty() {
        sys.push_str("\nPreferred vocabulary/terms: ");
        sys.push_str(&cfg.custom_vocabulary);
    }

    let payload = json!({
        "model": model,
        "temperature": 0.0,
        "stream": false,
        "messages": [
            { "role": "system", "content": sys },
            { "role": "user", "content": input }
        ]
    });

    let mut req = client.post(&url).json(&payload);
    if !cfg.magpie_api_key.is_empty() {
        req = req.bearer_auth(&cfg.magpie_api_key);
    }

    let resp = req
        .send()
        .map_err(|e| format!("Magpie 拼音转换请求失败: {e}"))?;
    let status = resp.status();
    let body = resp.text().unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "Magpie 模型 ({model}) 返回 {status}: {}",
            extract_api_error(&body)
        ));
    }

    parse_chat_completion_text(&body)
}

/// Opens `/Applications/magpie.app`.
pub fn open_app() -> Result<(), String> {
    let status = Command::new("/usr/bin/open")
        .args(["-a", "/Applications/magpie.app"])
        .status()
        .map_err(|e| format!("Failed to open Magpie.app: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("Failed to launch /Applications/magpie.app".to_owned())
    }
}

fn parse_chat_completion_text(body: &str) -> Result<String, String> {
    let v: Value =
        serde_json::from_str(body).map_err(|e| format!("Invalid JSON response: {e}"))?;
    let content = v
        .pointer("/choices/0/message/content")
        .ok_or_else(|| "Model returned empty choices".to_owned())?;

    let raw = if let Some(s) = content.as_str() {
        s.to_owned()
    } else if let Some(arr) = content.as_array() {
        arr.iter()
            .filter_map(|part| part.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("")
    } else {
        return Err("Unexpected response content format".to_owned());
    };

    Ok(clean_model_output(&raw))
}

fn clean_model_output(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('「') && trimmed.ends_with('」')))
    {
        return trimmed[1..trimmed.len() - 1].trim().to_owned();
    }
    trimmed.to_owned()
}

fn extract_api_error(body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = v.pointer("/error/message").and_then(|x| x.as_str()) {
            return truncate_err(msg);
        }
    }
    truncate_err(body)
}

fn truncate_err(s: &str) -> String {
    let single = s.replace('\n', " ");
    let trimmed = single.trim();
    if trimmed.chars().count() > 140 {
        let mut out: String = trimmed.chars().take(140).collect();
        out.push('…');
        out
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_audio_and_chat_capabilities() {
        let sample = json!({
            "data": [
                {
                    "id": "openai/whisper-1",
                    "magpie_label": "Whisper 1 · OpenAI",
                    "owned_by": "openai",
                    "native_endpoints": ["/v1/audio/transcriptions"]
                },
                {
                    "id": "codex/gpt-6.3-astra",
                    "magpie_label": "GPT-6.3 Astra · ChatGPT",
                    "owned_by": "codex",
                    "modalities": { "input": ["text", "image", "audio"] },
                    "native_endpoints": ["/v1/responses"]
                },
                {
                    "id": "astergate/claude-haiku-5-5",
                    "magpie_label": "Claude Haiku 5.5 · astergate",
                    "owned_by": "astergate",
                    "modalities": { "input": ["text", "image"] },
                    "native_endpoints": ["/v1/messages"]
                }
            ]
        });

        let models = parse_models_response(&sample);
        assert_eq!(models.len(), 3);
        assert!(models[0].supports_audio_transcription);
        assert!(models[1].supports_audio_chat);
        assert_eq!(pick_recommended_voice_model(&models), "openai/whisper-1");
        assert_eq!(
            pick_recommended_pinyin_model(&models),
            "astergate/claude-haiku-5-5"
        );
        assert_eq!(
            choose_voice_protocol("auto", "openai/whisper-1", &models),
            VoiceProtocol::AudioTranscriptions
        );
        assert_eq!(
            choose_voice_protocol("auto", "codex/gpt-6.3-astra", &models),
            VoiceProtocol::ChatAudio
        );
    }

    #[test]
    fn parses_chat_completion_output() {
        let body = r#"{"choices":[{"message":{"content":"这版 poster 在 Figma 里调好了，PDF 发你 WeChat 了。"}}]}"#;
        let out = parse_chat_completion_text(body).unwrap();
        assert_eq!(out, "这版 poster 在 Figma 里调好了，PDF 发你 WeChat 了。");
    }
}
