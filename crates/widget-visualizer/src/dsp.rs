//! Zero-allocation real-time audio DSP (adaptive radix-2 Cooley-Tukey FFT up to 2048 points,
//! Parseval-normalized logarithmic band spectrum, rate-normalized zero-crossing oscilloscope, and
//! stereo VU metering) across native PipeWire/PulseAudio/ALSA sample rates (`8 kHz..=384 kHz`).

use std::f32::consts::TAU;
use std::fmt;
use std::sync::OnceLock;
use std::time::Instant;

use waywi::prelude::AudioCaptureFrame;

/// Maximum FFT window size in samples (power of 2; ~42.7 ms @ 48 kHz / ~10.7 ms @ 192 kHz).
pub const FFT_SIZE: usize = 2048;
/// Capture window size in frames for header-only `StereoVu` mode (`include_pcm = false`).
pub const VU_FRAME_SIZE: usize = 1024;
/// Minimum power-of-2 FFT window supported when shorter PCM frames arrive.
const MIN_FFT_SIZE: usize = 64;
/// Target oscilloscope time window in milliseconds across all native sample rates.
const SCOPE_WINDOW_MS: u64 = 11;
/// Number of logarithmically spaced frequency bands rendered by bar/wave modes.
pub const VIZ_BANDS: usize = 16;
/// Number of waveform vertices plotted by the oscilloscope mode.
pub const SCOPE_POINTS: usize = 64;

/// Visual presentation styles for the right-bar audio visualizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VisualizerMode {
    #[default]
    Bars,
    Mirror,
    Oscilloscope,
    StereoVu,
    Wave,
    LedLadder,
    MinimalDots,
}

impl VisualizerMode {
    pub const ALL: [Self; 7] = [
        Self::Bars,
        Self::Mirror,
        Self::Oscilloscope,
        Self::StereoVu,
        Self::Wave,
        Self::LedLadder,
        Self::MinimalDots,
    ];

    #[must_use]
    pub const fn id_u8(self) -> u8 {
        match self {
            Self::Bars => 0,
            Self::Mirror => 1,
            Self::Oscilloscope => 2,
            Self::StereoVu => 3,
            Self::Wave => 4,
            Self::LedLadder => 5,
            Self::MinimalDots => 6,
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        self.id_u8() as usize
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Mirror,
            2 => Self::Oscilloscope,
            3 => Self::StereoVu,
            4 => Self::Wave,
            5 => Self::LedLadder,
            6 => Self::MinimalDots,
            _ => Self::Bars,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bars => "bars",
            Self::Mirror => "mirror",
            Self::Oscilloscope => "oscilloscope",
            Self::StereoVu => "vu",
            Self::Wave => "wave",
            Self::LedLadder => "led",
            Self::MinimalDots => "dots",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "bars" | "spectrum" | "fft" => Some(Self::Bars),
            "mirror" | "symmetric" | "cava" => Some(Self::Mirror),
            "oscilloscope" | "osc" | "scope" => Some(Self::Oscilloscope),
            "vu" | "stereo" | "stereo_vu" | "meter" => Some(Self::StereoVu),
            "wave" | "area" | "curve" => Some(Self::Wave),
            "led" | "led_ladder" | "ladder" | "blocks" => Some(Self::LedLadder),
            "dots" | "minimal_dots" | "peaks" | "minimal" => Some(Self::MinimalDots),
            _ => None,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Bars => "Spectrum Bars",
            Self::Mirror => "Mirror Bars",
            Self::Oscilloscope => "Oscilloscope",
            Self::StereoVu => "Stereo VU",
            Self::Wave => "Wave Spectrum",
            Self::LedLadder => "LED Ladder",
            Self::MinimalDots => "Minimal Peaks",
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Bars => Self::Mirror,
            Self::Mirror => Self::Oscilloscope,
            Self::Oscilloscope => Self::StereoVu,
            Self::StereoVu => Self::Wave,
            Self::Wave => Self::LedLadder,
            Self::LedLadder => Self::MinimalDots,
            Self::MinimalDots => Self::Bars,
        }
    }

    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Bars => Self::MinimalDots,
            Self::Mirror => Self::Bars,
            Self::Oscilloscope => Self::Mirror,
            Self::StereoVu => Self::Oscilloscope,
            Self::Wave => Self::StereoVu,
            Self::LedLadder => Self::Wave,
            Self::MinimalDots => Self::LedLadder,
        }
    }

    /// Whether this mode requires raw interleaved PCM samples (VU mode runs on header-only levels).
    #[must_use]
    pub const fn needs_pcm(self) -> bool {
        !matches!(self, Self::StereoVu)
    }
}

/// Theme-adaptive color palettes for the bar audio visualizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VisualizerPalette {
    #[default]
    ThemeGradient,
    AccentMono,
    Monotone,
    Spectrum,
}

impl VisualizerPalette {
    pub const ALL: [Self; 4] = [
        Self::ThemeGradient,
        Self::AccentMono,
        Self::Monotone,
        Self::Spectrum,
    ];

    #[must_use]
    pub const fn id_u8(self) -> u8 {
        match self {
            Self::ThemeGradient => 0,
            Self::AccentMono => 1,
            Self::Monotone => 2,
            Self::Spectrum => 3,
        }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        self.id_u8() as usize
    }

    #[must_use]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::AccentMono,
            2 => Self::Monotone,
            3 => Self::Spectrum,
            _ => Self::ThemeGradient,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ThemeGradient => "theme_gradient",
            Self::AccentMono => "accent_mono",
            Self::Monotone => "monotone",
            Self::Spectrum => "spectrum",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ThemeGradient => "Theme Gradient",
            Self::AccentMono => "Accent Mono",
            Self::Monotone => "Monotone",
            Self::Spectrum => "Spectrum",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "theme_gradient" | "theme-gradient" | "mocha" | "gradient" | "mocha_gradient" => {
                Some(Self::ThemeGradient)
            }
            "accent_mono" | "accent-mono" | "mauve" | "mono" | "mauve_mono" => {
                Some(Self::AccentMono)
            }
            "monotone" | "neutral" | "minimal" | "minimal_neutral" => Some(Self::Monotone),
            "spectrum" | "energy" | "classic" => Some(Self::Spectrum),
            _ => None,
        }
    }
}

/// Precomputed Hann window and radix-2 bit-reversal table (initialized once, read-only).
struct FftTables {
    hann: [f32; FFT_SIZE],
    bit_rev: [u16; FFT_SIZE],
    cos_twiddle: [f32; FFT_SIZE / 2],
    sin_twiddle: [f32; FFT_SIZE / 2],
}

fn fft_tables() -> &'static FftTables {
    static TABLES: OnceLock<FftTables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut hann = [0.0_f32; FFT_SIZE];
        let denom = (FFT_SIZE - 1) as f32;
        for (i, slot) in hann.iter_mut().enumerate() {
            *slot = 0.5 * (1.0 - (TAU * i as f32 / denom).cos());
        }

        let bits = FFT_SIZE.trailing_zeros();
        let mut bit_rev = [0_u16; FFT_SIZE];
        for (i, slot) in bit_rev.iter_mut().enumerate() {
            *slot = (i.reverse_bits() >> (usize::BITS - bits)) as u16;
        }

        let mut cos_twiddle = [0.0_f32; FFT_SIZE / 2];
        let mut sin_twiddle = [0.0_f32; FFT_SIZE / 2];
        for k in 0..(FFT_SIZE / 2) {
            let angle = -TAU * (k as f32) / (FFT_SIZE as f32);
            cos_twiddle[k] = angle.cos();
            sin_twiddle[k] = angle.sin();
        }

        FftTables {
            hann,
            bit_rev,
            cos_twiddle,
            sin_twiddle,
        }
    })
}

/// In-place power-of-2 radix-2 Cooley-Tukey FFT (`2..=FFT_SIZE`, zero heap allocations).
pub fn fft_radix2(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert_eq!(n, im.len());
    debug_assert!((2..=FFT_SIZE).contains(&n) && n.is_power_of_two());

    let tables = fft_tables();
    if n == FFT_SIZE {
        for (i, &rev) in tables.bit_rev.iter().enumerate() {
            let j = usize::from(rev);
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
    } else {
        let shift = usize::BITS - n.trailing_zeros();
        for i in 0..n {
            let j = i.reverse_bits() >> shift;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
    }

    let mut len = 2;
    while len <= n {
        let half = len / 2;
        let step = FFT_SIZE / len;
        let mut base = 0;
        while base < n {
            for k in 0..half {
                let tw = k * step;
                let wr = tables.cos_twiddle[tw];
                let wi = tables.sin_twiddle[tw];
                let i0 = base + k;
                let i1 = i0 + half;
                let tr = wr * re[i1] - wi * im[i1];
                let ti = wr * im[i1] + wi * re[i1];
                re[i1] = re[i0] - tr;
                im[i1] = im[i0] - ti;
                re[i0] += tr;
                im[i0] += ti;
            }
            base += len;
        }
        len <<= 1;
    }
}

/// Real-time smoothed spectrum, waveform, and stereo VU meter state.
pub struct VisualizerState {
    pub mode: VisualizerMode,
    pub palette: VisualizerPalette,
    /// Use multi-stop gradients across bars/waveforms (`false` renders uniform solid color).
    pub gradient: bool,
    /// Input gain percentage (`70..=150`, default `100`).
    pub gain_pct: u16,
    /// Smoothed normalized magnitude per logarithmic frequency band (`0.0..=1.0`).
    pub bands: [f32; VIZ_BANDS],
    /// Falling peak-hold caps per band (`0.0..=1.0`).
    pub band_peaks: [f32; VIZ_BANDS],
    /// Zero-crossing-stabilized mono waveform samples (`-1.0..=1.0`).
    pub scope: [f32; SCOPE_POINTS],
    /// Smoothed stereo RMS and peak-hold levels (`0.0..=1.0`).
    pub vu_left: f32,
    pub vu_right: f32,
    pub vu_peak_left: f32,
    pub vu_peak_right: f32,
    /// True while recent non-silent audio is present.
    pub signal_active: bool,
    /// Smooth visual opacity/presence envelope (`0.0` = completely hidden, `1.0` = visible).
    pub presence: f32,
    /// Monotonic counter incremented on every visual change to drive `Canvas::cache_key`.
    pub frame_seq: u64,
    last_decay_tick: Option<Instant>,
    // Reusable scratch buffers for zero-allocation FFT.
    fft_re: [f32; FFT_SIZE],
    fft_im: [f32; FFT_SIZE],
    mono_buf: [f32; FFT_SIZE],
}

impl fmt::Debug for VisualizerState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VisualizerState")
            .field("mode", &self.mode)
            .field("palette", &self.palette)
            .field("gradient", &self.gradient)
            .field("gain_pct", &self.gain_pct)
            .field("vu_left", &self.vu_left)
            .field("vu_right", &self.vu_right)
            .field("signal_active", &self.signal_active)
            .field("presence", &self.presence)
            .field("frame_seq", &self.frame_seq)
            .finish_non_exhaustive()
    }
}

impl Default for VisualizerState {
    fn default() -> Self {
        Self {
            mode: VisualizerMode::Bars,
            palette: VisualizerPalette::ThemeGradient,
            gradient: true,
            gain_pct: 100,
            bands: [0.0; VIZ_BANDS],
            band_peaks: [0.0; VIZ_BANDS],
            scope: [0.0; SCOPE_POINTS],
            vu_left: 0.0,
            vu_right: 0.0,
            vu_peak_left: 0.0,
            vu_peak_right: 0.0,
            signal_active: false,
            presence: 0.0,
            frame_seq: 0,
            last_decay_tick: None,
            fft_re: [0.0; FFT_SIZE],
            fft_im: [0.0; FFT_SIZE],
            mono_buf: [0.0; FFT_SIZE],
        }
    }
}

impl VisualizerState {
    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.presence > 0.01
    }

    /// True only while fading out to zero after silence/stop (zero VSync wakeups once settled!).
    #[must_use]
    pub fn is_decaying(&self) -> bool {
        !self.signal_active && self.presence > 0.01
    }

    /// Immediately resets all visual state (used when user disables the visualizer).
    pub fn reset_immediate(&mut self) {
        self.bands = [0.0; VIZ_BANDS];
        self.band_peaks = [0.0; VIZ_BANDS];
        self.scope = [0.0; SCOPE_POINTS];
        self.vu_left = 0.0;
        self.vu_right = 0.0;
        self.vu_peak_left = 0.0;
        self.vu_peak_right = 0.0;
        self.signal_active = false;
        self.presence = 0.0;
        self.last_decay_tick = None;
        self.frame_seq = self.frame_seq.wrapping_add(1);
    }

    /// Marks audio as stopped/silent so bars decay smoothly to zero and unmount.
    pub fn mark_silent(&mut self) {
        if self.signal_active {
            self.signal_active = false;
            self.last_decay_tick = None;
        }
    }

    /// Ingests an [`AudioCaptureFrame`] from WayWi's `Audio::capture` subscription.
    pub fn ingest_frame(&mut self, frame: &AudioCaptureFrame) {
        if frame.silent {
            self.mark_silent();
            return;
        }

        self.signal_active = true;
        self.presence = (self.presence + 0.35).min(1.0);
        self.last_decay_tick = None;

        let gain = (f32::from(self.gain_pct.clamp(70, 150)) / 100.0).clamp(0.7, 1.5);
        // Smooth stereo VU meter (logarithmic perceptual curve from -54 dBFS..0 dBFS).
        let target_l =
            (amplitude_to_meter(frame.rms_left.max(frame.peak_left * 0.55)) * gain).min(1.0);
        let target_r =
            (amplitude_to_meter(frame.rms_right.max(frame.peak_right * 0.55)) * gain).min(1.0);
        let peak_l = (amplitude_to_meter(frame.peak_left) * gain).min(1.0);
        let peak_r = (amplitude_to_meter(frame.peak_right) * gain).min(1.0);

        self.vu_left = smooth_level(self.vu_left, target_l, 0.65, 0.22);
        self.vu_right = smooth_level(self.vu_right, target_r, 0.65, 0.22);
        self.vu_peak_left = if peak_l >= self.vu_peak_left {
            peak_l
        } else {
            (self.vu_peak_left - 0.025).max(self.vu_left)
        };
        self.vu_peak_right = if peak_r >= self.vu_peak_right {
            peak_r
        } else {
            (self.vu_peak_right - 0.025).max(self.vu_right)
        };

        if !frame.pcm.is_empty() && self.mode.needs_pcm() {
            let channels = usize::from(frame.channels.max(1));
            let total_frames = frame.pcm.len() / channels;
            if total_frames >= 32 {
                let sample_rate = effective_sample_rate(frame.sample_rate);
                let valid_frames = self.extract_mono_window(&frame.pcm, channels, total_frames);
                match self.mode {
                    VisualizerMode::Oscilloscope => {
                        self.update_oscilloscope(valid_frames, sample_rate);
                    }
                    VisualizerMode::Bars
                    | VisualizerMode::Mirror
                    | VisualizerMode::Wave
                    | VisualizerMode::LedLadder
                    | VisualizerMode::MinimalDots => {
                        self.update_fft_bands(valid_frames, sample_rate);
                        if (gain - 1.0).abs() > 0.01 {
                            for i in 0..VIZ_BANDS {
                                self.bands[i] = (self.bands[i] * gain).min(1.0);
                                self.band_peaks[i] = self.band_peaks[i].max(self.bands[i]).min(1.0);
                            }
                        }
                    }
                    VisualizerMode::StereoVu => {}
                }
            }
        }

        self.frame_seq = self.frame_seq.wrapping_add(1);
    }

    /// Advances smooth fade-out decay when audio becomes silent; settles to exact 0.0.
    pub fn advance_decay(&mut self, now: Instant) {
        if !self.is_decaying() {
            self.last_decay_tick = None;
            return;
        }
        let dt = self.last_decay_tick.map_or(1.0 / 60.0, |prev| {
            now.saturating_duration_since(prev)
                .as_secs_f32()
                .clamp(1.0 / 240.0, 0.05)
        });
        self.last_decay_tick = Some(now);

        let factor = (-dt * 12.0).exp();
        for i in 0..VIZ_BANDS {
            self.bands[i] *= factor;
            self.band_peaks[i] = (self.band_peaks[i] - dt * 2.2).max(self.bands[i]);
        }
        for s in &mut self.scope {
            *s *= factor;
        }
        self.vu_left *= factor;
        self.vu_right *= factor;
        self.vu_peak_left = (self.vu_peak_left - dt * 2.4).max(self.vu_left);
        self.vu_peak_right = (self.vu_peak_right - dt * 2.4).max(self.vu_right);
        self.presence = (self.presence - dt * 3.8).max(0.0);

        if self.presence <= 0.01 {
            self.reset_immediate();
        } else {
            self.frame_seq = self.frame_seq.wrapping_add(1);
        }
    }

    fn extract_mono_window(&mut self, pcm: &[f32], channels: usize, total_frames: usize) -> usize {
        let take = total_frames.min(FFT_SIZE);
        let start_frame = total_frames - take;
        if channels == 1 {
            for (i, slot) in self.mono_buf.iter_mut().enumerate().take(take) {
                let s = pcm[start_frame + i];
                *slot = if s.is_finite() { s } else { 0.0 };
            }
        } else {
            for (i, slot) in self.mono_buf.iter_mut().enumerate().take(take) {
                let base = (start_frame + i) * channels;
                let l = pcm[base];
                let r = pcm[base + 1];
                let m = 0.5 * (l + r);
                *slot = if m.is_finite() { m } else { 0.0 };
            }
        }
        take
    }

    fn update_oscilloscope(&mut self, valid_frames: usize, sample_rate: u32) {
        let window = &self.mono_buf[..valid_frames];
        // Normalize visible waveform span to ~11 ms across 44.1..384 kHz so rate switches never
        // alias or jump the trace zoom level.
        let target_span = (((u64::from(sample_rate) * SCOPE_WINDOW_MS) / 1_000) as usize)
            .clamp(SCOPE_POINTS.min(valid_frames), valid_frames);
        let slice_len = (target_span + target_span / 2).min(valid_frames);
        let tail = &window[valid_frames - slice_len..];

        // Rising zero-crossing trigger for a rock-steady waveform trace.
        let (trigger, plot_len) = if tail.len() > target_span {
            let max_trigger = tail.len() - target_span;
            let mut trig = 0usize;
            for i in 1..=max_trigger {
                if tail[i - 1] <= 0.0 && tail[i] > 0.0 {
                    trig = i;
                    break;
                }
            }
            (trig, target_span)
        } else {
            let search_end = tail
                .len()
                .saturating_sub(SCOPE_POINTS * 2)
                .min(tail.len() / 3)
                .max(1);
            let mut trig = 0usize;
            for i in 1..search_end {
                if tail[i - 1] <= 0.0 && tail[i] > 0.0 {
                    trig = i;
                    break;
                }
            }
            (trig, (tail.len() - trig).max(1))
        };
        let segment = &tail[trigger..trigger + plot_len];
        let step = (segment.len() as f32 / SCOPE_POINTS as f32).max(1.0);

        // Gentle auto-gain so quiet music remains legible while loud peaks stay bounded.
        let mut peak = 0.15_f32;
        for &s in segment {
            peak = peak.max(s.abs());
        }
        let gain = (0.92 / peak).min(3.5);

        for (i, slot) in self.scope.iter_mut().enumerate() {
            let idx = ((i as f32 * step) as usize).min(segment.len() - 1);
            let target = (segment[idx] * gain).clamp(-1.0, 1.0);
            *slot = *slot * 0.25 + target * 0.75;
        }
    }

    fn update_fft_bands(&mut self, valid_frames: usize, sample_rate: u32) {
        let clamped = valid_frames.min(FFT_SIZE);
        if clamped < MIN_FFT_SIZE {
            return;
        }
        let fft_len = 1usize << clamped.ilog2();
        let src = &self.mono_buf[valid_frames - fft_len..valid_frames];
        let tables = fft_tables();

        if fft_len == FFT_SIZE {
            for i in 0..FFT_SIZE {
                self.fft_re[i] = src[i] * tables.hann[i];
                self.fft_im[i] = 0.0;
            }
        } else {
            let denom = (fft_len - 1) as f32;
            for i in 0..fft_len {
                let hann = 0.5 * (1.0 - (TAU * i as f32 / denom).cos());
                self.fft_re[i] = src[i] * hann;
                self.fft_im[i] = 0.0;
            }
        }
        fft_radix2(&mut self.fft_re[..fft_len], &mut self.fft_im[..fft_len]);

        let half_n = fft_len / 2;
        let nyquist = (sample_rate as f32) * 0.5;
        let hz_per_bin = (sample_rate as f32) / (fft_len as f32);
        let min_hz = 55.0_f32.min(nyquist * 0.1);
        let max_hz = 14_500.0_f32.min(nyquist * 0.92).max(min_hz * 2.0);
        let log_ratio = (max_hz / min_hz).ln();
        let inv_scale = 2.0 / (fft_len as f32);

        for band in 0..VIZ_BANDS {
            let t0 = band as f32 / VIZ_BANDS as f32;
            let t1 = (band + 1) as f32 / VIZ_BANDS as f32;
            let f0 = min_hz * (t0 * log_ratio).exp();
            let f1 = min_hz * (t1 * log_ratio).exp();

            let bin0 = ((f0 / hz_per_bin).round() as usize).clamp(1, half_n - 1);
            let bin1 = ((f1 / hz_per_bin).round() as usize).clamp(bin0 + 1, half_n);

            // Parseval-normalized band RMS stays consistent across FFT sizes and native rates.
            let mut sum_sq = 0.0_f32;
            for k in bin0..bin1 {
                let re = self.fft_re[k] * inv_scale;
                let im = self.fft_im[k] * inv_scale;
                sum_sq += re * re + im * im;
            }
            let band_mag = sum_sq.sqrt();

            // Mild high-frequency tilt compensation so vocals/cymbals balance bass visually.
            let tilt = 1.0 + 0.35 * t0;
            let level = amplitude_to_meter(band_mag * tilt * 2.0);

            self.bands[band] = smooth_level(self.bands[band], level, 0.68, 0.24);
            if self.bands[band] >= self.band_peaks[band] {
                self.band_peaks[band] = self.bands[band];
            } else {
                self.band_peaks[band] = (self.band_peaks[band] - 0.022).max(self.bands[band]);
            }
        }
    }
}

/// Normalizes a capture frame sample rate to WayWi's valid `8_000..=384_000` Hz range.
#[inline]
const fn effective_sample_rate(rate: u32) -> u32 {
    if rate == 0 {
        48_000
    } else if rate < 8_000 {
        8_000
    } else if rate > 384_000 {
        384_000
    } else {
        rate
    }
}

/// Maps linear amplitude (`0.0..=1.0+`) onto a perceptual logarithmic meter scale (`0.0..=1.0`).
#[inline]
fn amplitude_to_meter(amp: f32) -> f32 {
    if !amp.is_finite() || amp <= 1e-5 {
        return 0.0;
    }
    let db = 20.0 * amp.log10();
    // Map -56 dBFS..0 dBFS -> 0.0..1.0 with slight gentle curve.
    let norm = ((db + 56.0) / 56.0).clamp(0.0, 1.0);
    norm * norm.sqrt()
}

#[inline]
fn smooth_level(current: f32, target: f32, attack: f32, decay: f32) -> f32 {
    let alpha = if target >= current { attack } else { decay };
    (current + (target - current) * alpha).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn fft_detects_1khz_sine_consistently_across_native_sample_rates() {
        for &(sr, frame_count) in &[
            (44_100_u32, FFT_SIZE),
            (48_000, FFT_SIZE),
            (88_200, FFT_SIZE),
            (96_000, FFT_SIZE),
            (192_000, FFT_SIZE),
            (384_000, FFT_SIZE),
            (48_000, 512),
        ] {
            let mut viz = VisualizerState::default();
            let freq = 1_000.0_f32;
            let mut pcm = Vec::with_capacity(frame_count * 2);
            for i in 0..frame_count {
                let s = (TAU * freq * (i as f32) / (sr as f32)).sin() * 0.8;
                pcm.push(s);
                pcm.push(s);
            }
            let frame = AudioCaptureFrame {
                peak_left: 0.8,
                peak_right: 0.8,
                rms_left: 0.56,
                rms_right: 0.56,
                peak_db: -1.9,
                silent: false,
                sample_rate: sr,
                channels: 2,
                pcm: Arc::from(pcm),
            };
            for _ in 0..4 {
                viz.ingest_frame(&frame);
            }

            let peak_band = viz
                .bands
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(i, _)| i)
                .expect("VIZ_BANDS is non-empty");
            assert!(
                (7..=9).contains(&peak_band),
                "sr={sr} n={frame_count}: expected 1kHz peak in bands 7..=9, got band {peak_band} ({:?})",
                viz.bands
            );
            assert!(
                viz.bands[peak_band] > 0.5,
                "sr={sr} n={frame_count}: peak band too weak: {}",
                viz.bands[peak_band]
            );
            assert!(
                viz.bands[0] < viz.bands[peak_band] * 0.35,
                "sr={sr} n={frame_count}: unexpected bass bleed: {:?}",
                viz.bands
            );
            assert!(
                viz.bands[VIZ_BANDS - 1] < viz.bands[peak_band] * 0.35,
                "sr={sr} n={frame_count}: unexpected treble bleed: {:?}",
                viz.bands
            );
        }
    }

    #[test]
    fn fft_preserves_bass_resolution_at_hires_192khz() {
        let mut viz = VisualizerState::default();
        let sr = 192_000_u32;
        let freq = 100.0_f32;
        let mut pcm = Vec::with_capacity(FFT_SIZE * 2);
        for i in 0..FFT_SIZE {
            let s = (TAU * freq * (i as f32) / (sr as f32)).sin() * 0.8;
            pcm.push(s);
            pcm.push(s);
        }
        let frame = AudioCaptureFrame {
            peak_left: 0.8,
            peak_right: 0.8,
            rms_left: 0.56,
            rms_right: 0.56,
            peak_db: -1.9,
            silent: false,
            sample_rate: sr,
            channels: 2,
            pcm: Arc::from(pcm),
        };
        for _ in 0..4 {
            viz.ingest_frame(&frame);
        }

        let peak_band = viz
            .bands
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i)
            .expect("VIZ_BANDS is non-empty");
        assert!(
            peak_band <= 2,
            "expected 100 Hz bass peak in bands 0..=2 at 192 kHz, got band {peak_band} ({:?})",
            viz.bands
        );
        assert!(viz.bands[peak_band] > 0.5);
        assert!(
            viz.bands[8] < 0.15,
            "mid band should stay quiet: {:?}",
            viz.bands
        );
    }

    #[test]
    fn oscilloscope_normalizes_window_across_native_sample_rates() {
        for sr in [44_100_u32, 48_000, 96_000, 192_000] {
            let mut viz = VisualizerState {
                mode: VisualizerMode::Oscilloscope,
                ..VisualizerState::default()
            };
            let mut pcm = Vec::with_capacity(FFT_SIZE * 2);
            for i in 0..FFT_SIZE {
                let s = (TAU * 200.0 * (i as f32) / (sr as f32)).sin() * 0.7;
                pcm.push(s);
                pcm.push(s);
            }
            let frame = AudioCaptureFrame {
                peak_left: 0.7,
                peak_right: 0.7,
                rms_left: 0.5,
                rms_right: 0.5,
                peak_db: -3.1,
                silent: false,
                sample_rate: sr,
                channels: 2,
                pcm: Arc::from(pcm),
            };
            for _ in 0..3 {
                viz.ingest_frame(&frame);
            }
            let max_abs = viz.scope.iter().fold(0.0_f32, |acc, &v| acc.max(v.abs()));
            assert!(
                max_abs > 0.5 && max_abs <= 1.0,
                "sr={sr}: expected bounded active waveform, max_abs={max_abs}"
            );
            assert!(
                viz.scope[0] >= -0.2,
                "sr={sr}: rising zero-crossing trigger should start near/above 0, got {}",
                viz.scope[0]
            );
        }
    }

    #[test]
    fn silence_decays_visualizer_cleanly_to_zero_and_unmounts() {
        let mut viz = VisualizerState::default();
        let active = AudioCaptureFrame {
            peak_left: 0.7,
            peak_right: 0.5,
            rms_left: 0.4,
            rms_right: 0.3,
            peak_db: -3.1,
            silent: false,
            sample_rate: 48_000,
            channels: 2,
            pcm: Arc::from(vec![0.0_f32; 0]),
        };
        viz.mode = VisualizerMode::StereoVu;
        viz.ingest_frame(&active);
        assert!(viz.is_visible());
        assert!(!viz.is_decaying());

        let silent = AudioCaptureFrame {
            silent: true,
            peak_left: 0.0,
            peak_right: 0.0,
            rms_left: 0.0,
            rms_right: 0.0,
            peak_db: -96.0,
            ..active
        };
        viz.ingest_frame(&silent);
        assert!(viz.is_decaying());

        let mut t = Instant::now();
        for _ in 0..40 {
            t += Duration::from_millis(20);
            viz.advance_decay(t);
        }
        assert!(!viz.is_visible());
        assert!(!viz.is_decaying());
        assert!(viz.vu_left.abs() <= f32::EPSILON);
        assert!(viz.vu_right.abs() <= f32::EPSILON);
    }

    #[test]
    fn mode_and_palette_round_trip_and_legacy_aliases() {
        let mut m = VisualizerMode::Bars;
        for _ in 0..VisualizerMode::ALL.len() {
            m = m.next();
        }
        assert_eq!(m, VisualizerMode::Bars);
        assert_eq!(m.prev(), VisualizerMode::MinimalDots);
        assert!(!VisualizerMode::StereoVu.needs_pcm());
        assert!(VisualizerMode::Oscilloscope.needs_pcm());
        assert!(VisualizerMode::LedLadder.needs_pcm());
        assert!(VisualizerMode::MinimalDots.needs_pcm());

        for pal in VisualizerPalette::ALL {
            assert_eq!(VisualizerPalette::from_index(pal.index()), pal);
            assert_eq!(VisualizerPalette::parse(pal.as_str()), Some(pal));
        }
        assert_eq!(
            VisualizerPalette::parse("mocha"),
            Some(VisualizerPalette::ThemeGradient)
        );
        assert_eq!(
            VisualizerPalette::parse("mocha_gradient"),
            Some(VisualizerPalette::ThemeGradient)
        );
        assert_eq!(
            VisualizerPalette::parse("mauve_mono"),
            Some(VisualizerPalette::AccentMono)
        );
        assert_eq!(
            VisualizerPalette::parse("minimal_neutral"),
            Some(VisualizerPalette::Monotone)
        );
        assert_eq!(
            VisualizerPalette::parse("energy"),
            Some(VisualizerPalette::Spectrum)
        );
    }
}
