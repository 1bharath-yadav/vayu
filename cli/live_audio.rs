//! OS-agnostic `LiveAudioDuplex` trait, zero-dep speech resampler (`48k ↔ 16k / 24k`),
//! lock-free `cpal 0.18.2` + `rtrb 0.4.1` desktop backend, Android bearer-authenticated `127.0.0.1:7880/audio`
//! framed PCM16 loopback backend, and half-duplex echo-tail cooldown that resets immediately
//! on explicit barge-in flush.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::mpsc;
use vayu_core::Result;

#[cfg_attr(all(target_os = "android", not(test)), allow(dead_code))]
pub const LIVE_INPUT_RATE: u32 = 16_000;
pub const LIVE_OUTPUT_RATE: u32 = 24_000;
pub const ECHO_TAIL_COOLDOWN_MS: u64 = 200;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub const ANDROID_AUDIO_ADDR: &str = "127.0.0.1:7880";

const FRAME_MIC_PCM16: u8 = 0x01;
const FRAME_SPK_PCM16: u8 = 0x02;
const FRAME_FLUSH: u8 = 0x03;
const FRAME_MUTE: u8 = 0x04;
const FRAME_STOP: u8 = 0x05;
const MAX_FRAME_LEN: usize = 256 * 1024;

/// One captured 16 kHz mono signed 16-bit LE PCM chunk paired with normalized dBFS RMS level.
#[derive(Debug, Clone)]
pub struct AudioChunk {
    pub pcm16k: Vec<u8>,
    pub level: f32,
}

/// Cross-platform full-/half-duplex audio interface used by `cli/live_runner.rs`.
pub trait LiveAudioDuplex: Send {
    fn start_capture(&mut self, tx: mpsc::Sender<AudioChunk>) -> Result<()>;
    fn enqueue_playback(&mut self, pcm24k: &[u8]) -> Result<()>;
    fn flush_playback(&mut self);
    #[allow(dead_code)]
    fn set_mic_muted(&mut self, muted: bool);
    fn stop(&mut self);
}

/// Synthesize a soft 140 ms dual-harmonic "warmed up & ready" chime (24 kHz mono s16 LE PCM).
/// Zero external audio files, zero dependencies — works across Linux, Windows, and Android.
pub fn ready_chime_pcm24k() -> Vec<u8> {
    let total_samples = (LIVE_OUTPUT_RATE as usize * 140) / 1000;
    let half = total_samples / 2;
    let mut pcm = Vec::with_capacity(total_samples * 2);
    for i in 0..total_samples {
        let freq = if i < half { 523.25_f32 } else { 783.99_f32 }; // C5 -> G5
        let local = if i < half { i } else { i - half } as f32;
        let seg_len = if i < half { half } else { total_samples - half } as f32;
        let env = (local / (LIVE_OUTPUT_RATE as f32 * 0.008)).min(1.0)
            * ((seg_len - local) / (LIVE_OUTPUT_RATE as f32 * 0.025)).clamp(0.0, 1.0);
        let t = i as f32 / LIVE_OUTPUT_RATE as f32;
        let sample = ((2.0 * std::f32::consts::PI * freq * t).sin() * 0.14 * env * 32767.0) as i16;
        pcm.extend_from_slice(&sample.to_le_bytes());
    }
    pcm
}

#[inline]
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Lock-free half-duplex / echo-tail gate shared with audio callbacks.
/// `request_flush()` clears `cooldown_until_ms` and `playing_until_ms` immediately so
/// barge-in speech opens the mic without clipping the start of the interruption.
#[derive(Debug, Clone, Default)]
pub struct DuplexGate {
    pub full_duplex: bool,
    pub mic_muted: Arc<AtomicBool>,
    pub flush_requested: Arc<AtomicBool>,
    pub playing_until_ms: Arc<AtomicU64>,
    pub cooldown_until_ms: Arc<AtomicU64>,
}

impl DuplexGate {
    pub fn new(full_duplex: bool) -> Self {
        Self { full_duplex, ..Default::default() }
    }

    pub fn note_playback_enqueued(&self, sample_count_24k: usize, now: u64) {
        let dur_ms = ((sample_count_24k as u64) * 1000) / u64::from(LIVE_OUTPUT_RATE);
        let prev = self.playing_until_ms.load(Ordering::Relaxed);
        let end = prev.max(now).saturating_add(dur_ms.max(1));
        self.playing_until_ms.store(end, Ordering::Relaxed);
        self.cooldown_until_ms
            .store(end.saturating_add(ECHO_TAIL_COOLDOWN_MS), Ordering::Relaxed);
    }

    pub fn request_flush(&self) {
        self.flush_requested.store(true, Ordering::Release);
        // Reset playback and echo-tail timers immediately on explicit barge-in / stop.
        self.playing_until_ms.store(0, Ordering::Release);
        self.cooldown_until_ms.store(0, Ordering::Release);
    }

    pub fn should_gate_mic(&self, now: u64) -> bool {
        if self.mic_muted.load(Ordering::Relaxed) {
            return true;
        }
        if self.full_duplex {
            return false;
        }
        now < self.cooldown_until_ms.load(Ordering::Acquire)
    }
}

/// Zero-dependency linear resampler optimized for speech (`48k ↔ 16k/24k`, `44.1k` fallback).
#[cfg_attr(all(target_os = "android", not(test)), allow(dead_code))]
pub fn resample_mono_f32(input: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if input.is_empty() || src_rate == 0 || dst_rate == 0 {
        return Vec::new();
    }
    if src_rate == dst_rate {
        return input.to_vec();
    }
    // Exact integer boxcar averaging for clean speech downsampling (e.g. 48k -> 16k = 3:1, 48k -> 24k = 2:1).
    if src_rate > dst_rate && src_rate.is_multiple_of(dst_rate) {
        let step = (src_rate / dst_rate) as usize;
        let out_len = input.len() / step;
        let mut out = Vec::with_capacity(out_len);
        for chunk in input.chunks_exact(step) {
            let sum: f32 = chunk.iter().copied().sum();
            out.push(sum / step as f32);
        }
        return out;
    }
    // Linear interpolation for upsampling (24k -> 48k) and non-integer ratios (44.1k <-> 16k/24k).
    let ratio = src_rate as f64 / dst_rate as f64;
    let out_len = ((input.len() as f64) / ratio).floor().max(1.0) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        let a = input[idx.min(input.len() - 1)];
        let b = input[(idx + 1).min(input.len() - 1)];
        out.push(a + (b - a) * frac);
    }
    out
}

#[cfg_attr(all(target_os = "android", not(test)), allow(dead_code))]
pub fn f32_to_pcm16_le(samples: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

#[cfg_attr(all(target_os = "android", not(test)), allow(dead_code))]
pub fn pcm16_le_to_f32(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(2)
        .map(|c| f32::from(i16::from_le_bytes([c[0], c[1]])) / 32768.0)
        .collect()
}

fn write_audio_frame(w: &mut impl std::io::Write, frame_type: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut head = [0u8; 5];
    head[0] = frame_type;
    head[1..5].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    w.write_all(&head)?;
    if !payload.is_empty() {
        w.write_all(payload)?;
    }
    w.flush()
}

fn read_audio_frame(r: &mut impl std::io::Read) -> std::io::Result<(u8, Vec<u8>)> {
    let mut head = [0u8; 5];
    r.read_exact(&mut head)?;
    let frame_type = head[0];
    let len = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if len > MAX_FRAME_LEN {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("audio frame length {len} exceeds {MAX_FRAME_LEN}"),
        ));
    }
    let mut payload = vec![0u8; len];
    if len > 0 {
        r.read_exact(&mut payload)?;
    }
    Ok((frame_type, payload))
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn read_http_upgrade_head(r: &mut impl std::io::Read) -> std::io::Result<String> {
    let mut buf = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    while buf.len() < 4096 {
        r.read_exact(&mut byte)?;
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            return Ok(String::from_utf8_lossy(&buf).into_owned());
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        "HTTP upgrade response header exceeded 4096 bytes",
    ))
}

/// Android loopback PCM16 duplex backend talking to `VayuAccessibilityService` on
/// bearer-authenticated `127.0.0.1:7880/audio` (HTTP 101 upgrade -> `[type:u8][len:u32 LE][payload]`).
pub struct AndroidLiveAudio {
    pub gate: DuplexGate,
    writer: std::net::TcpStream,
    reader: Option<std::net::TcpStream>,
    stop_flag: Arc<AtomicBool>,
    rx_thread: Option<std::thread::JoinHandle<()>>,
}

impl AndroidLiveAudio {
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub fn connect(addr: &str, full_duplex: bool) -> Result<Self> {
        use std::io::Write;
        use std::net::{SocketAddr, TcpStream};
        use std::time::Duration;
        use vayu_core::VayuError;

        let sock_addr: SocketAddr = addr
            .parse()
            .map_err(|e| VayuError::Runtime(format!("invalid Android audio addr '{addr}': {e}")))?;
        let mut stream = TcpStream::connect_timeout(&sock_addr, Duration::from_millis(300))
            .map_err(|e| VayuError::Runtime(format!("connect Android audio bridge {addr}: {e}")))?;
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));

        let tok = vayu_core::config::Config::load().daemon.auth_token;
        let auth = if tok.trim().is_empty() {
            String::new()
        } else {
            format!("Authorization: Bearer {}\r\n", tok.trim())
        };
        let mode = if full_duplex { "full_duplex" } else { "half_duplex" };
        let req = format!(
            "GET /audio?mode={mode} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Connection: upgrade\r\nUpgrade: vayu-audio\r\n\r\n"
        );
        stream
            .write_all(req.as_bytes())
            .and_then(|_| stream.flush())
            .map_err(|e| VayuError::Runtime(format!("send audio upgrade request: {e}")))?;

        let head = read_http_upgrade_head(&mut stream)
            .map_err(|e| VayuError::Runtime(format!("read audio upgrade response: {e}")))?;
        let status_line = head.lines().next().unwrap_or("");
        if !status_line.contains(" 101 ") {
            return Err(VayuError::Runtime(format!(
                "Android audio bridge rejected upgrade: {status_line}"
            )));
        }

        // Clear read timeout for continuous streaming; shutdown() unblocks reader on stop().
        let _ = stream.set_read_timeout(None);
        let reader = stream
            .try_clone()
            .map_err(|e| VayuError::Runtime(format!("clone Android audio socket: {e}")))?;
        Ok(Self {
            gate: DuplexGate::new(full_duplex),
            writer: stream,
            reader: Some(reader),
            stop_flag: Arc::new(AtomicBool::new(false)),
            rx_thread: None,
        })
    }
}

impl LiveAudioDuplex for AndroidLiveAudio {
    fn start_capture(&mut self, tx: mpsc::Sender<AudioChunk>) -> Result<()> {
        let mut reader = self
            .reader
            .take()
            .ok_or_else(|| vayu_core::VayuError::Runtime("AndroidLiveAudio capture already started".into()))?;
        let gate = self.gate.clone();
        let stop_flag = self.stop_flag.clone();
        let handle = std::thread::Builder::new()
            .name("vayu-android-audio-rx".into())
            .spawn(move || {
                while !stop_flag.load(Ordering::Acquire) {
                    let (frame_type, payload) = match read_audio_frame(&mut reader) {
                        Ok(f) => f,
                        Err(_) => break,
                    };
                    if frame_type != FRAME_MIC_PCM16 || payload.is_empty() {
                        continue;
                    }
                    if gate.should_gate_mic(now_ms()) {
                        continue;
                    }
                    let level = crate::voice_io::compute_pcm_dbfs_norm(&payload);
                    if tx.try_send(AudioChunk { pcm16k: payload, level }).is_err() {
                        // Drop chunk on backpressure; only exit when receiver is closed.
                        if tx.is_closed() {
                            break;
                        }
                    }
                }
            })
            .map_err(|e| vayu_core::VayuError::Runtime(format!("spawn audio rx thread: {e}")))?;
        self.rx_thread = Some(handle);
        Ok(())
    }

    fn enqueue_playback(&mut self, pcm24k: &[u8]) -> Result<()> {
        if pcm24k.is_empty() {
            return Ok(());
        }
        self.gate.note_playback_enqueued(pcm24k.len() / 2, now_ms());
        for chunk in pcm24k.chunks(MAX_FRAME_LEN) {
            write_audio_frame(&mut self.writer, FRAME_SPK_PCM16, chunk)
                .map_err(|e| vayu_core::VayuError::Runtime(format!("send speaker frame: {e}")))?;
        }
        Ok(())
    }

    fn flush_playback(&mut self) {
        self.gate.request_flush();
        let _ = write_audio_frame(&mut self.writer, FRAME_FLUSH, &[]);
    }

    fn set_mic_muted(&mut self, muted: bool) {
        self.gate.mic_muted.store(muted, Ordering::Relaxed);
        let flag = [u8::from(muted)];
        let _ = write_audio_frame(&mut self.writer, FRAME_MUTE, &flag);
    }

    fn stop(&mut self) {
        self.gate.request_flush();
        if self.stop_flag.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = write_audio_frame(&mut self.writer, FRAME_STOP, &[]);
        let _ = self.writer.shutdown(std::net::Shutdown::Both);
        if let Some(h) = self.rx_thread.take() {
            let _ = h.join();
        }
    }
}

impl Drop for AndroidLiveAudio {
    fn drop(&mut self) {
        self.stop();
    }
}

/// No-op backend used when no hardware/loopback audio device is available.
#[derive(Default)]
pub struct NoopLiveAudio {
    pub gate: DuplexGate,
}

impl LiveAudioDuplex for NoopLiveAudio {
    fn start_capture(&mut self, _tx: mpsc::Sender<AudioChunk>) -> Result<()> {
        Ok(())
    }
    fn enqueue_playback(&mut self, pcm24k: &[u8]) -> Result<()> {
        self.gate.note_playback_enqueued(pcm24k.len() / 2, now_ms());
        Ok(())
    }
    fn flush_playback(&mut self) {
        self.gate.request_flush();
    }
    fn set_mic_muted(&mut self, muted: bool) {
        self.gate.mic_muted.store(muted, Ordering::Relaxed);
    }
    fn stop(&mut self) {
        self.gate.request_flush();
    }
}

#[cfg(not(target_os = "android"))]
pub struct CpalLiveAudio {
    pub gate: DuplexGate,
    in_stream: Option<cpal::Stream>,
    out_stream: Option<cpal::Stream>,
    out_prod: Option<rtrb::Producer<f32>>,
    out_rate: u32,
}

#[cfg(not(target_os = "android"))]
impl CpalLiveAudio {
    pub fn open(full_duplex: bool) -> Result<Self> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        use vayu_core::VayuError;

        let gate = DuplexGate::new(full_duplex);
        let host = cpal::default_host();
        let out_dev = host
            .default_output_device()
            .ok_or_else(|| VayuError::Unsupported("no default audio output device".into()))?;
        let def_cfg = out_dev
            .default_output_config()
            .map_err(|e| VayuError::Runtime(format!("default_output_config failed: {e}")))?;
        let out_rate = def_cfg.sample_rate();
        let channels = usize::from(def_cfg.channels()).max(1);
        let fmt = def_cfg.sample_format();
        let stream_cfg = cpal::StreamConfig {
            channels: def_cfg.channels(),
            sample_rate: out_rate,
            buffer_size: cpal::BufferSize::Default,
        };

        // ~4 seconds of 48 kHz mono playback ring capacity.
        let (prod, mut cons) = rtrb::RingBuffer::<f32>::new((out_rate as usize) * 4);
        let flush_flag = gate.flush_requested.clone();
        let err_cb = |err| tracing::warn!(error = %err, "cpal output stream error");

        macro_rules! build_out {
            ($T:ty, $conv:expr) => {
                out_dev.build_output_stream(
                    stream_cfg,
                    move |data: &mut [$T], _| {
                        if flush_flag.swap(false, Ordering::AcqRel) {
                            while cons.pop().is_ok() {}
                            data.fill($conv(0.0));
                            return;
                        }
                        for frame in data.chunks_mut(channels) {
                            let s = cons.pop().unwrap_or(0.0);
                            let v = $conv(s);
                            for slot in frame.iter_mut() {
                                *slot = v;
                            }
                        }
                    },
                    err_cb,
                    None,
                )
            };
        }

        let stream = match fmt {
            cpal::SampleFormat::F32 => build_out!(f32, |s: f32| s),
            cpal::SampleFormat::I16 => build_out!(i16, |s: f32| (s.clamp(-1.0, 1.0) * 32767.0) as i16),
            cpal::SampleFormat::I32 => build_out!(i32, |s: f32| (s.clamp(-1.0, 1.0) * i32::MAX as f32) as i32),
            other => {
                return Err(VayuError::Unsupported(format!(
                    "unsupported output sample format: {other:?}"
                )));
            }
        }
        .map_err(|e| VayuError::Runtime(format!("build_output_stream failed: {e}")))?;

        // cpal 0.18.2 returns streams paused on every backend.
        stream
            .play()
            .map_err(|e| VayuError::Runtime(format!("output stream play() failed: {e}")))?;

        Ok(Self { gate, in_stream: None, out_stream: Some(stream), out_prod: Some(prod), out_rate })
    }
}

#[cfg(not(target_os = "android"))]
impl LiveAudioDuplex for CpalLiveAudio {
    fn start_capture(&mut self, tx: mpsc::Sender<AudioChunk>) -> Result<()> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        use vayu_core::VayuError;

        let host = cpal::default_host();
        let in_dev = host
            .default_input_device()
            .ok_or_else(|| VayuError::Unsupported("no default audio input device".into()))?;
        let def_cfg = in_dev
            .default_input_config()
            .map_err(|e| VayuError::Runtime(format!("default_input_config failed: {e}")))?;
        let in_rate = def_cfg.sample_rate();
        let channels = usize::from(def_cfg.channels()).max(1);
        let fmt = def_cfg.sample_format();
        let stream_cfg = cpal::StreamConfig {
            channels: def_cfg.channels(),
            sample_rate: in_rate,
            buffer_size: cpal::BufferSize::Default,
        };

        let gate = self.gate.clone();
        // ~40 ms chunks at hardware rate before downsampling to 16 kHz.
        let target_frames = ((in_rate as usize) * 40 / 1000).max(256);
        let mut accum: Vec<f32> = Vec::with_capacity(target_frames * 2);
        // Reuse mono scratch buffer across real-time audio callbacks (zero per-callback heap alloc).
        let mut mono: Vec<f32> = Vec::with_capacity(target_frames);
        let err_cb = |err| tracing::warn!(error = %err, "cpal input stream error");

        let push_block = move |mono: &[f32], buf: &mut Vec<f32>| {
            if gate.should_gate_mic(now_ms()) {
                buf.clear();
                return;
            }
            buf.extend_from_slice(mono);
            if buf.len() >= target_frames {
                let rs = resample_mono_f32(buf, in_rate, LIVE_INPUT_RATE);
                buf.clear();
                let pcm16k = f32_to_pcm16_le(&rs);
                let level = crate::voice_io::compute_pcm_dbfs_norm(&pcm16k);
                let _ = tx.try_send(AudioChunk { pcm16k, level });
            }
        };

        macro_rules! build_in {
            ($T:ty, $to_f32:expr) => {{
                let cb = push_block;
                in_dev.build_input_stream(
                    stream_cfg,
                    move |data: &[$T], _| {
                        mono.clear();
                        for frame in data.chunks(channels) {
                            let sum: f32 = frame.iter().map(|&v| $to_f32(v)).sum();
                            mono.push(sum / frame.len() as f32);
                        }
                        cb(&mono, &mut accum);
                    },
                    err_cb,
                    None,
                )
            }};
        }

        let stream = match fmt {
            cpal::SampleFormat::F32 => build_in!(f32, |v: f32| v),
            cpal::SampleFormat::I16 => build_in!(i16, |v: i16| f32::from(v) / 32768.0),
            cpal::SampleFormat::I32 => build_in!(i32, |v: i32| v as f32 / i32::MAX as f32),
            other => {
                return Err(VayuError::Unsupported(format!(
                    "unsupported input sample format: {other:?}"
                )));
            }
        }
        .map_err(|e| VayuError::Runtime(format!("build_input_stream failed: {e}")))?;

        stream
            .play()
            .map_err(|e| VayuError::Runtime(format!("input stream play() failed: {e}")))?;
        self.in_stream = Some(stream);
        Ok(())
    }

    fn enqueue_playback(&mut self, pcm24k: &[u8]) -> Result<()> {
        let f24 = pcm16_le_to_f32(pcm24k);
        if f24.is_empty() {
            return Ok(());
        }
        self.gate.note_playback_enqueued(f24.len(), now_ms());
        let samples = resample_mono_f32(&f24, LIVE_OUTPUT_RATE, self.out_rate);
        if let Some(prod) = &mut self.out_prod {
            for s in samples {
                let _ = prod.push(s);
            }
        }
        Ok(())
    }

    fn flush_playback(&mut self) {
        self.gate.request_flush();
    }

    fn set_mic_muted(&mut self, muted: bool) {
        self.gate.mic_muted.store(muted, Ordering::Relaxed);
    }

    fn stop(&mut self) {
        self.gate.request_flush();
        self.in_stream = None;
        self.out_stream = None;
    }
}

pub fn create_live_audio(full_duplex: bool) -> Box<dyn LiveAudioDuplex> {
    #[cfg(target_os = "android")]
    {
        match AndroidLiveAudio::connect(ANDROID_AUDIO_ADDR, full_duplex) {
            Ok(dev) => return Box::new(dev),
            Err(e) => tracing::warn!(error = %e, "Android audio loopback unavailable; falling back to NoopLiveAudio"),
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        match CpalLiveAudio::open(full_duplex) {
            Ok(dev) => return Box::new(dev),
            Err(e) => tracing::warn!(error = %e, "cpal unavailable; falling back to NoopLiveAudio"),
        }
    }
    Box::new(NoopLiveAudio { gate: DuplexGate::new(full_duplex) })
}


#[cfg(test)]
#[path = "live_audio_tests.rs"]
mod tests;
