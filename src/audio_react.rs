use std::f32::consts::TAU;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    WAVEFORMATEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};

pub const AUDIO_BANDS: usize = 16;
const FFT_N: usize = 1024;
const HIST_LEN: usize = 64;

#[derive(Debug, Clone, Copy)]
pub struct AudioLevels {
    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
    pub level: f32,
    pub peak_level: f32,
    pub pulse: f32,
    pub beat_seq: u32,
    pub beat_strength: f32,
    /// 0 = none, 1 = bass kick, 2 = mid snare/clap transient
    pub beat_kind: u8,
    pub drop_seq: u32,
    pub drop_energy: f32,
    pub pan: f32, // -1.0 = left, 0.0 = center, +1.0 = right
    pub bands: [f32; AUDIO_BANDS],
    pub bands_l: [f32; AUDIO_BANDS],
    pub bands_r: [f32; AUDIO_BANDS],
    pub peak_bands: [f32; AUDIO_BANDS],
    pub active: bool,
}

impl Default for AudioLevels {
    fn default() -> Self {
        Self {
            bass: 0.0,
            mid: 0.0,
            treble: 0.0,
            level: 0.0,
            peak_level: 0.0,
            pulse: 0.0,
            beat_seq: 0,
            beat_strength: 0.0,
            beat_kind: 0,
            drop_seq: 0,
            drop_energy: 0.0,
            pan: 0.0,
            bands: [0.0; AUDIO_BANDS],
            bands_l: [0.0; AUDIO_BANDS],
            bands_r: [0.0; AUDIO_BANDS],
            peak_bands: [0.0; AUDIO_BANDS],
            active: false,
        }
    }
}

struct SharedAudioState {
    enabled: Mutex<bool>,
    wake: Condvar,
    stop: AtomicBool,
    agc_enabled: AtomicBool,
    beat_threshold_x100: AtomicU32,
    levels: Mutex<AudioLevels>,
    status_code: AtomicU32, // 0 = off, 1 = waiting/silent, 2 = active, 3 = device error
}

pub struct AudioReactor {
    shared: Arc<SharedAudioState>,
    worker: Option<thread::JoinHandle<()>>,
}

impl AudioReactor {
    pub fn new(initial_enabled: bool, initial_agc: bool, initial_beat_threshold: f32) -> Self {
        let thr_u = (initial_beat_threshold.clamp(0.15, 0.90) * 100.0).round() as u32;
        let shared = Arc::new(SharedAudioState {
            enabled: Mutex::new(initial_enabled),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
            agc_enabled: AtomicBool::new(initial_agc),
            beat_threshold_x100: AtomicU32::new(thr_u),
            levels: Mutex::new(AudioLevels::default()),
            status_code: AtomicU32::new(if initial_enabled { 1 } else { 0 }),
        });

        let thread_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("wasapi-loopback".to_string())
            .spawn(move || audio_worker_loop(thread_shared))
            .ok();

        Self { shared, worker }
    }

    pub fn set_enabled(&self, enabled: bool) {
        if let Ok(mut guard) = self.shared.enabled.lock() {
            if *guard != enabled {
                *guard = enabled;
                if !enabled {
                    if let Ok(mut lv) = self.shared.levels.lock() {
                        *lv = AudioLevels::default();
                    }
                    self.shared.status_code.store(0, Ordering::Relaxed);
                } else {
                    self.shared.status_code.store(1, Ordering::Relaxed);
                }
                self.shared.wake.notify_all();
            }
        }
    }

    pub fn set_agc(&self, agc: bool) {
        self.shared.agc_enabled.store(agc, Ordering::Relaxed);
    }

    pub fn set_beat_threshold(&self, threshold: f32) {
        let thr_u = (threshold.clamp(0.15, 0.90) * 100.0).round() as u32;
        self.shared.beat_threshold_x100.store(thr_u, Ordering::Relaxed);
    }

    pub fn sample(&self) -> AudioLevels {
        let code = self.shared.status_code.load(Ordering::Relaxed);
        let mut lv = self
            .shared
            .levels
            .lock()
            .map(|g| *g)
            .unwrap_or_default();
        lv.active = code == 2;
        lv
    }

    pub fn status_text(&self) -> &'static str {
        match self.shared.status_code.load(Ordering::Relaxed) {
            0 => "Выключено",
            1 => "Ожидание звука...",
            2 => "Активно (WASAPI · FFT 16 полос)",
            _ => "Аудиоустройство недоступно",
        }
    }
}

impl Drop for AudioReactor {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.shared.enabled.lock() {
            *guard = false;
            self.shared.wake.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

/// Pure-Rust in-place Radix-2 Cooley-Tukey FFT (`re.len() == im.len() == power of two`).
fn fft_in_place(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);

    // Bit-reversal permutation
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let ang = -TAU / (len as f32);
        let (wlen_sin, wlen_cos) = ang.sin_cos();
        let mut i = 0usize;
        while i < n {
            let mut wr = 1.0f32;
            let mut wi = 0.0f32;
            for k in 0..half {
                let u_r = re[i + k];
                let u_i = im[i + k];
                let v_r = re[i + k + half] * wr - im[i + k + half] * wi;
                let v_i = re[i + k + half] * wi + im[i + k + half] * wr;
                re[i + k] = u_r + v_r;
                im[i + k] = u_i + v_i;
                re[i + k + half] = u_r - v_r;
                im[i + k + half] = u_i - v_i;
                let next_wr = wr * wlen_cos - wi * wlen_sin;
                wi = wr * wlen_sin + wi * wlen_cos;
                wr = next_wr;
            }
            i += len;
        }
        len <<= 1;
    }
}

/// Real-time 16-band stereo spectral, Peak-Hold, AGC, adaptive-variance beat & two-stage drop analyzer.
pub(crate) struct AudioAnalyzer {
    sample_rate: f32,
    ring_l: [f32; FFT_N],
    ring_r: [f32; FFT_N],
    ring_pos: usize,
    hann: [f32; FFT_N],
    fft_re: [f32; FFT_N],
    fft_im: [f32; FFT_N],
    band_edges: [(usize, usize); AUDIO_BANDS],
    band_tilt: [f32; AUDIO_BANDS],
    prev_raw_bands: [f32; AUDIO_BANDS],
    env_bands: [f32; AUDIO_BANDS],
    env_bands_l: [f32; AUDIO_BANDS],
    env_bands_r: [f32; AUDIO_BANDS],
    peak_bands: [f32; AUDIO_BANDS],
    peak_hold_timers: [f32; AUDIO_BANDS],
    env_bass: f32,
    env_mid: f32,
    env_treble: f32,
    env_level: f32,
    peak_level: f32,
    peak_level_hold: f32,
    env_pulse: f32,
    env_pan: f32,
    avg_bass: f32,
    avg_mid: f32,
    bass_hist: [f32; HIST_LEN],
    onset_hist: [f32; HIST_LEN],
    mid_flux_hist: [f32; HIST_LEN],
    hist_pos: usize,
    hist_filled: usize,
    short_energy: f32,
    long_energy: f32,
    dip_arm: f32,
    drop_sustain_sec: f32,
    drop_seq: u32,
    drop_cooldown_sec: f32,
    env_drop: f32,
    agc_peak: f32,
    beat_seq: u32,
    beat_strength: f32,
    beat_kind: u8,
    beat_cooldown_sec: f32,
}

impl AudioAnalyzer {
    pub(crate) fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.clamp(8000.0, 192_000.0);
        let mut hann = [0.0f32; FFT_N];
        for (i, w) in hann.iter_mut().enumerate() {
            *w = 0.5 * (1.0 - (TAU * (i as f32) / ((FFT_N - 1) as f32)).cos());
        }
        let mut analyzer = Self {
            sample_rate: sr,
            ring_l: [0.0; FFT_N],
            ring_r: [0.0; FFT_N],
            ring_pos: 0,
            hann,
            fft_re: [0.0; FFT_N],
            fft_im: [0.0; FFT_N],
            band_edges: [(1, 2); AUDIO_BANDS],
            band_tilt: [1.0; AUDIO_BANDS],
            prev_raw_bands: [0.0; AUDIO_BANDS],
            env_bands: [0.0; AUDIO_BANDS],
            env_bands_l: [0.0; AUDIO_BANDS],
            env_bands_r: [0.0; AUDIO_BANDS],
            peak_bands: [0.0; AUDIO_BANDS],
            peak_hold_timers: [0.0; AUDIO_BANDS],
            env_bass: 0.0,
            env_mid: 0.0,
            env_treble: 0.0,
            env_level: 0.0,
            peak_level: 0.0,
            peak_level_hold: 0.0,
            env_pulse: 0.0,
            env_pan: 0.0,
            avg_bass: 0.008,
            avg_mid: 0.008,
            bass_hist: [0.0; HIST_LEN],
            onset_hist: [0.0; HIST_LEN],
            mid_flux_hist: [0.0; HIST_LEN],
            hist_pos: 0,
            hist_filled: 0,
            short_energy: 0.0,
            long_energy: 0.015,
            dip_arm: 0.0,
            drop_sustain_sec: 0.0,
            drop_seq: 0,
            drop_cooldown_sec: 0.0,
            env_drop: 0.0,
            agc_peak: 0.055,
            beat_seq: 0,
            beat_strength: 0.0,
            beat_kind: 0,
            beat_cooldown_sec: 0.0,
        };
        analyzer.recompute_band_edges(sr);
        analyzer
    }

    pub(crate) fn reset(&mut self) {
        self.ring_l = [0.0; FFT_N];
        self.ring_r = [0.0; FFT_N];
        self.ring_pos = 0;
        self.prev_raw_bands = [0.0; AUDIO_BANDS];
        self.env_bands = [0.0; AUDIO_BANDS];
        self.env_bands_l = [0.0; AUDIO_BANDS];
        self.env_bands_r = [0.0; AUDIO_BANDS];
        self.peak_bands = [0.0; AUDIO_BANDS];
        self.peak_hold_timers = [0.0; AUDIO_BANDS];
        self.env_bass = 0.0;
        self.env_mid = 0.0;
        self.env_treble = 0.0;
        self.env_level = 0.0;
        self.peak_level = 0.0;
        self.peak_level_hold = 0.0;
        self.env_pulse = 0.0;
        self.env_pan = 0.0;
        self.avg_bass = 0.008;
        self.avg_mid = 0.008;
        self.bass_hist = [0.0; HIST_LEN];
        self.onset_hist = [0.0; HIST_LEN];
        self.mid_flux_hist = [0.0; HIST_LEN];
        self.hist_pos = 0;
        self.hist_filled = 0;
        self.short_energy = 0.0;
        self.long_energy = 0.015;
        self.dip_arm = 0.0;
        self.drop_sustain_sec = 0.0;
        self.drop_cooldown_sec = 0.0;
        self.env_drop = 0.0;
        self.agc_peak = 0.055;
        self.beat_strength = 0.0;
        self.beat_kind = 0;
        self.beat_cooldown_sec = 0.0;
    }

    pub(crate) fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate.clamp(8000.0, 192_000.0);
        if (sr - self.sample_rate).abs() > 1.0 {
            self.sample_rate = sr;
            self.recompute_band_edges(sr);
        }
    }

    fn recompute_band_edges(&mut self, sr: f32) {
        let bin_hz = sr / (FFT_N as f32);
        let max_bin = FFT_N / 2 - 1;
        let f_min = 36.0f32;
        let f_max = (sr * 0.44).min(14_500.0).max(2_000.0);
        let ratio = f_max / f_min;

        let mut prev_hi = 1usize;
        for b in 0..AUDIO_BANDS {
            let t0 = (b as f32) / (AUDIO_BANDS as f32);
            let t1 = ((b + 1) as f32) / (AUDIO_BANDS as f32);
            let f0 = f_min * ratio.powf(t0);
            let f1 = f_min * ratio.powf(t1);
            let f_mid = (f0 * f1).sqrt();

            let lo = ((f0 / bin_hz).floor() as usize).clamp(1, max_bin);
            let hi = ((f1 / bin_hz).ceil() as usize).clamp(lo + 1, max_bin + 1);
            let lo_adj = lo.min(prev_hi.max(1)).clamp(1, max_bin);
            let hi_adj = hi.max(lo_adj + 1).min(max_bin + 1);
            self.band_edges[b] = (lo_adj, hi_adj);
            prev_hi = hi_adj;

            // Perceptual pink-noise tilt compensation so mids/highs balance naturally against bass
            self.band_tilt[b] = (f_mid / 180.0).powf(0.36).clamp(0.72, 2.85);
        }
    }

    pub(crate) fn push_stereo(&mut self, left: f32, right: f32) {
        self.ring_l[self.ring_pos] = left;
        self.ring_r[self.ring_pos] = right;
        self.ring_pos = (self.ring_pos + 1) & (FFT_N - 1);
    }

    fn history_mean_std(hist: &[f32; HIST_LEN], count: usize) -> (f32, f32) {
        let n = count.clamp(1, HIST_LEN);
        let mut sum = 0.0f32;
        for &v in &hist[..n] {
            sum += v;
        }
        let mean = sum / (n as f32);
        let mut var = 0.0f32;
        for &v in &hist[..n] {
            let d = v - mean;
            var += d * d;
        }
        (mean, (var / (n as f32)).sqrt())
    }

    pub(crate) fn step(
        &mut self,
        rms_left: f32,
        rms_right: f32,
        has_samples: bool,
        dt: f32,
        agc_enabled: bool,
        beat_threshold: f32,
    ) -> AudioLevels {
        let dt_c = dt.clamp(0.002, 0.10);
        self.beat_cooldown_sec = (self.beat_cooldown_sec - dt_c).max(0.0);
        self.drop_cooldown_sec = (self.drop_cooldown_sec - dt_c).max(0.0);

        if !has_samples {
            let dec = (-dt_c * 8.5).exp();
            self.env_level *= dec;
            self.env_bass *= dec;
            self.env_mid *= dec;
            self.env_treble *= dec;
            self.env_pulse *= (-dt_c * 11.0).exp();
            self.env_drop *= (-dt_c * 3.5).exp();
            self.env_pan *= (-dt_c * 5.0).exp();
            self.beat_strength *= (-dt_c * 7.0).exp();
            self.dip_arm *= (-dt_c * 1.5).exp();
            self.drop_sustain_sec = (self.drop_sustain_sec - dt_c * 3.0).max(0.0);
            self.peak_level = (self.peak_level - dt_c * 0.9).max(self.env_level);
            for i in 0..AUDIO_BANDS {
                self.env_bands[i] *= dec;
                self.env_bands_l[i] *= dec;
                self.env_bands_r[i] *= dec;
                self.peak_bands[i] = (self.peak_bands[i] - dt_c * 1.1).max(self.env_bands[i]);
            }
            return self.snapshot(false);
        }

        // Pack both real channels into a single complex FFT: z[n] = L[n] + i*R[n]
        for i in 0..FFT_N {
            let idx = (self.ring_pos + i) & (FFT_N - 1);
            let w = self.hann[i];
            self.fft_re[i] = self.ring_l[idx] * w;
            self.fft_im[i] = self.ring_r[idx] * w;
        }
        fft_in_place(&mut self.fft_re, &mut self.fft_im);

        // Hann window coherent gain is 0.5, so 4.0 / N restores exact single-sided sinusoid amplitude.
        // Conjugate symmetry unpacks exact Left, Right, and Mono spectra from the single FFT.
        let inv_n = 4.0 / (FFT_N as f32);
        let mut raw_bands = [0.0f32; AUDIO_BANDS];
        let mut raw_bands_l = [0.0f32; AUDIO_BANDS];
        let mut raw_bands_r = [0.0f32; AUDIO_BANDS];

        for b in 0..AUDIO_BANDS {
            let (lo, hi) = self.band_edges[b];
            let mut sum_sq_m = 0.0f32;
            let mut peak_m = 0.0f32;
            let mut sum_sq_l = 0.0f32;
            let mut peak_l = 0.0f32;
            let mut sum_sq_r = 0.0f32;
            let mut peak_r = 0.0f32;
            let cnt = (hi - lo).max(1) as f32;
            for k in lo..hi {
                let m = FFT_N - k;
                let zr_k = self.fft_re[k];
                let zi_k = self.fft_im[k];
                let zr_m = self.fft_re[m];
                let zi_m = self.fft_im[m];

                let re_l = 0.5 * (zr_k + zr_m) * inv_n;
                let im_l = 0.5 * (zi_k - zi_m) * inv_n;
                let re_r = 0.5 * (zi_k + zi_m) * inv_n;
                let im_r = -0.5 * (zr_k - zr_m) * inv_n;
                let re_m = 0.5 * (re_l + re_r);
                let im_m = 0.5 * (im_l + im_r);

                let mag_l = (re_l * re_l + im_l * im_l).sqrt();
                let mag_r = (re_r * re_r + im_r * im_r).sqrt();
                let mag_m = (re_m * re_m + im_m * im_m).sqrt();

                sum_sq_l += mag_l * mag_l;
                peak_l = peak_l.max(mag_l);
                sum_sq_r += mag_r * mag_r;
                peak_r = peak_r.max(mag_r);
                sum_sq_m += mag_m * mag_m;
                peak_m = peak_m.max(mag_m);
            }
            let tilt = self.band_tilt[b];
            raw_bands[b] = ((sum_sq_m / cnt).sqrt() * 0.60 + peak_m * 0.40) * tilt;
            raw_bands_l[b] = ((sum_sq_l / cnt).sqrt() * 0.60 + peak_l * 0.40) * tilt;
            raw_bands_r[b] = ((sum_sq_r / cnt).sqrt() * 0.60 + peak_r * 0.40) * tilt;
        }

        let rms_full = (0.5 * (rms_left * rms_left + rms_right * rms_right)).sqrt();
        // Adaptive Auto-Gain Control (AGC): tracks song loudness smoothly (~0.3s up / ~1.2s down)
        // so quiet background music comes alive while crisp 50ms drum transients still punch through.
        if agc_enabled {
            let max_band = raw_bands
                .iter()
                .chain(raw_bands_l.iter())
                .chain(raw_bands_r.iter())
                .copied()
                .fold(0.0f32, f32::max);
            let ref_sig = max_band.max(rms_full * 0.72);
            if ref_sig > self.agc_peak {
                self.agc_peak += (ref_sig - self.agc_peak) * (1.0 - (-dt_c * 3.2).exp());
            } else {
                self.agc_peak +=
                    (ref_sig.max(0.008) - self.agc_peak) * (1.0 - (-dt_c * 0.85).exp());
            }
            self.agc_peak = self.agc_peak.clamp(0.008, 1.8);
        } else {
            self.agc_peak = 0.16;
        }

        let gain = 1.0 / self.agc_peak;
        let atk = 1.0 - (-dt_c * 32.0).exp();
        let rel = 1.0 - (-dt_c * 9.5).exp();

        let mut raw_bass_flux = 0.0f32;
        let mut raw_mid_flux = 0.0f32;
        for b in 0..AUDIO_BANDS {
            let delta = (raw_bands[b] - self.prev_raw_bands[b]).max(0.0);
            if b < 4 {
                raw_bass_flux += delta;
            } else if b < 11 {
                raw_mid_flux += delta;
            }
            self.prev_raw_bands[b] = raw_bands[b];

            let shaped = (raw_bands[b] * gain * 0.88).clamp(0.0, 1.4).powf(0.68).clamp(0.0, 1.0);
            let shaped_l = (raw_bands_l[b] * gain * 0.88).clamp(0.0, 1.4).powf(0.68).clamp(0.0, 1.0);
            let shaped_r = (raw_bands_r[b] * gain * 0.88).clamp(0.0, 1.4).powf(0.68).clamp(0.0, 1.0);

            let km = if shaped > self.env_bands[b] { atk } else { rel };
            self.env_bands[b] += (shaped - self.env_bands[b]) * km;
            let kl = if shaped_l > self.env_bands_l[b] { atk } else { rel };
            self.env_bands_l[b] += (shaped_l - self.env_bands_l[b]) * kl;
            let kr = if shaped_r > self.env_bands_r[b] { atk } else { rel };
            self.env_bands_r[b] += (shaped_r - self.env_bands_r[b]) * kr;

            // Studio-style Peak-Hold cap per band (instant attack, 180ms hold, graceful gravity fall)
            if self.env_bands[b] >= self.peak_bands[b] {
                self.peak_bands[b] = self.env_bands[b];
                self.peak_hold_timers[b] = 0.18;
            } else if self.peak_hold_timers[b] > 0.0 {
                self.peak_hold_timers[b] = (self.peak_hold_timers[b] - dt_c).max(0.0);
            } else {
                self.peak_bands[b] = (self.peak_bands[b] - dt_c * 0.85).max(self.env_bands[b]);
            }
        }
        raw_bass_flux *= 0.25;
        raw_mid_flux /= 7.0;

        // 3 perceptual bands from the 16 log-spaced bins (blend weighted average + band peak so narrow kicks/hi-hats pop)
        let bass_avg = self.env_bands[0] * 0.32
            + self.env_bands[1] * 0.34
            + self.env_bands[2] * 0.22
            + self.env_bands[3] * 0.12;
        let bass_max = self.env_bands[0..4].iter().copied().fold(0.0f32, f32::max);
        let bass_t = (bass_avg * 0.50 + bass_max * 0.50).clamp(0.0, 1.0);

        let mid_avg = self.env_bands[4..11].iter().sum::<f32>() / 7.0;
        let mid_max = self.env_bands[4..11].iter().copied().fold(0.0f32, f32::max);
        let mid_t = (mid_avg * 0.55 + mid_max * 0.45).clamp(0.0, 1.0);

        let treble_avg = self.env_bands[11..16].iter().sum::<f32>() / 5.0;
        let treble_max = self.env_bands[11..16].iter().copied().fold(0.0f32, f32::max);
        let treble_t = (treble_avg * 0.52 + treble_max * 0.48).clamp(0.0, 1.0);
        let level_t = (rms_full * gain * 0.65).clamp(0.0, 1.3).sqrt().clamp(0.0, 1.0);

        let b_k = if bass_t > self.env_bass { atk } else { rel };
        self.env_bass += (bass_t - self.env_bass) * b_k;
        self.env_mid += (mid_t - self.env_mid) * (1.0 - (-dt_c * 16.0).exp());
        self.env_treble += (treble_t - self.env_treble) * (1.0 - (-dt_c * 22.0).exp());
        self.env_level += (level_t - self.env_level) * (1.0 - (-dt_c * 14.0).exp());

        // Overall VU level Peak-Hold
        if self.env_level >= self.peak_level {
            self.peak_level = self.env_level;
            self.peak_level_hold = 0.22;
        } else if self.peak_level_hold > 0.0 {
            self.peak_level_hold = (self.peak_level_hold - dt_c).max(0.0);
        } else {
            self.peak_level = (self.peak_level - dt_c * 0.72).max(self.env_level);
        }

        // Stereo balance [-1..+1]
        let pan_denom = rms_left + rms_right + 0.008;
        let pan_target = ((rms_right - rms_left) / pan_denom).clamp(-1.0, 1.0);
        self.env_pan += (pan_target - self.env_pan) * (1.0 - (-dt_c * 11.0).exp());

        // Pre-AGC adaptive-variance (Z-score) multi-band Kick + Snare detector
        let raw_bass_avg = raw_bands[0] * 0.32
            + raw_bands[1] * 0.34
            + raw_bands[2] * 0.22
            + raw_bands[3] * 0.12;
        let raw_bass_max = raw_bands[0..4].iter().copied().fold(0.0f32, f32::max);
        let raw_bass = raw_bass_avg * 0.50 + raw_bass_max * 0.50;
        let raw_mid = (raw_bands[4..11].iter().sum::<f32>() / 7.0) * 0.55
            + raw_bands[4..11].iter().copied().fold(0.0f32, f32::max) * 0.45;

        let thr_01 = beat_threshold.clamp(0.15, 0.90);
        // z_mult scales smoothly from 0.85 (very sensitive) -> 1.32 (balanced default 0.50) -> 1.95 (heavy kicks only)
        let z_mult = 0.65 + thr_01 * 1.40;
        let ratio_gate = 1.14 + thr_01 * 0.22; // 1.17 .. 1.34
        let onset_gate = 0.18 + thr_01 * 0.18; // 0.21 .. 0.34

        let (hist_bass_mean, hist_bass_std) = if self.hist_filled >= 8 {
            Self::history_mean_std(&self.bass_hist, self.hist_filled)
        } else {
            (self.avg_bass, self.avg_bass * 0.25)
        };
        let (hist_onset_mean, hist_onset_std) = if self.hist_filled >= 8 {
            Self::history_mean_std(&self.onset_hist, self.hist_filled)
        } else {
            (0.0, 0.002)
        };
        let (hist_mid_flux_mean, hist_mid_flux_std) = if self.hist_filled >= 8 {
            Self::history_mean_std(&self.mid_flux_hist, self.hist_filled)
        } else {
            (0.0, 0.002)
        };

        let baseline_bass = self.avg_bass.max(hist_bass_mean).max(0.004);
        let ratio = raw_bass / baseline_bass;
        let norm_flux = raw_bass_flux / baseline_bass;
        let onset = ((ratio - 1.14).max(0.0) * 1.25 + norm_flux * 0.68).clamp(0.0, 1.0);

        let adaptive_bass_floor = hist_bass_mean + hist_bass_std * z_mult;
        let adaptive_flux_floor = hist_onset_mean + hist_onset_std * (z_mult * 0.90);
        let kick_cand = self.beat_cooldown_sec <= 0.0
            && raw_bass > 0.006
            && (raw_bass > raw_mid * 0.22 || raw_bass > 0.04)
            && ratio > ratio_gate
            && onset > onset_gate
            && (raw_bass > adaptive_bass_floor || raw_bass_flux > adaptive_flux_floor.max(0.004));

        // Mid-range snare / clap onset for tracks with subtle sub-bass or sharp snare cracks
        let baseline_mid = self.avg_mid.max(0.004);
        let mid_ratio = raw_mid / baseline_mid;
        let mid_norm_flux = raw_mid_flux / baseline_mid;
        let snare_onset = ((mid_ratio - 1.22).max(0.0) * 0.95 + mid_norm_flux * 0.72).clamp(0.0, 1.0);
        let snare_flux_floor = hist_mid_flux_mean + hist_mid_flux_std * (z_mult * 1.15);
        let snare_cand = self.beat_cooldown_sec <= 0.0
            && raw_mid > 0.008
            && mid_ratio > (ratio_gate + 0.12)
            && snare_onset > (onset_gate + 0.08)
            && raw_mid_flux > snare_flux_floor.max(0.005);

        // When a sharp mid-range snare/clap splatters minor broadband energy into low FFT bins,
        // let snare win classification if mid energy & flux clearly dominate low-end bass.
        let snare_dominates =
            snare_cand && raw_mid > raw_bass * 1.6 && raw_mid_flux > raw_bass_flux * 1.5;
        let kick_hit = kick_cand && !snare_dominates;
        let snare_hit = snare_cand && !kick_hit;

        // Update baselines & rolling history AFTER evaluating current transient (prevents self-masking!)
        self.avg_bass += (raw_bass.max(0.003) - self.avg_bass) * (1.0 - (-dt_c * 2.5).exp());
        self.avg_mid += (raw_mid.max(0.003) - self.avg_mid) * (1.0 - (-dt_c * 2.5).exp());
        self.bass_hist[self.hist_pos] = raw_bass;
        self.onset_hist[self.hist_pos] = raw_bass_flux;
        self.mid_flux_hist[self.hist_pos] = raw_mid_flux;
        self.hist_pos = (self.hist_pos + 1) % HIST_LEN;
        if self.hist_filled < HIST_LEN {
            self.hist_filled += 1;
        }

        if kick_hit {
            self.beat_seq = self.beat_seq.wrapping_add(1);
            self.beat_strength = (0.48 + onset * 0.52).clamp(0.38, 1.0);
            self.beat_kind = 1;
            self.env_pulse = self.env_pulse.max(self.beat_strength);
            self.beat_cooldown_sec = 0.19;
        } else if snare_hit {
            self.beat_seq = self.beat_seq.wrapping_add(1);
            self.beat_strength = (0.36 + snare_onset * 0.44).clamp(0.30, 0.80);
            self.beat_kind = 2;
            self.env_pulse = self.env_pulse.max(self.beat_strength * 0.85);
            self.beat_cooldown_sec = 0.19;
        } else {
            let active_onset = onset.max(snare_onset * 0.72);
            if active_onset > self.env_pulse {
                self.env_pulse += (active_onset - self.env_pulse) * 0.42;
            } else {
                self.env_pulse *= (-dt_c * 8.5).exp();
            }
            self.beat_strength *= (-dt_c * 6.5).exp();
            if self.beat_strength < 0.04 {
                self.beat_kind = 0;
            }
        }

        // Two-stage Chorus / Drop detector:
        // Stage 1: arm `dip_arm` during breakdown dips / quiet build-ups where RMS recedes below long baseline.
        // Stage 2: require sustained elevation (`drop_sustain_sec >= 0.16s`) after warmup so single 80ms kicks
        // or song-start silence-to-sound transitions never falsely trigger a 4s chorus drop.
        if self.hist_filled <= 6 {
            let init_k = 1.0 - (-dt_c * 12.0).exp();
            self.short_energy += (rms_full - self.short_energy) * init_k;
            self.long_energy += (rms_full.max(0.008) - self.long_energy) * init_k;
            self.drop_sustain_sec = 0.0;
        } else {
            self.short_energy += (rms_full - self.short_energy) * (1.0 - (-dt_c * 2.4).exp());
            self.long_energy += (rms_full - self.long_energy) * (1.0 - (-dt_c * 0.22).exp());
        }
        let drop_ratio = self.short_energy / self.long_energy.max(0.005);
        if drop_ratio < 0.82 && self.long_energy > 0.010 {
            self.dip_arm = (self.dip_arm + dt_c * 0.65).clamp(0.0, 1.0);
        } else {
            self.dip_arm = (self.dip_arm - dt_c * 0.22).max(0.0);
        }
        let drop_trigger_ratio = (1.30 + thr_01 * 0.12 - self.dip_arm * 0.16).clamp(1.16, 1.48);
        let sustained_above = self.hist_filled >= 32
            && self.short_energy > 0.014
            && drop_ratio > drop_trigger_ratio
            && rms_full > self.long_energy * 1.15;
        if sustained_above {
            self.drop_sustain_sec = (self.drop_sustain_sec + dt_c).min(1.0);
        } else {
            self.drop_sustain_sec = (self.drop_sustain_sec - dt_c * 2.5).max(0.0);
        }
        let sustain_01 = (self.drop_sustain_sec / 0.16).clamp(0.0, 1.0);
        let drop_raw = if self.short_energy > 0.012 {
            (((drop_ratio - (drop_trigger_ratio - 0.04)) * 1.45
                + self.dip_arm * 0.25 * (drop_ratio > drop_trigger_ratio) as u8 as f32)
                * sustain_01)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        if self.drop_cooldown_sec <= 0.0
            && self.drop_sustain_sec >= 0.16
            && (raw_bass > baseline_bass * 1.08 || drop_ratio > drop_trigger_ratio + 0.14)
        {
            self.drop_seq = self.drop_seq.wrapping_add(1);
            self.drop_cooldown_sec = 4.0;
            self.env_drop = self.env_drop.max((0.68 + drop_raw * 0.32).clamp(0.65, 1.0));
            self.dip_arm = 0.0;
        } else if drop_raw > self.env_drop {
            self.env_drop += (drop_raw - self.env_drop) * (1.0 - (-dt_c * 5.5).exp());
        } else {
            let drop_decay = if rms_full > self.long_energy * 0.85 {
                0.75
            } else {
                2.1
            };
            self.env_drop *= (-dt_c * drop_decay).exp();
        }

        self.snapshot(rms_full > 0.0010)
    }

    fn snapshot(&self, active: bool) -> AudioLevels {
        AudioLevels {
            bass: self.env_bass,
            mid: self.env_mid,
            treble: self.env_treble,
            level: self.env_level,
            peak_level: self.peak_level,
            pulse: self.env_pulse,
            beat_seq: self.beat_seq,
            beat_strength: self.beat_strength,
            beat_kind: self.beat_kind,
            drop_seq: self.drop_seq,
            drop_energy: self.env_drop,
            pan: self.env_pan,
            bands: self.env_bands,
            bands_l: self.env_bands_l,
            bands_r: self.env_bands_r,
            peak_bands: self.peak_bands,
            active,
        }
    }
}

struct LoopbackSession {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    channels: usize,
    bits_per_sample: u16,
    is_float: bool,
    sample_rate: f32,
}

impl LoopbackSession {
    fn open() -> Option<Self> {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).ok()?;
            let fmt_ptr = client.GetMixFormat().ok()?;
            if fmt_ptr.is_null() {
                return None;
            }
            let fmt: WAVEFORMATEX = *fmt_ptr;
            let is_float = detect_float_format(fmt_ptr);

            let init_res = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                1_000_000, // 100ms buffer
                0,
                fmt_ptr,
                None,
            );
            CoTaskMemFree(Some(fmt_ptr as *const c_void));
            init_res.ok()?;

            let capture: IAudioCaptureClient = client.GetService().ok()?;
            client.Start().ok()?;

            let sr = fmt.nSamplesPerSec.max(8000) as f32;
            Some(Self {
                client,
                capture,
                channels: (fmt.nChannels as usize).max(1),
                bits_per_sample: fmt.wBitsPerSample,
                is_float,
                sample_rate: sr,
            })
        }
    }

    fn drain_packets(&self, analyzer: &mut AudioAnalyzer) -> Result<(f32, f32, bool), ()> {
        let mut left_sq_sum = 0.0f32;
        let mut right_sq_sum = 0.0f32;
        let mut total_frames = 0usize;

        loop {
            let pkt_frames = unsafe { self.capture.GetNextPacketSize() }.map_err(|_| ())?;
            if pkt_frames == 0 {
                break;
            }
            let mut data_ptr: *mut u8 = std::ptr::null_mut();
            let mut num_frames = 0u32;
            let mut flags = 0u32;
            unsafe {
                self.capture
                    .GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)
                    .map_err(|_| ())?;
            }

            let silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null();
            if !silent && num_frames > 0 {
                let n = num_frames as usize;
                let ch = self.channels;
                if self.is_float && self.bits_per_sample == 32 {
                    let samples = unsafe {
                        std::slice::from_raw_parts(data_ptr as *const f32, n * ch)
                    };
                    for frame in 0..n {
                        let base = frame * ch;
                        let l = samples[base];
                        let r = if ch >= 2 { samples[base + 1] } else { l };
                        analyzer.push_stereo(l, r);
                        left_sq_sum += l * l;
                        right_sq_sum += r * r;
                    }
                    total_frames += n;
                } else if self.bits_per_sample == 16 {
                    let samples = unsafe {
                        std::slice::from_raw_parts(data_ptr as *const i16, n * ch)
                    };
                    for frame in 0..n {
                        let base = frame * ch;
                        let l = (samples[base] as f32) / 32768.0;
                        let r = if ch >= 2 {
                            (samples[base + 1] as f32) / 32768.0
                        } else {
                            l
                        };
                        analyzer.push_stereo(l, r);
                        left_sq_sum += l * l;
                        right_sq_sum += r * r;
                    }
                    total_frames += n;
                }
            }

            let _ = unsafe { self.capture.ReleaseBuffer(num_frames) };
        }

        if total_frames == 0 {
            return Ok((0.0, 0.0, false));
        }
        let inv = 1.0 / (total_frames as f32);
        let rms_l = (left_sq_sum * inv).sqrt().clamp(0.0, 1.5);
        let rms_r = (right_sq_sum * inv).sqrt().clamp(0.0, 1.5);
        Ok((rms_l, rms_r, true))
    }
}

impl Drop for LoopbackSession {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

unsafe fn detect_float_format(fmt_ptr: *const WAVEFORMATEX) -> bool {
    let fmt = unsafe { &*fmt_ptr };
    const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
    const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
    if fmt.wFormatTag == WAVE_FORMAT_IEEE_FLOAT {
        return true;
    }
    if fmt.wFormatTag == WAVE_FORMAT_EXTENSIBLE && fmt.cbSize >= 22 {
        // WAVEFORMATEXTENSIBLE puts SubFormat GUID (first u32 == 3 for IEEE_FLOAT) at byte offset 24
        let base = fmt_ptr as *const u8;
        let sub_data1_ptr = unsafe { base.add(24) } as *const u32;
        return unsafe { *sub_data1_ptr } == 3;
    }
    fmt.wBitsPerSample == 32
}

fn audio_worker_loop(shared: Arc<SharedAudioState>) {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };

    let mut session: Option<LoopbackSession> = None;
    let mut analyzer = AudioAnalyzer::new(48_000.0);
    let mut last_reopen = Instant::now() - Duration::from_secs(5);
    let mut last_signal = Instant::now() - Duration::from_secs(5);
    let mut last_step = Instant::now();

    while !shared.stop.load(Ordering::Relaxed) {
        let enabled = match shared.enabled.lock() {
            Ok(mut g) => {
                while !*g && !shared.stop.load(Ordering::Relaxed) {
                    session = None;
                    analyzer.reset();
                    g = match shared.wake.wait(g) {
                        Ok(guard) => guard,
                        Err(e) => e.into_inner(),
                    };
                }
                *g
            }
            Err(_) => false,
        };

        if shared.stop.load(Ordering::Relaxed) || !enabled {
            continue;
        }

        if session.is_none() {
            if last_reopen.elapsed() >= Duration::from_millis(900) {
                last_reopen = Instant::now();
                session = LoopbackSession::open();
                if let Some(sess) = session.as_ref() {
                    analyzer.set_sample_rate(sess.sample_rate);
                } else {
                    shared.status_code.store(3, Ordering::Relaxed);
                }
            }
            if session.is_none() {
                thread::sleep(Duration::from_millis(120));
                continue;
            }
        }

        let now = Instant::now();
        let dt = (now - last_step).as_secs_f32().clamp(0.005, 0.08);
        last_step = now;

        let mut had_err = false;
        let mut got_audio = false;
        let agc_on = shared.agc_enabled.load(Ordering::Relaxed);
        let beat_thr = (shared.beat_threshold_x100.load(Ordering::Relaxed) as f32) / 100.0;
        let mut next_levels = AudioLevels::default();

        if let Some(sess) = session.as_ref() {
            match sess.drain_packets(&mut analyzer) {
                Ok((rms_l, rms_r, has_samples)) => {
                    next_levels = analyzer.step(rms_l, rms_r, has_samples, dt, agc_on, beat_thr);
                    if next_levels.active {
                        last_signal = now;
                        got_audio = true;
                    }
                }
                Err(()) => {
                    had_err = true;
                }
            }
        }

        if had_err {
            session = None;
            shared.status_code.store(3, Ordering::Relaxed);
            thread::sleep(Duration::from_millis(150));
            continue;
        }

        let is_active = got_audio || last_signal.elapsed() < Duration::from_millis(650);
        next_levels.active = is_active;
        if let Ok(mut lv) = shared.levels.lock() {
            *lv = next_levels;
        }
        shared
            .status_code
            .store(if is_active { 2 } else { 1 }, Ordering::Relaxed);

        // Switching the default output (headphones plugged in) leaves the old device silent
        // without an error, so after 5 s of silence reopen on whatever is the default now.
        if last_signal.elapsed() >= Duration::from_secs(5)
            && last_reopen.elapsed() >= Duration::from_secs(5)
        {
            session = None;
        }

        thread::sleep(Duration::from_millis(14));
    }

    drop(session);
    if com_ok {
        unsafe { CoUninitialize() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_sine(
        an: &mut AudioAnalyzer,
        freq_hz: f32,
        amp_l: f32,
        amp_r: f32,
        steps: usize,
        agc: bool,
    ) -> AudioLevels {
        feed_dual_sine(an, freq_hz, amp_l, freq_hz, amp_r, steps, agc, 0.50)
    }

    #[allow(clippy::too_many_arguments)]
    fn feed_dual_sine(
        an: &mut AudioAnalyzer,
        freq_l: f32,
        amp_l: f32,
        freq_r: f32,
        amp_r: f32,
        steps: usize,
        agc: bool,
        beat_thr: f32,
    ) -> AudioLevels {
        let sr = 48_000.0f32;
        let mut sample_idx = 0usize;
        let mut out = AudioLevels::default();
        for _ in 0..steps {
            let mut l_sq = 0.0f32;
            let mut r_sq = 0.0f32;
            let chunk = 672usize; // ~14 ms at 48 kHz
            for _ in 0..chunk {
                let t = (sample_idx as f32) / sr;
                let l = (TAU * freq_l * t).sin() * amp_l;
                let r = (TAU * freq_r * t).sin() * amp_r;
                an.push_stereo(l, r);
                l_sq += l * l;
                r_sq += r * r;
                sample_idx += 1;
            }
            let rms_l = (l_sq / chunk as f32).sqrt();
            let rms_r = (r_sq / chunk as f32).sqrt();
            out = an.step(rms_l, rms_r, true, 0.014, agc, beat_thr);
        }
        out
    }

    #[test]
    fn fft_analyzer_separates_bass_mid_treble_and_stereo_pan() {
        let mut an = AudioAnalyzer::new(48_000.0);
        let bass_lv = feed_sine(&mut an, 85.0, 0.40, 0.40, 12, true);
        assert!(bass_lv.bass > bass_lv.mid * 2.0 && bass_lv.bass > bass_lv.treble * 2.0, "bass={bass_lv:?}");

        let mut an_mid = AudioAnalyzer::new(48_000.0);
        let mid_lv = feed_sine(&mut an_mid, 900.0, 0.40, 0.40, 12, true);
        assert!(mid_lv.mid > mid_lv.bass * 1.8 && mid_lv.mid > mid_lv.treble * 1.8, "mid={mid_lv:?}");

        let mut an_hi = AudioAnalyzer::new(48_000.0);
        let hi_lv = feed_sine(&mut an_hi, 6_500.0, 0.15, 0.45, 14, true);
        assert!(hi_lv.treble > hi_lv.bass * 2.0, "hi={hi_lv:?}");
        assert!(hi_lv.pan > 0.30, "right-panned signal must yield positive pan, got {}", hi_lv.pan);

        // Packed complex FFT must genuinely separate distinct Left vs Right channel frequencies
        let mut an_st = AudioAnalyzer::new(48_000.0);
        let st_lv = feed_dual_sine(&mut an_st, 90.0, 0.45, 5_500.0, 0.45, 14, true, 0.50);
        let l_bass: f32 = st_lv.bands_l[0..4].iter().copied().fold(0.0, f32::max);
        let r_bass: f32 = st_lv.bands_r[0..4].iter().copied().fold(0.0, f32::max);
        let l_hi: f32 = st_lv.bands_l[11..16].iter().copied().fold(0.0, f32::max);
        let r_hi: f32 = st_lv.bands_r[11..16].iter().copied().fold(0.0, f32::max);
        assert!(
            l_bass > r_bass * 3.0 && r_hi > l_hi * 3.0,
            "stereo FFT must isolate L bass ({l_bass} vs {r_bass}) and R treble ({r_hi} vs {l_hi})"
        );
    }

    #[test]
    fn agc_boosts_quiet_tracks_and_beat_detector_respects_cooldown() {
        let mut an_quiet_agc = AudioAnalyzer::new(48_000.0);
        let quiet_agc = feed_sine(&mut an_quiet_agc, 100.0, 0.03, 0.03, 72, true);
        let mut an_quiet_fixed = AudioAnalyzer::new(48_000.0);
        let quiet_fixed = feed_sine(&mut an_quiet_fixed, 100.0, 0.03, 0.03, 72, false);
        assert!(
            quiet_agc.bass > 0.45 && quiet_agc.bass > quiet_fixed.bass * 1.8,
            "AGC must lift quiet music cleanly: agc={} vs fixed={}",
            quiet_agc.bass,
            quiet_fixed.bass
        );

        let mut an = AudioAnalyzer::new(48_000.0);
        // Settle quiet background past initial startup cooldown (~0.7s)
        feed_sine(&mut an, 100.0, 0.04, 0.04, 50, true);
        let seq_before = an.beat_seq;
        // Sudden strong bass kick lasting ~85ms (6 frames) -> should trigger exactly 1 beat due to cooldown
        let hit = feed_sine(&mut an, 80.0, 0.65, 0.65, 6, true);
        assert_eq!(hit.beat_seq, seq_before + 1, "beat kick must trigger once with cooldown");
        assert_eq!(hit.beat_kind, 1, "low-frequency impact must classify as kick");
        assert_eq!(hit.drop_seq, 0, "single 85ms kick transient must not falsely fire a chorus drop");
        assert!(hit.pulse > 0.50);

        // Peak-hold must stay above decayed band level right after a brief quiet drop
        let after_quiet = feed_sine(&mut an, 80.0, 0.01, 0.01, 5, true);
        let max_peak = after_quiet.peak_bands[0..4].iter().copied().fold(0.0f32, f32::max);
        let max_env = after_quiet.bands[0..4].iter().copied().fold(0.0f32, f32::max);
        assert!(max_peak > max_env + 0.05, "peak-hold ({max_peak}) must linger above decayed band ({max_env})");

        // Sustained chorus surge after dip must fire drop_seq and raise drop_energy cleanly
        let drop_seq_before = after_quiet.drop_seq;
        let drop_lv = feed_sine(&mut an, 180.0, 0.58, 0.58, 28, true);
        assert!(
            drop_lv.drop_seq > drop_seq_before && drop_lv.drop_energy > 0.55,
            "chorus surge must fire drop_seq ({} -> {}) and drop_energy ({})",
            drop_seq_before,
            drop_lv.drop_seq,
            drop_lv.drop_energy
        );

        // Mid-range snare/clap transient on quiet background must trigger snare beat_kind == 2
        let mut an_snare = AudioAnalyzer::new(48_000.0);
        feed_sine(&mut an_snare, 220.0, 0.03, 0.03, 55, true);
        let s_before = an_snare.beat_seq;
        let snare_lv = feed_dual_sine(&mut an_snare, 1100.0, 0.50, 1400.0, 0.50, 4, true, 0.45);
        assert_eq!(snare_lv.beat_seq, s_before + 1, "mid snare transient must trigger beat");
        assert_eq!(snare_lv.beat_kind, 2, "mid-range transient must classify as snare");
    }
}
