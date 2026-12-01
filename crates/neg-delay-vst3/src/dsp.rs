//! Safe, allocation-free stereo negative-delay DSP core and wire state codec.
//!
//! Conceptually, this module models an ideal stereo delay line of `(MAX_NEG_DELAY_MS - neg_delay_ms)`
//! paired with a constant host PDC report of `MAX_NEG_DELAY_MS`, yielding a net acoustic shift of
//! `-neg_delay_ms` relative to the DAW timeline.

#![forbid(unsafe_code)]

/// Maximum negative delay supported by the plugin in milliseconds, also reported as fixed PDC.
pub const MAX_NEG_DELAY_MS: f64 = 500.0;

/// Default normalized volume (`0.8` = `100%` = `0.0 dB` unity gain, matching FL Studio faders).
pub const DEFAULT_VOLUME_NORM: f64 = 0.8;

/// Magic header `"NDLY"` (`0x4E44_4C59`) identifying serialized [`PluginState`] wire bytes.
const STATE_MAGIC: u32 = 0x4E44_4C59;

/// Wire format version for [`PluginState`].
const STATE_VERSION: u32 = 1;

/// Exact byte length of serialized [`PluginState`].
pub const STATE_WIRE_LEN: usize = 16;

/// Strongly-typed parameter identifier (`0` = Negative Delay, `1` = Volume).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Param {
    /// Negative delay offset (`0.0..=1.0` -> `0.0..=-500.0 ms`).
    NegDelay,
    /// Output volume trim (`0.0..=1.0`, `0.8` = unity gain).
    Volume,
}

impl Param {
    /// Parses a raw VST3 `ParamID` into a typed [`Param`].
    #[inline(always)]
    pub const fn from_raw(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::NegDelay),
            1 => Some(Self::Volume),
            _ => None,
        }
    }

    /// Returns the raw VST3 `ParamID`.
    #[inline(always)]
    pub const fn raw(self) -> u32 {
        match self {
            Self::NegDelay => 0,
            Self::Volume => 1,
        }
    }
}

/// Normalized plugin parameter state shared between component and controller serialization.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PluginState {
    neg_delay_norm: f64,
    volume_norm: f64,
}

impl Default for PluginState {
    #[inline(always)]
    fn default() -> Self {
        Self {
            neg_delay_norm: 0.0,
            volume_norm: DEFAULT_VOLUME_NORM,
        }
    }
}

impl PluginState {
    /// Constructs a clamped [`PluginState`] from normalized `[0.0, 1.0]` values.
    #[inline(always)]
    pub fn new(neg_delay_norm: f64, volume_norm: f64) -> Self {
        Self {
            neg_delay_norm: neg_delay_norm.clamp(0.0, 1.0),
            volume_norm: volume_norm.clamp(0.0, 1.0),
        }
    }

    /// Constructs a [`PluginState`] from milliseconds (`0.0..=500.0`) and normalized volume.
    #[inline(always)]
    pub fn from_ms(neg_delay_ms: f64, volume_norm: f64) -> Self {
        Self::new(neg_delay_ms / MAX_NEG_DELAY_MS, volume_norm)
    }

    /// Returns normalized negative delay in `[0.0, 1.0]`.
    #[inline(always)]
    pub const fn neg_delay_norm(self) -> f64 {
        self.neg_delay_norm
    }

    /// Returns normalized volume in `[0.0, 1.0]`.
    #[inline(always)]
    pub const fn volume_norm(self) -> f64 {
        self.volume_norm
    }

    /// Converts normalized negative delay to positive milliseconds of pull-back (`0.0..=500.0`).
    #[inline(always)]
    pub fn neg_delay_ms(self) -> f64 {
        self.neg_delay_norm * MAX_NEG_DELAY_MS
    }

    /// Converts normalized volume (`0.8` = unity) to linear amplitude gain.
    #[inline(always)]
    pub fn linear_gain(self) -> f32 {
        let scaled = (self.volume_norm / DEFAULT_VOLUME_NORM) as f32;
        scaled * scaled
    }

    /// Encodes the state into a fixed 16-byte little-endian wire payload.
    #[inline(always)]
    pub fn to_wire(self) -> [u8; STATE_WIRE_LEN] {
        let mut out = [0u8; STATE_WIRE_LEN];
        out[0..4].copy_from_slice(&STATE_MAGIC.to_le_bytes());
        out[4..8].copy_from_slice(&STATE_VERSION.to_le_bytes());
        out[8..12].copy_from_slice(&(self.neg_delay_norm as f32).to_le_bytes());
        out[12..16].copy_from_slice(&(self.volume_norm as f32).to_le_bytes());
        out
    }

    /// Decodes a 16-byte wire payload into a validated [`PluginState`].
    #[inline(always)]
    pub fn from_wire(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < STATE_WIRE_LEN {
            return None;
        }
        let magic = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        if magic != STATE_MAGIC || version != STATE_VERSION {
            return None;
        }
        let d = f32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as f64;
        let v = f32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as f64;
        if !d.is_finite() || !v.is_finite() {
            return None;
        }
        Some(Self::new(d, v))
    }
}

/// Computes the fixed PDC latency in samples reported to the host for `sample_rate`.
#[inline(always)]
pub fn latency_samples_for_rate(sample_rate: f64) -> u32 {
    let sr = if sample_rate > 1000.0 { sample_rate } else { 48_000.0 };
    ((sr * MAX_NEG_DELAY_MS) / 1000.0).round() as u32
}

/// Pre-allocated power-of-two stereo ring buffer for real-time audio delay compensation.
///
/// Naive ADT: `VecDeque<(f32, f32)>` of length `delay_frames`.
/// Packed representation: single contiguous `Box<[f32]>` of length `2 * capacity_frames`
/// indexed by `(frame & mask) * 2` for L and `+ 1` for R.
pub struct StereoDelayLine {
    buf: Box<[f32]>,
    mask: usize,
    write_pos: usize,
    ceiling_samples: u32,
    sample_rate: f64,
}

impl StereoDelayLine {
    /// Allocates a stereo delay line sized for `sample_rate` up to [`MAX_NEG_DELAY_MS`].
    pub fn new(sample_rate: f64) -> Self {
        let ceiling = latency_samples_for_rate(sample_rate);
        let min_frames = (ceiling as usize).saturating_add(4).max(64);
        let cap_frames = min_frames.next_power_of_two();
        Self {
            buf: vec![0.0f32; cap_frames * 2].into_boxed_slice(),
            mask: cap_frames - 1,
            write_pos: 0,
            ceiling_samples: ceiling,
            sample_rate,
        }
    }

    /// Reconfigures for a new sample rate if changed; clears history on rate change.
    pub fn configure(&mut self, sample_rate: f64) {
        if (self.sample_rate - sample_rate).abs() > 0.5 {
            *self = Self::new(sample_rate);
        } else {
            self.clear();
        }
    }

    /// Zeroes the ring buffer without deallocating.
    #[inline(always)]
    pub fn clear(&mut self) {
        self.buf.fill(0.0);
        self.write_pos = 0;
    }

    /// Processes a stereo `f32` block in-place or out-of-place with zero allocations.
    #[inline(always)]
    pub fn process_f32(
        &mut self,
        in_l: &[f32],
        in_r: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
        state: PluginState,
    ) {
        let n = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let pull_samples = ((self.sample_rate * state.neg_delay_ms()) / 1000.0).round() as u32;
        let actual_delay = self.ceiling_samples.saturating_sub(pull_samples) as usize;
        let gain = state.linear_gain();
        let mask = self.mask;
        let mut wp = self.write_pos;

        if actual_delay == 0 {
            for i in 0..n {
                let sl = in_l[i];
                let sr = in_r[i];
                let w_idx = (wp & mask) << 1;
                self.buf[w_idx] = sl;
                self.buf[w_idx + 1] = sr;
                out_l[i] = sl * gain;
                out_r[i] = sr * gain;
                wp = wp.wrapping_add(1);
            }
        } else {
            for i in 0..n {
                let sl = in_l[i];
                let sr = in_r[i];
                let w_idx = (wp & mask) << 1;
                let r_idx = (wp.wrapping_sub(actual_delay) & mask) << 1;
                // Read delayed sample before overwriting in case actual_delay == cap_frames
                let dl = self.buf[r_idx];
                let dr = self.buf[r_idx + 1];
                self.buf[w_idx] = sl;
                self.buf[w_idx + 1] = sr;
                out_l[i] = dl * gain;
                out_r[i] = dr * gain;
                wp = wp.wrapping_add(1);
            }
        }

        self.write_pos = wp;
    }
}
