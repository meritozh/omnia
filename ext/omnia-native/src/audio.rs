//! Microphone audio capture producing 16kHz mono 16-bit WAV bytes in memory.
//!
//! Because `cpal::Stream` is `!Send` on macOS, the active capture stream lives
//! on a dedicated audio thread controlled via channels.

use std::{
    io::Cursor,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

const TARGET_SAMPLE_RATE: u32 = 16_000;

#[derive(Debug, Clone)]
pub struct RecordedAudio {
    pub wav_bytes: Vec<u8>,
    pub duration_ms: u64,
    pub peak_level: f32,
}

enum AudioCmd {
    Start(mpsc::Sender<Result<(), String>>),
    Stop(mpsc::Sender<Result<RecordedAudio, String>>),
    Cancel,
}

struct AudioWorkerHandle {
    tx: mpsc::Sender<AudioCmd>,
    level_bits: Arc<AtomicU32>,
}

static WORKER: OnceLock<AudioWorkerHandle> = OnceLock::new();

fn worker() -> &'static AudioWorkerHandle {
    WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<AudioCmd>();
        let level_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let level_ref = Arc::clone(&level_bits);

        thread::Builder::new()
            .name("omnia-audio".into())
            .spawn(move || audio_thread_loop(rx, level_ref))
            .expect("failed to spawn omnia-audio thread");

        AudioWorkerHandle { tx, level_bits }
    })
}

/// Starts capturing audio from the default system microphone.
pub fn start_recording() -> Result<(), String> {
    let (reply_tx, reply_rx) = mpsc::channel();
    worker()
        .tx
        .send(AudioCmd::Start(reply_tx))
        .map_err(|_| "Audio worker unavailable".to_owned())?;
    reply_rx
        .recv()
        .map_err(|_| "Audio worker dropped reply".to_owned())?
}

/// Stops capturing and encodes the recorded speech into 16kHz mono WAV bytes.
pub fn stop_recording() -> Result<RecordedAudio, String> {
    let (reply_tx, reply_rx) = mpsc::channel();
    worker()
        .tx
        .send(AudioCmd::Stop(reply_tx))
        .map_err(|_| "Audio worker unavailable".to_owned())?;
    reply_rx
        .recv()
        .map_err(|_| "Audio worker dropped reply".to_owned())?
}

/// Cancels any active capture and discards recorded samples.
pub fn cancel_recording() {
    let _ = worker().tx.send(AudioCmd::Cancel);
}

/// Returns the current smoothed microphone input level in `[0.0, 1.0]`.
pub fn current_level() -> f32 {
    f32::from_bits(worker().level_bits.load(Ordering::Relaxed))
}

/// Briefly opens the default input stream to trigger macOS TCC microphone consent.
pub fn probe_microphone_permission() -> Result<(), String> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| "No default input microphone found".to_owned())?;
    let config = device
        .default_input_config()
        .map_err(|e| format!("Default input config error: {e}"))?;
    let stream = device
        .build_input_stream(
            &config.into(),
            |_data: &[f32], _| {},
            |_err| {},
            None,
        )
        .map_err(|e| format!("Failed to probe microphone: {e}"))?;
    let _ = stream.play();
    thread::sleep(std::time::Duration::from_millis(80));
    drop(stream);
    Ok(())
}

struct ActiveCapture {
    _stream: cpal::Stream,
    samples: Arc<Mutex<Vec<f32>>>,
    source_rate: u32,
    started_at: Instant,
    peak_bits: Arc<AtomicU32>,
}

fn audio_thread_loop(rx: mpsc::Receiver<AudioCmd>, level_bits: Arc<AtomicU32>) {
    let mut active: Option<ActiveCapture> = None;

    while let Ok(cmd) = rx.recv() {
        match cmd {
            AudioCmd::Start(reply) => {
                // Drop any stale capture first.
                active = None;
                level_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
                match begin_capture(Arc::clone(&level_bits)) {
                    Ok(cap) => {
                        active = Some(cap);
                        let _ = reply.send(Ok(()));
                    }
                    Err(err) => {
                        let _ = reply.send(Err(err));
                    }
                }
            }
            AudioCmd::Stop(reply) => {
                level_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
                let res = match active.take() {
                    Some(cap) => finish_capture(cap),
                    None => Err("No active recording".to_owned()),
                };
                let _ = reply.send(res);
            }
            AudioCmd::Cancel => {
                active = None;
                level_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
            }
        }
    }
}

fn begin_capture(level_bits: Arc<AtomicU32>) -> Result<ActiveCapture, String> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| "未检测到可用麦克风设备".to_owned())?;
    let supported = device
        .default_input_config()
        .map_err(|e| format!("无法获取麦克风配置: {e}"))?;

    let sample_format = supported.sample_format();
    let source_rate = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let stream_config: cpal::StreamConfig = supported.into();

    let samples = Arc::new(Mutex::new(Vec::<f32>::with_capacity(
        (source_rate as usize) * 8,
    )));
    let peak_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));

    let samples_cb = Arc::clone(&samples);
    let level_cb = Arc::clone(&level_bits);
    let peak_cb = Arc::clone(&peak_bits);

    let err_fn = |err| {
        eprintln!("[omnia-audio] stream error: {err}");
    };

    let stream = match sample_format {
        cpal::SampleFormat::F32 => device.build_input_stream(
            &stream_config,
            move |data: &[f32], _| {
                push_interleaved_samples(data.iter().copied(), channels, &samples_cb, &level_cb, &peak_cb);
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            &stream_config,
            move |data: &[i16], _| {
                push_interleaved_samples(
                    data.iter().map(|&s| s as f32 / i16::MAX as f32),
                    channels,
                    &samples_cb,
                    &level_cb,
                    &peak_cb,
                );
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_input_stream(
            &stream_config,
            move |data: &[u16], _| {
                push_interleaved_samples(
                    data.iter().map(|&s| (s as f32 / u16::MAX as f32) * 2.0 - 1.0),
                    channels,
                    &samples_cb,
                    &level_cb,
                    &peak_cb,
                );
            },
            err_fn,
            None,
        ),
        other => return Err(format!("Unsupported microphone format: {other:?}")),
    }
    .map_err(|e| format!("启动麦克风录音失败: {e}"))?;

    stream
        .play()
        .map_err(|e| format!("无法播放录音输入流: {e}"))?;

    Ok(ActiveCapture {
        _stream: stream,
        samples,
        source_rate,
        started_at: Instant::now(),
        peak_bits,
    })
}

fn push_interleaved_samples<I: Iterator<Item = f32>>(
    mut iter: I,
    channels: usize,
    buf: &Arc<Mutex<Vec<f32>>>,
    level_bits: &Arc<AtomicU32>,
    peak_bits: &Arc<AtomicU32>,
) {
    let ch = channels.max(1);
    let mut mono = Vec::new();
    let mut sum_sq = 0.0f32;
    let mut count = 0usize;

    loop {
        let Some(first) = iter.next() else {
            break;
        };
        let mut acc = first;
        for _ in 1..ch {
            if let Some(v) = iter.next() {
                acc += v;
            }
        }
        let m = (acc / ch as f32).clamp(-1.0, 1.0);
        mono.push(m);
        sum_sq += m * m;
        count += 1;
    }

    if count > 0 {
        let rms = (sum_sq / count as f32).sqrt();
        // Boost typical speech RMS (~0.02..0.25) into a responsive 0..1 visual meter.
        let visual = (rms * 5.0).clamp(0.0, 1.0);
        let prev = f32::from_bits(level_bits.load(Ordering::Relaxed));
        let smoothed = prev * 0.55 + visual * 0.45;
        level_bits.store(smoothed.to_bits(), Ordering::Relaxed);

        let prev_peak = f32::from_bits(peak_bits.load(Ordering::Relaxed));
        if rms > prev_peak {
            peak_bits.store(rms.to_bits(), Ordering::Relaxed);
        }
    }

    if let Ok(mut guard) = buf.lock() {
        guard.extend_from_slice(&mono);
    }
}

fn finish_capture(cap: ActiveCapture) -> Result<RecordedAudio, String> {
    let duration_ms = cap.started_at.elapsed().as_millis() as u64;
    let peak_level = f32::from_bits(cap.peak_bits.load(Ordering::Relaxed));
    drop(cap._stream);

    let raw = cap
        .samples
        .lock()
        .map_err(|_| "Audio buffer lock poisoned".to_owned())?
        .clone();

    if raw.is_empty() {
        return Err("没有录到音频内容".to_owned());
    }

    let resampled = resample_linear(&raw, cap.source_rate, TARGET_SAMPLE_RATE);
    let wav_bytes = encode_wav_16k_mono(&resampled)?;
    Ok(RecordedAudio {
        wav_bytes,
        duration_ms,
        peak_level,
    })
}

pub fn resample_linear(input: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if input.is_empty() || src_rate == 0 || dst_rate == 0 {
        return Vec::new();
    }
    if src_rate == dst_rate {
        return input.to_vec();
    }
    let ratio = src_rate as f64 / dst_rate as f64;
    let out_len = ((input.len() as f64) / ratio).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = i as f64 * ratio;
        let idx = src_pos.floor() as usize;
        let frac = (src_pos - idx as f64) as f32;
        let s0 = input[idx.min(input.len() - 1)];
        let s1 = input[(idx + 1).min(input.len() - 1)];
        out.push(s0 + (s1 - s0) * frac);
    }
    out
}

pub fn encode_wav_16k_mono(samples: &[f32]) -> Result<Vec<u8>, String> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: TARGET_SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut cursor = Cursor::new(Vec::<u8>::with_capacity(samples.len() * 2 + 44));
    {
        let mut writer = hound::WavWriter::new(&mut cursor, spec)
            .map_err(|e| format!("WAV writer init failed: {e}"))?;
        for &s in samples {
            let pcm = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
            writer
                .write_sample(pcm)
                .map_err(|e| format!("WAV write sample failed: {e}"))?;
        }
        writer
            .finalize()
            .map_err(|e| format!("WAV finalize failed: {e}"))?;
    }
    Ok(cursor.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_and_encodes_valid_wav() {
        let src = vec![0.25f32; 4800]; // 0.1s at 48kHz
        let dst = resample_linear(&src, 48_000, 16_000);
        assert_eq!(dst.len(), 1600);
        let wav = encode_wav_16k_mono(&dst).unwrap();
        assert!(wav.starts_with(b"RIFF"));
        assert!(wav.len() > 3200);
    }
}
