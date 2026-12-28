//! In-process Rust audio playback, decoding, DSP, crossfade, and FFT spectrum engine.
//!
//! Replaces external `mpv` and `cava` subprocesses with:
//! - `symphonia` demuxing + native decoding (AAC/ISOMP4, MP3, Vorbis, FLAC, PCM)
//! - System `libopus` FFI decoding for WebM/MKV Opus streams and cached `.webm` files
//! - Progressive HTTP byte-buffered `MediaSource` with full `Seek` + cancellation
//! - Dual-deck equal-power crossfade & instant gapless handoff
//! - 7-band RBJ stereo biquad EQ, loudness normalization, speed resampling, skip-silence
//! - Real-time 1024-pt Hann-windowed `realfft` 32-band logarithmic spectrum analyzer

use std::collections::VecDeque;
use std::f32::consts::PI;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use realfft::{RealFftPlanner, RealToComplex};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, CODEC_TYPE_OPUS, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;
use tokio::sync::mpsc::UnboundedSender;

use crate::equalizer::{EQ_BANDS_HZ, compute_preamp_db, get_eq_preset};

// ── libopus FFI (system libopus for WebM/Opus decoding) ─────────────────────

#[repr(C)]
struct OpusDecoder {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn opus_decoder_create(fs: i32, channels: i32, error: *mut i32) -> *mut OpusDecoder;
    fn opus_decode_float(
        st: *mut OpusDecoder,
        data: *const u8,
        len: i32,
        pcm: *mut f32,
        frame_size: i32,
        decode_fec: i32,
    ) -> i32;
    fn opus_decoder_destroy(st: *mut OpusDecoder);
}

pub(crate) struct OpusSafeDecoder {
    ptr: *mut OpusDecoder,
    pub channels: usize,
    scratch: Vec<f32>,
}

unsafe impl Send for OpusSafeDecoder {}

impl OpusSafeDecoder {
    pub fn new(sample_rate: u32, channels: usize) -> Result<Self, String> {
        const MAX_FRAME_SAMPLES: usize = 5760;
        let ch = channels.clamp(1, 2) as i32;
        let mut err: i32 = 0;
        let ptr = unsafe { opus_decoder_create(sample_rate as i32, ch, &mut err) };
        if ptr.is_null() || err != 0 {
            return Err(format!("opus_decoder_create failed: err={err}"));
        }
        Ok(Self {
            ptr,
            channels: ch as usize,
            scratch: vec![0.0f32; MAX_FRAME_SAMPLES * (ch as usize)],
        })
    }

    pub fn decode_packet(&mut self, packet: &[u8], out_stereo: &mut Vec<f32>) -> Result<usize, String> {
        // Max Opus frame duration is 120ms @ 48 kHz = 5760 samples per channel
        const MAX_FRAME_SAMPLES: usize = 5760;
        let decoded = unsafe {
            opus_decode_float(
                self.ptr,
                packet.as_ptr(),
                packet.len() as i32,
                self.scratch.as_mut_ptr(),
                MAX_FRAME_SAMPLES as i32,
                0,
            )
        };
        if decoded < 0 {
            return Err(format!("opus_decode_float error: {decoded}"));
        }
        let frames = decoded as usize;
        out_stereo.clear();
        out_stereo.reserve(frames * 2);
        if self.channels == 1 {
            for &s in &self.scratch[..frames] {
                out_stereo.push(s);
                out_stereo.push(s);
            }
        } else {
            out_stereo.extend_from_slice(&self.scratch[..frames * 2]);
        }
        Ok(frames)
    }

    pub fn reset_state(&mut self, sample_rate: u32) {
        if !self.ptr.is_null() {
            unsafe { opus_decoder_destroy(self.ptr) };
        }
        let mut err: i32 = 0;
        self.ptr = unsafe { opus_decoder_create(sample_rate as i32, self.channels as i32, &mut err) };
    }
}

impl Drop for OpusSafeDecoder {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { opus_decoder_destroy(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

// ── Public Events & Source Specs ────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum AudioEvent {
    Buffering { deck_id: usize, active: bool },
    Duration { deck_id: usize, duration: f64 },
    Position { deck_id: usize, pos: f64, duration: f64 },
    Ended { deck_id: usize, generation: u64 },
    Error { deck_id: usize, message: String },
    Meter {
        bands: Vec<f32>,
        left_db: f32,
        right_db: f32,
    },
}

#[derive(Debug, Clone)]
pub struct AudioSourceSpec {
    pub url: String,
    pub cached_path: Option<String>,
    pub headers: Vec<(String, String)>,
    pub mime_type: String,
    pub duration_hint: f64,
    pub loudness_db: f64,
}

// ── Progressive HTTP / Memory-Buffered MediaSource ──────────────────────────

struct ProgressiveState {
    buf: Vec<u8>,
    total_len: Option<u64>,
    eof: bool,
    error: Option<String>,
}

struct ProgressiveShared {
    state: Mutex<ProgressiveState>,
    cv: Condvar,
    cancel: Arc<AtomicBool>,
}

struct ProgressiveHttpSource {
    shared: Arc<ProgressiveShared>,
    pos: u64,
}

impl ProgressiveHttpSource {
    fn spawn(
        url: String,
        headers: Vec<(String, String)>,
        cancel: Arc<AtomicBool>,
        client: reqwest::Client,
        rt_handle: &tokio::runtime::Handle,
    ) -> Result<Self, String> {
        let shared = Arc::new(ProgressiveShared {
            state: Mutex::new(ProgressiveState {
                buf: Vec::with_capacity(256 * 1024),
                total_len: None,
                eof: false,
                error: None,
            }),
            cv: Condvar::new(),
            cancel: cancel.clone(),
        });

        let shared_bg = shared.clone();
        rt_handle.spawn(async move {
            let mut offset: u64 = 0;
            let mut attempts = 0u8;
            'outer: loop {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let mut req = client.get(&url);
                for (k, v) in &headers {
                    if k.eq_ignore_ascii_case("range") {
                        continue;
                    }
                    req = req.header(k, v);
                }
                if offset > 0 {
                    req = req.header("Range", format!("bytes={offset}-"));
                }

                let mut resp = match req.send().await {
                    Ok(r) if r.status().is_success() || r.status().as_u16() == 206 => r,
                    Ok(r) => {
                        let mut st = shared_bg.state.lock().unwrap();
                        st.error = Some(format!("HTTP {}", r.status()));
                        st.eof = true;
                        shared_bg.cv.notify_all();
                        break;
                    }
                    Err(e) => {
                        attempts += 1;
                        if attempts >= 3 || cancel.load(Ordering::Relaxed) {
                            let mut st = shared_bg.state.lock().unwrap();
                            st.error = Some(e.to_string());
                            st.eof = true;
                            shared_bg.cv.notify_all();
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        continue;
                    }
                };

                if offset == 0 {
                    if let Some(cl) = resp.content_length() {
                        let mut st = shared_bg.state.lock().unwrap();
                        st.total_len = Some(cl);
                        if cl > 0 && cl <= 32 * 1024 * 1024 {
                            st.buf.reserve(cl as usize);
                        }
                    }
                } else if resp.status().as_u16() == 200 {
                    // Server ignored Range header and restarted from byte 0; reset buffer cleanly
                    // instead of appending duplicate bytes and corrupting audio.
                    offset = 0;
                    let mut st = shared_bg.state.lock().unwrap();
                    st.buf.clear();
                    if let Some(cl) = resp.content_length() {
                        st.total_len = Some(cl);
                    }
                } else if offset > 0 {
                    if let Some(cr) = resp
                        .headers()
                        .get("content-range")
                        .and_then(|v| v.to_str().ok())
                    {
                        if let Some((_, tot)) = cr.rsplit_once('/') {
                            if let Ok(n) = tot.parse::<u64>() {
                                let mut st = shared_bg.state.lock().unwrap();
                                st.total_len = Some(n);
                            }
                        }
                    }
                }

                loop {
                    if cancel.load(Ordering::Relaxed) {
                        break 'outer;
                    }
                    match resp.chunk().await {
                        Ok(Some(chunk)) => {
                            let n = chunk.len() as u64;
                            offset += n;
                            let mut st = shared_bg.state.lock().unwrap();
                            st.buf.extend_from_slice(&chunk);
                            shared_bg.cv.notify_all();
                        }
                        Ok(None) => {
                            let mut st = shared_bg.state.lock().unwrap();
                            if st.total_len.is_none() {
                                st.total_len = Some(st.buf.len() as u64);
                            }
                            st.eof = true;
                            shared_bg.cv.notify_all();
                            break 'outer;
                        }
                        Err(e) => {
                            attempts += 1;
                            if attempts >= 3 || cancel.load(Ordering::Relaxed) {
                                let mut st = shared_bg.state.lock().unwrap();
                                st.error = Some(e.to_string());
                                st.eof = true;
                                shared_bg.cv.notify_all();
                                break 'outer;
                            }
                            tokio::time::sleep(Duration::from_millis(200)).await;
                            break;
                        }
                    }
                }
            }

            let mut st = shared_bg.state.lock().unwrap();
            st.eof = true;
            shared_bg.cv.notify_all();
        });

        // Wait briefly for initial header bytes (up to 32 KiB or EOF)
        {
            let mut st = shared.state.lock().unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while st.buf.len() < 32 * 1024
                && !st.eof
                && !shared.cancel.load(Ordering::Relaxed)
                && Instant::now() < deadline
            {
                let (guard, _) = shared
                    .cv
                    .wait_timeout(st, Duration::from_millis(80))
                    .unwrap();
                st = guard;
            }
            if st.buf.is_empty() {
                if let Some(ref err) = st.error {
                    return Err(err.clone());
                }
            }
        }

        Ok(Self { shared, pos: 0 })
    }
}

impl Read for ProgressiveHttpSource {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let mut st = self.shared.state.lock().unwrap();
        let target = self.pos as usize;
        loop {
            if self.shared.cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "canceled"));
            }
            if st.buf.len() > target {
                let avail = st.buf.len() - target;
                let n = avail.min(out.len());
                out[..n].copy_from_slice(&st.buf[target..target + n]);
                self.pos += n as u64;
                return Ok(n);
            }
            if st.eof {
                if let Some(ref err) = st.error {
                    return Err(io::Error::new(io::ErrorKind::Other, err.clone()));
                }
                return Ok(0);
            }
            let (guard, _) = self
                .shared
                .cv
                .wait_timeout(st, Duration::from_millis(100))
                .unwrap();
            st = guard;
        }
    }
}

impl Seek for ProgressiveHttpSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let st = self.shared.state.lock().unwrap();
        let len = st.total_len.unwrap_or(st.buf.len() as u64);
        let new_pos: i64 = match pos {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::Current(delta) => self.pos as i64 + delta,
            SeekFrom::End(delta) => len as i64 + delta,
        };
        if new_pos < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "negative seek position",
            ));
        }
        self.pos = new_pos as u64;
        Ok(self.pos)
    }
}

impl MediaSource for ProgressiveHttpSource {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        let st = self.shared.state.lock().unwrap();
        st.total_len.or_else(|| if st.eof { Some(st.buf.len() as u64) } else { None })
    }
}

// ── 7-Band Stereo Biquad EQ (RBJ Audio EQ Cookbook) ─────────────────────────

#[derive(Debug, Clone, Copy)]
pub struct BiquadCoeffs {
    pub b0: f32,
    pub b1: f32,
    pub b2: f32,
    pub a1: f32,
    pub a2: f32,
}

impl Default for BiquadCoeffs {
    fn default() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BiquadState {
    z1_l: f32,
    z2_l: f32,
    z1_r: f32,
    z2_r: f32,
}

impl BiquadState {
    #[inline]
    pub fn process_stereo(&mut self, c: &BiquadCoeffs, l: f32, r: f32) -> (f32, f32) {
        let out_l = c.b0 * l + self.z1_l;
        self.z1_l = c.b1 * l - c.a1 * out_l + self.z2_l;
        self.z2_l = c.b2 * l - c.a2 * out_l;

        let out_r = c.b0 * r + self.z1_r;
        self.z1_r = c.b1 * r - c.a1 * out_r + self.z2_r;
        self.z2_r = c.b2 * r - c.a2 * out_r;
        (out_l, out_r)
    }
}

pub fn design_low_shelf(sample_rate: f32, freq: f32, gain_db: f32) -> BiquadCoeffs {
    if gain_db.abs() < 0.01 {
        return BiquadCoeffs::default();
    }
    let a = 10.0f32.powf(gain_db / 40.0);
    let w0 = 2.0 * PI * freq / sample_rate.max(8000.0);
    let cos_w0 = w0.cos();
    let sin_w0 = w0.sin();
    let alpha = sin_w0 / 2.0 * ((a + 1.0 / a) * (1.0 / 0.9 - 1.0) + 2.0).max(0.01).sqrt();
    let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

    let b0 = a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
    let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0);
    let b2 = a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
    let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
    let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0);
    let a2 = (a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha;

    BiquadCoeffs {
        b0: b0 / a0,
        b1: b1 / a0,
        b2: b2 / a0,
        a1: a1 / a0,
        a2: a2 / a0,
    }
}

pub fn design_high_shelf(sample_rate: f32, freq: f32, gain_db: f32) -> BiquadCoeffs {
    if gain_db.abs() < 0.01 {
        return BiquadCoeffs::default();
    }
    let a = 10.0f32.powf(gain_db / 40.0);
    let clamped_f = freq.min(sample_rate * 0.45);
    let w0 = 2.0 * PI * clamped_f / sample_rate.max(8000.0);
    let cos_w0 = w0.cos();
    let sin_w0 = w0.sin();
    let alpha = sin_w0 / 2.0 * ((a + 1.0 / a) * (1.0 / 0.9 - 1.0) + 2.0).max(0.01).sqrt();
    let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

    let b0 = a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
    let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0);
    let b2 = a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
    let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
    let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos_w0);
    let a2 = (a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha;

    BiquadCoeffs {
        b0: b0 / a0,
        b1: b1 / a0,
        b2: b2 / a0,
        a1: a1 / a0,
        a2: a2 / a0,
    }
}

pub fn design_peaking_eq(sample_rate: f32, freq: f32, q: f32, gain_db: f32) -> BiquadCoeffs {
    if gain_db.abs() < 0.01 {
        return BiquadCoeffs::default();
    }
    let a = 10.0f32.powf(gain_db / 40.0);
    let clamped_f = freq.min(sample_rate * 0.46);
    let w0 = 2.0 * PI * clamped_f / sample_rate.max(8000.0);
    let cos_w0 = w0.cos();
    let alpha = w0.sin() / (2.0 * q.max(0.2));

    let b0 = 1.0 + alpha * a;
    let b1 = -2.0 * cos_w0;
    let b2 = 1.0 - alpha * a;
    let a0 = 1.0 + alpha / a;
    let a1 = -2.0 * cos_w0;
    let a2 = 1.0 - alpha / a;

    BiquadCoeffs {
        b0: b0 / a0,
        b1: b1 / a0,
        b2: b2 / a0,
        a1: a1 / a0,
        a2: a2 / a0,
    }
}

#[derive(Debug, Clone)]
pub struct EqFilterChain {
    pub enabled: bool,
    pub preamp_linear: f32,
    pub coeffs: [BiquadCoeffs; 7],
    pub states: [BiquadState; 7],
}

impl EqFilterChain {
    pub fn new(sample_rate: f32, preset_id: &str) -> Self {
        let mut chain = Self {
            enabled: false,
            preamp_linear: 1.0,
            coeffs: [BiquadCoeffs::default(); 7],
            states: [BiquadState::default(); 7],
        };
        chain.update_preset(sample_rate, preset_id);
        chain
    }

    pub fn update_gains(&mut self, sample_rate: f32, gains_db: &[f64; 7]) {
        let any_nonzero = gains_db.iter().any(|&g| g.abs() >= 0.05);
        self.enabled = any_nonzero;
        let preamp_db = compute_preamp_db(gains_db) as f32;
        self.preamp_linear = 10.0f32.powf(preamp_db / 20.0);

        for (i, &hz) in EQ_BANDS_HZ.iter().enumerate() {
            let g = gains_db[i] as f32;
            self.coeffs[i] = match i {
                0 => design_low_shelf(sample_rate, hz as f32, g),
                6 => design_high_shelf(sample_rate, hz as f32, g),
                _ => design_peaking_eq(sample_rate, hz as f32, 1.1, g),
            };
        }
    }

    pub fn update_preset(&mut self, sample_rate: f32, preset_id: &str) {
        let preset = get_eq_preset(preset_id);
        self.update_gains(sample_rate, &preset.gains_db);
    }

    #[inline]
    pub fn process_stereo(&mut self, mut l: f32, mut r: f32) -> (f32, f32) {
        if !self.enabled {
            return (l, r);
        }
        l *= self.preamp_linear;
        r *= self.preamp_linear;
        for i in 0..7 {
            (l, r) = self.states[i].process_stereo(&self.coeffs[i], l, r);
        }
        (l, r)
    }
}

// ── Real-Time 1024-pt realfft 32-Band Spectrum Analyzer ───────────────────────

pub const FFT_SIZE: usize = 1024;
pub const SPECTRUM_BANDS: usize = 32;

pub struct SpectrumAnalyzer {
    fft: Arc<dyn RealToComplex<f32>>,
    hann: Vec<f32>,
    input: Vec<f32>,
    spectrum: Vec<realfft::num_complex::Complex<f32>>,
    prev_bars: Vec<f32>,
    sample_rate: f32,
}

impl SpectrumAnalyzer {
    pub fn new(sample_rate: u32) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let spectrum = fft.make_output_vec();
        let hann: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos()))
            .collect();
        Self {
            fft,
            hann,
            input: vec![0.0; FFT_SIZE],
            spectrum,
            prev_bars: vec![0.0; SPECTRUM_BANDS],
            sample_rate: sample_rate.max(8000) as f32,
        }
    }

    pub fn compute_bands(&mut self, mono_samples: &[f32]) -> Vec<f32> {
        let len = mono_samples.len().min(FFT_SIZE);
        for (i, x) in self.input.iter_mut().enumerate() {
            let s = if i < len { mono_samples[i] } else { 0.0 };
            *x = s * self.hann[i];
        }
        let _ = self.fft.process(&mut self.input, &mut self.spectrum);

        let bin_hz = self.sample_rate / FFT_SIZE as f32;
        let max_bin = self.spectrum.len().saturating_sub(1);
        let min_freq = 36.0f32;
        let max_freq = (self.sample_rate * 0.44).min(16_000.0);
        let ratio = max_freq / min_freq;

        let mut bars = Vec::with_capacity(SPECTRUM_BANDS);
        for b in 0..SPECTRUM_BANDS {
            let f0 = min_freq * ratio.powf(b as f32 / SPECTRUM_BANDS as f32);
            let f1 = min_freq * ratio.powf((b + 1) as f32 / SPECTRUM_BANDS as f32);
            let bin0 = ((f0 / bin_hz).floor() as usize).clamp(1, max_bin);
            let bin1 = ((f1 / bin_hz).ceil() as usize).clamp(bin0 + 1, max_bin + 1);

            let mut energy = 0.0f32;
            let count = (bin1 - bin0).max(1) as f32;
            for k in bin0..bin1 {
                let c = self.spectrum[k];
                let mag = (c.re * c.re + c.im * c.im).sqrt() / (FFT_SIZE as f32 * 0.25);
                energy += mag;
            }
            let avg = energy / count;
            // Subtle high-frequency tilt + log dB compression into [0.0..1.0]
            let tilt = 1.0 + (b as f32 / SPECTRUM_BANDS as f32) * 0.85;
            let db = 20.0 * (avg * tilt + 1e-6).log10();
            let norm = ((db + 52.0) / 48.0).clamp(0.0, 1.0).powf(1.15);

            // Fast attack, smooth decay
            let prev = self.prev_bars[b];
            let smoothed = if norm >= prev {
                prev * 0.25 + norm * 0.75
            } else {
                prev * 0.76 + norm * 0.24
            };
            self.prev_bars[b] = smoothed;
            bars.push(smoothed);
        }
        bars
    }
}

// ── Mixer & Dual-Deck State ─────────────────────────────────────────────────

const RING_CAPACITY_FRAMES: usize = 48_000 * 4; // 4 seconds interleaved stereo at 48 kHz

#[derive(Default)]
struct DeckRing {
    active: bool,
    src_rate: u32,
    samples: VecDeque<f32>, // interleaved L, R
    frac_pos: f64,
    played_frames: u64,
    duration_secs: f64,
    loudness_db: f64,
    eof_reached: bool,
    eof_emitted: bool,
    buffering: bool,
    silence_frames: u64,
    generation: u64,
}

impl DeckRing {
    fn ensure_capacity(&mut self) {
        let target = RING_CAPACITY_FRAMES * 2;
        if self.samples.capacity() < target {
            self.samples.reserve(target - self.samples.capacity());
        }
    }

    fn reset_for_track(&mut self, generation: u64, duration_hint: f64, loudness_db: f64) {
        self.ensure_capacity();
        self.active = true;
        self.src_rate = 48_000;
        self.samples.clear();
        self.frac_pos = 0.0;
        self.played_frames = 0;
        self.duration_secs = duration_hint;
        self.loudness_db = loudness_db;
        self.eof_reached = false;
        self.eof_emitted = false;
        self.buffering = true;
        self.silence_frames = 0;
        self.generation = generation;
    }

    fn clear_stop(&mut self, generation: u64) {
        self.active = false;
        self.samples.clear();
        self.frac_pos = 0.0;
        self.played_frames = 0;
        self.eof_reached = true;
        self.eof_emitted = true;
        self.buffering = false;
        self.silence_frames = 0;
        self.generation = generation;
    }

    #[inline]
    fn available_frames(&self) -> usize {
        self.samples.len() / 2
    }

    #[inline]
    fn pos_secs(&self) -> f64 {
        if self.src_rate == 0 {
            return 0.0;
        }
        (self.played_frames as f64 + self.frac_pos) / self.src_rate as f64
    }

    /// Sample one interpolated stereo frame from `samples` and advance `frac_pos`.
    fn next_stereo_frame(
        &mut self,
        out_rate: u32,
        speed: f64,
        skip_silence: bool,
    ) -> Option<(f32, f32)> {
        let avail = self.available_frames();
        if avail < 2 {
            return None;
        }

        // Skip silence lookahead: if current frame RMS < -42 dBFS (~0.008) for > 0.35s
        let mut effective_speed = speed;
        if skip_silence && avail > 1024 {
            let l0 = self.samples[0];
            let r0 = self.samples[1];
            let amp = (l0 * l0 + r0 * r0) * 0.5;
            if amp < 0.000064 {
                self.silence_frames += 1;
                if self.silence_frames > (out_rate as u64 / 3) && avail > 2048 {
                    effective_speed = (speed * 4.5).min(8.0);
                }
            } else {
                self.silence_frames = 0;
            }
        } else {
            self.silence_frames = 0;
        }

        let idx0 = self.frac_pos.floor() as usize;
        let idx1 = idx0 + 1;
        if idx1 >= avail {
            return None;
        }
        let frac = (self.frac_pos - idx0 as f64) as f32;
        let base0 = idx0 * 2;
        let base1 = idx1 * 2;
        let l = self.samples[base0] + (self.samples[base1] - self.samples[base0]) * frac;
        let r = self.samples[base0 + 1] + (self.samples[base1 + 1] - self.samples[base0 + 1]) * frac;

        let step = (self.src_rate as f64 / out_rate.max(8000) as f64) * effective_speed;
        self.frac_pos += step;
        let consume = self.frac_pos.floor() as usize;
        if consume > 0 {
            let to_drop = consume.min(avail.saturating_sub(1));
            self.samples.drain(..to_drop * 2);
            self.frac_pos -= to_drop as f64;
            self.played_frames += to_drop as u64;
        }

        Some((l, r))
    }
}

#[derive(Default)]
struct CrossfadeState {
    active: bool,
    from_deck: usize,
    to_deck: usize,
    elapsed_frames: u64,
    total_frames: u64,
}

struct SharedMixer {
    decks: [DeckRing; 2],
    active_deck: usize,
    paused: bool,
    volume: f32,
    speed: f64,
    loudness_norm: bool,
    skip_silence: bool,
    out_rate: u32,
    eq: EqFilterChain,
    crossfade: CrossfadeState,
    fft_ring: Vec<f32>,
    fft_write_idx: usize,
    sq_sum_l: f64,
    sq_sum_r: f64,
    meter_samples: u64,
}

impl SharedMixer {
    fn new(out_rate: u32) -> Self {
        Self {
            decks: [DeckRing::default(), DeckRing::default()],
            active_deck: 0,
            paused: false,
            volume: 0.75,
            speed: 1.0,
            loudness_norm: true,
            skip_silence: false,
            out_rate,
            eq: EqFilterChain::new(out_rate as f32, "flat"),
            crossfade: CrossfadeState::default(),
            fft_ring: vec![0.0; FFT_SIZE],
            fft_write_idx: 0,
            sq_sum_l: 0.0,
            sq_sum_r: 0.0,
            meter_samples: 0,
        }
    }

    fn take_stereo_db(&mut self) -> (f32, f32) {
        if self.paused || self.meter_samples == 0 {
            self.sq_sum_l = 0.0;
            self.sq_sum_r = 0.0;
            self.meter_samples = 0;
            return (-60.0, -60.0);
        }
        let n = self.meter_samples as f64;
        let rms_l = (self.sq_sum_l / n).sqrt().max(1e-4);
        let rms_r = (self.sq_sum_r / n).sqrt().max(1e-4);
        self.sq_sum_l = 0.0;
        self.sq_sum_r = 0.0;
        self.meter_samples = 0;
        let db_l = (20.0 * rms_l.log10()).clamp(-60.0, 0.0) as f32;
        let db_r = (20.0 * rms_r.log10()).clamp(-60.0, 0.0) as f32;
        (db_l, db_r)
    }

    #[inline]
    fn push_fft_mono(&mut self, mono: f32) {
        self.fft_ring[self.fft_write_idx] = mono;
        self.fft_write_idx = (self.fft_write_idx + 1) % FFT_SIZE;
    }

    fn snapshot_fft(&self, out: &mut Vec<f32>) {
        out.clear();
        out.reserve(FFT_SIZE);
        let tail = &self.fft_ring[self.fft_write_idx..];
        let head = &self.fft_ring[..self.fft_write_idx];
        out.extend_from_slice(tail);
        out.extend_from_slice(head);
    }

    fn fill_output(&mut self, output: &mut [f32], out_channels: usize) {
        if out_channels == 0 {
            return;
        }
        let frames = output.len() / out_channels;
        if self.paused {
            output.fill(0.0);
            for _ in 0..frames.min(64) {
                self.push_fft_mono(0.0);
            }
            return;
        }

        let speed = self.speed;
        let skip_silence = self.skip_silence;
        let out_rate = self.out_rate;
        let vol = self.volume;
        let loudness_norm = self.loudness_norm;

        for f in 0..frames {
            let (mut l, mut r) = if self.crossfade.active {
                let t = (self.crossfade.elapsed_frames as f32
                    / self.crossfade.total_frames.max(1) as f32)
                    .clamp(0.0, 1.0);
                // Equal-power fade curve: cos(pi/2 * t) & sin(pi/2 * t)
                let gain_from = (t * std::f32::consts::FRAC_PI_2).cos();
                let gain_to = (t * std::f32::consts::FRAC_PI_2).sin();
                let from_idx = self.crossfade.from_deck;
                let to_idx = self.crossfade.to_deck;

                let norm_from = if loudness_norm {
                    let db = (-self.decks[from_idx].loudness_db).clamp(-12.0, 6.0) as f32;
                    10.0f32.powf(db / 20.0)
                } else {
                    1.0
                };
                let norm_to = if loudness_norm {
                    let db = (-self.decks[to_idx].loudness_db).clamp(-12.0, 6.0) as f32;
                    10.0f32.powf(db / 20.0)
                } else {
                    1.0
                };

                let s_from = self.decks[from_idx].next_stereo_frame(out_rate, speed, false);
                let s_to = self.decks[to_idx].next_stereo_frame(out_rate, speed, false);

                // Only advance crossfade once the incoming deck has started producing audio
                // (or after a short grace period so crossfade never stalls forever if to_deck failed).
                if s_to.is_some() || self.decks[to_idx].eof_reached || self.crossfade.elapsed_frames > 0 {
                    self.crossfade.elapsed_frames += 1;
                }
                if self.crossfade.elapsed_frames >= self.crossfade.total_frames {
                    self.crossfade.active = false;
                    self.decks[from_idx].clear_stop(self.decks[from_idx].generation + 1);
                    self.active_deck = to_idx;
                }

                let (fl, fr) = s_from.unwrap_or((0.0, 0.0));
                let (tl, tr) = s_to.unwrap_or((0.0, 0.0));
                (
                    fl * norm_from * gain_from + tl * norm_to * gain_to,
                    fr * norm_from * gain_from + tr * norm_to * gain_to,
                )
            } else {
                let d_idx = self.active_deck;
                let d = &mut self.decks[d_idx];
                let gain_norm = if loudness_norm {
                    let db = (-d.loudness_db).clamp(-12.0, 6.0) as f32;
                    10.0f32.powf(db / 20.0)
                } else {
                    1.0
                };
                match d.next_stereo_frame(out_rate, speed, skip_silence) {
                    Some((sl, sr)) => {
                        d.buffering = false;
                        (sl * gain_norm, sr * gain_norm)
                    }
                    None => {
                        if d.active && !d.eof_reached {
                            d.buffering = true;
                        } else if d.eof_reached && d.available_frames() < 2 {
                            d.eof_emitted = true;
                            d.buffering = false;
                        }
                        (0.0, 0.0)
                    }
                }
            };

            (l, r) = self.eq.process_stereo(l, r);
            // Master volume -> soft limiter (BEFORE hard clamp so peaks > 1.0 are softly saturated!)
            l *= vol;
            r *= vol;
            if l.abs() > 0.90 {
                l = l.signum() * (0.90 + ((l.abs() - 0.90) / 0.10).tanh() * 0.095);
            }
            if r.abs() > 0.90 {
                r = r.signum() * (0.90 + ((r.abs() - 0.90) / 0.10).tanh() * 0.095);
            }
            l = l.clamp(-1.0, 1.0);
            r = r.clamp(-1.0, 1.0);

            self.push_fft_mono((l + r) * 0.5);
            self.sq_sum_l += (l as f64) * (l as f64);
            self.sq_sum_r += (r as f64) * (r as f64);
            self.meter_samples += 1;

            let base = f * out_channels;
            if out_channels == 1 {
                output[base] = (l + r) * 0.5;
            } else {
                output[base] = l;
                output[base + 1] = r;
                for ch in 2..out_channels {
                    output[base + ch] = 0.0;
                }
            }
        }
    }
}

struct DeckHandle {
    generation: u64,
    cancel: Arc<AtomicBool>,
    seek_req: Arc<Mutex<Option<f64>>>,
}

impl Default for DeckHandle {
    fn default() -> Self {
        Self {
            generation: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            seek_req: Arc::new(Mutex::new(None)),
        }
    }
}

// ── Public AudioEngine ──────────────────────────────────────────────────────

pub struct AudioEngine {
    mixer: Arc<Mutex<SharedMixer>>,
    handles: Mutex<[DeckHandle; 2]>,
    ev_tx: UnboundedSender<AudioEvent>,
    http: reqwest::Client,
    rt_handle: tokio::runtime::Handle,
    shutdown: Arc<AtomicBool>,
    _stream: Option<cpal::Stream>,
}

// Keep `cpal::Stream` safe inside AudioEngine (never moved across threads after construction; dropped on shutdown)
unsafe impl Send for AudioEngine {}
unsafe impl Sync for AudioEngine {}

impl AudioEngine {
    pub fn new(
        ev_tx: UnboundedSender<AudioEvent>,
        http: reqwest::Client,
        rt_handle: tokio::runtime::Handle,
    ) -> Self {
        let (out_rate, stream_opt) = Self::init_cpal_placeholder();
        let mixer = Arc::new(Mutex::new(SharedMixer::new(out_rate)));
        let shutdown = Arc::new(AtomicBool::new(false));

        let stream = Self::start_cpal_stream(&mixer, &ev_tx, stream_opt);
        Self::spawn_monitor_thread(mixer.clone(), ev_tx.clone(), shutdown.clone(), out_rate);

        Self {
            mixer,
            handles: Mutex::new([DeckHandle::default(), DeckHandle::default()]),
            ev_tx,
            http,
            rt_handle,
            shutdown,
            _stream: stream,
        }
    }

    fn init_cpal_placeholder() -> (u32, Option<(cpal::Device, cpal::SupportedStreamConfig)>) {
        let host = cpal::default_host();
        if let Some(device) = host.default_output_device() {
            if let Ok(cfg) = device.default_output_config() {
                let rate = cfg.sample_rate();
                return (rate, Some((device, cfg)));
            }
        }
        (48_000, None)
    }

    fn start_cpal_stream(
        mixer: &Arc<Mutex<SharedMixer>>,
        ev_tx: &UnboundedSender<AudioEvent>,
        dev_cfg: Option<(cpal::Device, cpal::SupportedStreamConfig)>,
    ) -> Option<cpal::Stream> {
        let Some((device, supported)) = dev_cfg else {
            let _ = ev_tx.send(AudioEvent::Error {
                deck_id: 0,
                message: "No audio output device found".to_string(),
            });
            return None;
        };

        let out_channels = supported.channels() as usize;
        let cfg: cpal::StreamConfig = supported.into();
        let mixer_cb = mixer.clone();
        let err_tx = ev_tx.clone();

        let stream_res = device.build_output_stream(
            cfg,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                if let Ok(mut mx) = mixer_cb.try_lock() {
                    mx.fill_output(data, out_channels);
                } else {
                    data.fill(0.0);
                }
            },
            move |err| {
                let _ = err_tx.send(AudioEvent::Error {
                    deck_id: 0,
                    message: format!("Audio stream error: {err}"),
                });
            },
            Some(Duration::from_secs(2)),
        );

        match stream_res {
            Ok(stream) => {
                if let Err(e) = stream.play() {
                    let _ = ev_tx.send(AudioEvent::Error {
                        deck_id: 0,
                        message: format!("Audio stream play failed: {e}"),
                    });
                    return None;
                }
                Some(stream)
            }
            Err(e) => {
                let _ = ev_tx.send(AudioEvent::Error {
                    deck_id: 0,
                    message: format!("Failed opening audio stream: {e}"),
                });
                None
            }
        }
    }

    fn spawn_monitor_thread(
        mixer: Arc<Mutex<SharedMixer>>,
        ev_tx: UnboundedSender<AudioEvent>,
        shutdown: Arc<AtomicBool>,
        out_rate: u32,
    ) {
        std::thread::Builder::new()
            .name("ame-audio-monitor".to_string())
            .spawn(move || {
                let mut analyzer = SpectrumAnalyzer::new(out_rate);
                let mut fft_scratch = vec![0.0f32; FFT_SIZE];
                let mut last_pos_emit = Instant::now();
                let mut prev_buffering = [false, false];
                let mut prev_eof_gen: [Option<u64>; 2] = [None, None];
                let mut idle_settled = true;

                while !shutdown.load(Ordering::Relaxed) {
                    let sleep_ms = if idle_settled { 120 } else { 33 };
                    std::thread::sleep(Duration::from_millis(sleep_ms));
                    let (report_deck, report_gen, is_running, buf_states, pos, dur, ended, (l_db, r_db)) = {
                        let mut mx = mixer.lock().unwrap();
                        let d = if mx.crossfade.active {
                            mx.crossfade.to_deck
                        } else {
                            mx.active_deck
                        };
                        let gen_id = mx.decks[d].generation;
                        let running = (mx.decks[d].active || mx.crossfade.active) && !mx.paused;
                        if running {
                            mx.snapshot_fft(&mut fft_scratch);
                        }
                        let deck_pos = mx.decks[d].pos_secs();
                        let deck_dur = mx.decks[d].duration_secs;
                        let buf = [mx.decks[0].buffering, mx.decks[1].buffering];
                        let eof = !mx.crossfade.active
                            && mx.decks[d].active
                            && mx.decks[d].eof_reached
                            && mx.decks[d].available_frames() < 2
                            && (mx.decks[d].eof_emitted || mx.decks[d].played_frames > 0 || !mx.paused);
                        // Ensure `eof_emitted` is set even if cpal callback missed a final silent tick
                        if eof && !mx.decks[d].eof_emitted {
                            mx.decks[d].eof_emitted = true;
                            mx.decks[d].buffering = false;
                        }
                        let levels = mx.take_stereo_db();
                        (d, gen_id, running, buf, deck_pos, deck_dur, eof, levels)
                    };

                    for i in 0..2 {
                        if buf_states[i] != prev_buffering[i] {
                            prev_buffering[i] = buf_states[i];
                            let _ = ev_tx.send(AudioEvent::Buffering {
                                deck_id: i,
                                active: buf_states[i],
                            });
                        }
                    }

                    if ended && prev_eof_gen[report_deck] != Some(report_gen) {
                        prev_eof_gen[report_deck] = Some(report_gen);
                        let _ = ev_tx.send(AudioEvent::Ended {
                            deck_id: report_deck,
                            generation: report_gen,
                        });
                    } else if !ended && prev_eof_gen[report_deck] == Some(report_gen) {
                        prev_eof_gen[report_deck] = None;
                    }

                    if is_running {
                        idle_settled = false;
                        let bands = analyzer.compute_bands(&fft_scratch);
                        let _ = ev_tx.send(AudioEvent::Meter {
                            bands,
                            left_db: l_db,
                            right_db: r_db,
                        });
                        if last_pos_emit.elapsed() >= Duration::from_millis(120) {
                            last_pos_emit = Instant::now();
                            let _ = ev_tx.send(AudioEvent::Position {
                                deck_id: report_deck,
                                pos,
                                duration: dur,
                            });
                        }
                    } else if !idle_settled {
                        let bars = analyzer.compute_bands(&[0.0; FFT_SIZE]);
                        let max_b = bars.iter().copied().fold(0.0f32, f32::max);
                        if max_b < 0.01 {
                            idle_settled = true;
                        }
                        let _ = ev_tx.send(AudioEvent::Meter {
                            bands: bars,
                            left_db: -60.0,
                            right_db: -60.0,
                        });
                    }
                }
            })
            .ok();
    }

    pub fn load_and_play(&self, deck_id: usize, spec: AudioSourceSpec, start_pos: f64) {
        let deck_id = deck_id.min(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let seek_req = Arc::new(Mutex::new(if start_pos > 0.25 {
            Some(start_pos)
        } else {
            None
        }));

        let gen_id = {
            let mut handles = self.handles.lock().unwrap();
            handles[deck_id].cancel.store(true, Ordering::Relaxed);
            handles[deck_id].generation += 1;
            handles[deck_id].cancel = cancel.clone();
            handles[deck_id].seek_req = seek_req.clone();
            handles[deck_id].generation
        };

        {
            let mut mx = self.mixer.lock().unwrap();
            mx.decks[deck_id].reset_for_track(gen_id, spec.duration_hint, spec.loudness_db);
        }

        let mixer = self.mixer.clone();
        let ev_tx = self.ev_tx.clone();
        let global_shutdown = self.shutdown.clone();
        let http = self.http.clone();
        let rt_handle = self.rt_handle.clone();

        std::thread::Builder::new()
            .name(format!("ame-decoder-{deck_id}"))
            .spawn(move || {
                Self::decoder_worker(
                    deck_id,
                    gen_id,
                    spec,
                    cancel,
                    global_shutdown,
                    seek_req,
                    mixer,
                    ev_tx,
                    http,
                    rt_handle,
                );
            })
            .ok();
    }

    #[allow(clippy::too_many_arguments)]
    fn decoder_worker(
        deck_id: usize,
        gen_id: u64,
        spec: AudioSourceSpec,
        cancel: Arc<AtomicBool>,
        global_shutdown: Arc<AtomicBool>,
        seek_req: Arc<Mutex<Option<f64>>>,
        mixer: Arc<Mutex<SharedMixer>>,
        ev_tx: UnboundedSender<AudioEvent>,
        http: reqwest::Client,
        rt_handle: tokio::runtime::Handle,
    ) {
        let is_canceled = || {
            cancel.load(Ordering::Relaxed) || global_shutdown.load(Ordering::Relaxed)
        };

        // 1. Open MediaSource (cached file -> direct File; else progressive HTTP source)
        let mut hint = Hint::new();
        let mime_lc = spec.mime_type.to_lowercase();
        let target_path = spec
            .cached_path
            .as_deref()
            .filter(|p| std::path::Path::new(p).exists())
            .or_else(|| {
                if !spec.url.starts_with("http://") && !spec.url.starts_with("https://") {
                    Some(spec.url.as_str())
                } else {
                    None
                }
            });

        if let Some(path) = target_path {
            if let Some(ext) = std::path::Path::new(path).extension().and_then(|e| e.to_str()) {
                hint.with_extension(ext);
            }
        } else if mime_lc.contains("webm") {
            hint.with_extension("webm");
        } else if mime_lc.contains("mp4") || mime_lc.contains("aac") {
            hint.with_extension("m4a");
        } else if mime_lc.contains("ogg") {
            hint.with_extension("ogg");
        } else if mime_lc.contains("mpeg") || mime_lc.contains("mp3") {
            hint.with_extension("mp3");
        }

        let source: Box<dyn MediaSource> = if let Some(path) = target_path {
            match File::open(path) {
                Ok(f) => Box::new(f),
                Err(e) => {
                    let _ = ev_tx.send(AudioEvent::Error {
                        deck_id,
                        message: format!("Open cached audio failed: {e}"),
                    });
                    return;
                }
            }
        } else {
            match ProgressiveHttpSource::spawn(
                spec.url.clone(),
                spec.headers.clone(),
                cancel.clone(),
                http,
                &rt_handle,
            ) {
                Ok(s) => Box::new(s),
                Err(e) => {
                    if !is_canceled() {
                        let _ = ev_tx.send(AudioEvent::Error {
                            deck_id,
                            message: format!("Stream open failed: {e}"),
                        });
                    }
                    return;
                }
            }
        };

        if is_canceled() {
            return;
        }

        let mss = MediaSourceStream::new(source, Default::default());
        let mut probed = match symphonia::default::get_probe().format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        ) {
            Ok(p) => p,
            Err(e) => {
                if !is_canceled() {
                    let _ = ev_tx.send(AudioEvent::Error {
                        deck_id,
                        message: format!("Container probe failed: {e}"),
                    });
                }
                return;
            }
        };

        let Some(track) = probed
            .format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .cloned()
        else {
            let _ = ev_tx.send(AudioEvent::Error {
                deck_id,
                message: "No audio track found in stream".to_string(),
            });
            return;
        };

        let track_id = track.id;
        let is_opus = track.codec_params.codec == CODEC_TYPE_OPUS;
        let time_base = track.codec_params.time_base;
        let detected_dur = match (track.codec_params.n_frames, time_base) {
            (Some(frames), Some(tb)) if frames > 0 => {
                let t = tb.calc_time(frames);
                t.seconds as f64 + t.frac
            }
            _ => spec.duration_hint,
        };
        let duration_secs = if detected_dur > 0.5 {
            detected_dur
        } else {
            spec.duration_hint
        };

        let src_rate = if is_opus {
            48_000
        } else {
            track.codec_params.sample_rate.unwrap_or(48_000)
        };
        let opus_channels = track
            .codec_params
            .channels
            .map(|c| c.count())
            .unwrap_or(2)
            .clamp(1, 2);

        let mut opus_dec = if is_opus {
            match OpusSafeDecoder::new(48_000, opus_channels) {
                Ok(d) => Some(d),
                Err(e) => {
                    let _ = ev_tx.send(AudioEvent::Error {
                        deck_id,
                        message: e,
                    });
                    return;
                }
            }
        } else {
            None
        };

        let mut sym_dec = if !is_opus {
            match symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()) {
                Ok(d) => Some(d),
                Err(e) => {
                    let _ = ev_tx.send(AudioEvent::Error {
                        deck_id,
                        message: format!("Codec init failed: {e}"),
                    });
                    return;
                }
            }
        } else {
            None
        };

        {
            let mut mx = mixer.lock().unwrap();
            let d = &mut mx.decks[deck_id];
            if d.generation == gen_id {
                d.src_rate = src_rate;
                if duration_secs > 0.5 {
                    d.duration_secs = duration_secs;
                }
                d.buffering = false;
            }
        }
        if duration_secs > 0.5 {
            let _ = ev_tx.send(AudioEvent::Duration {
                deck_id,
                duration: duration_secs,
            });
        }

        let mut opus_pcm = Vec::<f32>::new();
        let mut sample_buf: Option<SampleBuffer<f32>> = None;

        while !is_canceled() {
            // Check pending seek
            let pending_seek = seek_req.lock().unwrap().take();
            if let Some(target_sec) = pending_seek {
                let target_clamped = target_sec.clamp(0.0, duration_secs.max(target_sec));
                let secs = target_clamped.trunc() as u64;
                let frac = target_clamped.fract();
                if let Ok(seeked) = probed.format.seek(
                    SeekMode::Coarse,
                    SeekTo::Time {
                        time: Time::new(secs, frac),
                        track_id: Some(track_id),
                    },
                ) {
                    if let Some(ref mut d) = opus_dec {
                        d.reset_state(48_000);
                    }
                    if let Some(ref mut d) = sym_dec {
                        d.reset();
                    }
                    let actual_frames = if let Some(tb) = time_base {
                        let t = tb.calc_time(seeked.actual_ts);
                        ((t.seconds as f64 + t.frac) * src_rate as f64) as u64
                    } else {
                        (target_clamped * src_rate as f64) as u64
                    };
                    let mut mx = mixer.lock().unwrap();
                    let d = &mut mx.decks[deck_id];
                    if d.generation == gen_id {
                        d.samples.clear();
                        d.frac_pos = 0.0;
                        d.played_frames = actual_frames;
                        d.eof_reached = false;
                        d.eof_emitted = false;
                        d.buffering = false;
                    }
                }
            }

            // Backpressure: wait if ring buffer already holds > 2.5s of audio
            loop {
                if is_canceled() || seek_req.lock().unwrap().is_some() {
                    break;
                }
                let avail = {
                    let mx = mixer.lock().unwrap();
                    if mx.decks[deck_id].generation != gen_id {
                        return;
                    }
                    mx.decks[deck_id].available_frames()
                };
                if avail < RING_CAPACITY_FRAMES - 12_000 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            if is_canceled() {
                break;
            }

            let packet = match probed.format.next_packet() {
                Ok(p) => p,
                Err(SymphoniaError::IoError(ref e))
                    if e.kind() == io::ErrorKind::UnexpectedEof
                        || e.to_string().to_ascii_lowercase().contains("end of stream")
                        || e.to_string().to_ascii_lowercase().contains("unexpected eof") =>
                {
                    {
                        let mut mx = mixer.lock().unwrap();
                        if mx.decks[deck_id].generation == gen_id {
                            mx.decks[deck_id].eof_reached = true;
                            mx.decks[deck_id].buffering = false;
                        }
                    } // MUST drop `mx` before polling/sleeping below to avoid self-deadlock!
                    // Stay alive briefly in case user seeks back before EOF finishes playing
                    while !is_canceled() {
                        if seek_req.lock().unwrap().is_some() {
                            break;
                        }
                        let still_playing = {
                            let mx = mixer.lock().unwrap();
                            mx.decks[deck_id].generation == gen_id
                                && !mx.decks[deck_id].eof_emitted
                        };
                        if !still_playing {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    continue;
                }
                Err(SymphoniaError::IoError(e)) => {
                    if !is_canceled() {
                        let (pos, dur, played_any) = {
                            let mx = mixer.lock().unwrap();
                            let d = &mx.decks[deck_id];
                            (d.pos_secs(), d.duration_secs, d.played_frames > 0)
                        };
                        let near_end = dur > 5.0 && pos + 6.0 >= dur;
                        if near_end || e.to_string().to_ascii_lowercase().contains("eof") {
                            let mut mx = mixer.lock().unwrap();
                            if mx.decks[deck_id].generation == gen_id {
                                mx.decks[deck_id].eof_reached = true;
                                mx.decks[deck_id].buffering = false;
                            }
                            return;
                        }
                        let mut mx = mixer.lock().unwrap();
                        if mx.decks[deck_id].generation == gen_id {
                            mx.decks[deck_id].buffering = false;
                        }
                        drop(mx);
                        let _ = ev_tx.send(AudioEvent::Error {
                            deck_id,
                            message: if played_any {
                                format!("Stream interrupted: {e}")
                            } else {
                                format!("Stream read failed: {e}")
                            },
                        });
                    }
                    return;
                }
                Err(SymphoniaError::ResetRequired) => {
                    if let Some(ref mut d) = opus_dec {
                        d.reset_state(48_000);
                    }
                    if let Some(ref mut d) = sym_dec {
                        d.reset();
                    }
                    continue;
                }
                Err(e) => {
                    let mut mx = mixer.lock().unwrap();
                    if mx.decks[deck_id].generation == gen_id {
                        let dur = mx.decks[deck_id].duration_secs;
                        let pos = mx.decks[deck_id].pos_secs();
                        let near_end = dur > 5.0 && pos + 8.0 >= dur;
                        if !near_end && !is_canceled() {
                            mx.decks[deck_id].buffering = false;
                            drop(mx);
                            let _ = ev_tx.send(AudioEvent::Error {
                                deck_id,
                                message: format!("Decode stream error: {e}"),
                            });
                            return;
                        }
                        mx.decks[deck_id].eof_reached = true;
                        mx.decks[deck_id].buffering = false;
                    }
                    return;
                }
            };

            if packet.track_id() != track_id {
                continue;
            }

            if let Some(ref mut odec) = opus_dec {
                if odec.decode_packet(&packet.data, &mut opus_pcm).is_ok() && !opus_pcm.is_empty() {
                    let mut mx = mixer.lock().unwrap();
                    let d = &mut mx.decks[deck_id];
                    if d.generation == gen_id {
                        d.samples.extend(opus_pcm.iter().copied());
                        d.buffering = false;
                    }
                }
            } else if let Some(ref mut sdec) = sym_dec {
                match sdec.decode(&packet) {
                    Ok(decoded) => {
                        let spec = *decoded.spec();
                        let ch_count = spec.channels.count();
                        let frames = decoded.frames();
                        if frames == 0 || ch_count == 0 {
                            continue;
                        }
                        let need_new = sample_buf
                            .as_ref()
                            .map(|b| b.capacity() < frames * ch_count)
                            .unwrap_or(true);
                        if need_new {
                            sample_buf = Some(SampleBuffer::<f32>::new(frames as u64, spec));
                        }
                        if let Some(ref mut sbuf) = sample_buf {
                            sbuf.copy_interleaved_ref(decoded);
                            let raw = sbuf.samples();
                            let mut mx = mixer.lock().unwrap();
                            let d = &mut mx.decks[deck_id];
                            if d.generation == gen_id {
                                if spec.rate != d.src_rate && spec.rate > 0 {
                                    d.src_rate = spec.rate;
                                }
                                if ch_count == 1 {
                                    for &s in raw {
                                        d.samples.push_back(s);
                                        d.samples.push_back(s);
                                    }
                                } else if ch_count == 2 {
                                    d.samples.extend(raw.iter().copied());
                                } else {
                                    for frame in raw.chunks_exact(ch_count) {
                                        d.samples.push_back(frame[0]);
                                        d.samples.push_back(frame[1]);
                                    }
                                }
                                d.buffering = false;
                            }
                        }
                    }
                    Err(SymphoniaError::DecodeError(_)) => continue,
                    Err(_) => {
                        let mut mx = mixer.lock().unwrap();
                        if mx.decks[deck_id].generation == gen_id {
                            mx.decks[deck_id].eof_reached = true;
                            mx.decks[deck_id].buffering = false;
                        }
                        return;
                    }
                }
            }
        }
    }

    pub fn activate_deck(&self, deck_id: usize) {
        let mut mx = self.mixer.lock().unwrap();
        mx.active_deck = deck_id.min(1);
        mx.crossfade.active = false;
        mx.paused = false;
    }

    pub fn start_crossfade(&self, to_deck: usize, duration_secs: f64) {
        let to_deck = to_deck.min(1);
        let from_deck = 1 - to_deck;
        let mut mx = self.mixer.lock().unwrap();
        let total = (duration_secs.max(0.2) * mx.out_rate as f64) as u64;
        mx.crossfade = CrossfadeState {
            active: true,
            from_deck,
            to_deck,
            elapsed_frames: 0,
            total_frames: total,
        };
        mx.paused = false;
    }

    pub fn stop_deck(&self, deck_id: usize) {
        let deck_id = deck_id.min(1);
        let gen_id = {
            let mut handles = self.handles.lock().unwrap();
            handles[deck_id].cancel.store(true, Ordering::Relaxed);
            handles[deck_id].generation += 1;
            handles[deck_id].generation
        };
        let mut mx = self.mixer.lock().unwrap();
        mx.decks[deck_id].clear_stop(gen_id);
        if mx.crossfade.active
            && (mx.crossfade.from_deck == deck_id || mx.crossfade.to_deck == deck_id)
        {
            mx.crossfade.active = false;
        }
    }

    pub fn stop_all(&self) {
        self.stop_deck(0);
        self.stop_deck(1);
        let mut mx = self.mixer.lock().unwrap();
        mx.paused = false;
        mx.crossfade.active = false;
    }

    pub fn set_paused(&self, paused: bool) {
        let mut mx = self.mixer.lock().unwrap();
        mx.paused = paused;
    }

    pub fn seek_to(&self, seconds: f64) {
        let active_deck = {
            let mx = self.mixer.lock().unwrap();
            if mx.crossfade.active {
                mx.crossfade.to_deck
            } else {
                mx.active_deck
            }
        };
        let seek_arc = {
            let handles = self.handles.lock().unwrap();
            handles[active_deck].seek_req.clone()
        };
        *seek_arc.lock().unwrap() = Some(seconds.max(0.0));
    }

    pub fn seek_rel(&self, delta: f64) {
        let (active_deck, cur, dur) = {
            let mx = self.mixer.lock().unwrap();
            let idx = if mx.crossfade.active {
                mx.crossfade.to_deck
            } else {
                mx.active_deck
            };
            let d = &mx.decks[idx];
            (idx, d.pos_secs(), d.duration_secs)
        };
        let target = if dur > 0.5 {
            (cur + delta).clamp(0.0, (dur - 0.5).max(0.0))
        } else {
            (cur + delta).max(0.0)
        };
        let seek_arc = {
            let handles = self.handles.lock().unwrap();
            handles[active_deck].seek_req.clone()
        };
        *seek_arc.lock().unwrap() = Some(target);
    }

    pub fn set_eq_gains(&self, gains_db: &[f64; 7]) {
        let mut mx = self.mixer.lock().unwrap();
        let rate = mx.out_rate as f32;
        mx.eq.update_gains(rate, gains_db);
    }

    pub fn cancel_deck_if_gen(&self, deck_id: usize, gen_id: u64) {
        let deck_id = deck_id.min(1);
        let handles = self.handles.lock().unwrap();
        if handles[deck_id].generation == gen_id {
            handles[deck_id].cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn set_volume(&self, volume: u8) {
        let v = (volume.min(100) as f32) / 100.0;
        let mut mx = self.mixer.lock().unwrap();
        // Perceptually smooth quadratic/cubic blend for comfortable volume curve
        mx.volume = v * v * (0.4 + 0.6 * v);
    }

    pub fn set_speed(&self, speed: f64) {
        let mut mx = self.mixer.lock().unwrap();
        mx.speed = speed.clamp(0.5, 2.5);
    }

    pub fn set_eq(&self, preset_id: &str) {
        let mut mx = self.mixer.lock().unwrap();
        let rate = mx.out_rate as f32;
        mx.eq.update_preset(rate, preset_id);
    }

    pub fn set_loudness(&self, enabled: bool) {
        let mut mx = self.mixer.lock().unwrap();
        mx.loudness_norm = enabled;
    }

    pub fn set_skip_silence(&self, enabled: bool) {
        let mut mx = self.mixer.lock().unwrap();
        mx.skip_silence = enabled;
    }

    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::Relaxed);
        self.stop_all();
    }

    #[cfg(test)]
    pub fn drain_deck_for_test(&self, frames: usize) {
        let mut buf = vec![0.0f32; frames * 2];
        let mut mx = self.mixer.lock().unwrap();
        mx.fill_output(&mut buf, 2);
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}
