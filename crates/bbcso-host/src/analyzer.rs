//! Safe DSP signal analyzers for objective onset, perceptual attack, and legato transition timing.

#![forbid(unsafe_code)]

use std::f64::consts::TAU;

/// Objective timing metrics (in milliseconds after MIDI NoteOn) for single-note attacks.
#[derive(Clone, Copy, Debug, Default)]
pub struct AttackMetrics {
    /// Peak absolute amplitude observed in the rendered buffer.
    pub peak_abs: f32,
    /// First crossing above `-34 dB` (`2%`) of initial attack peak (physical sound start).
    pub onset_ms: f64,
    /// Instant of steepest envelope rise (`max dE/dt`).
    pub max_slope_ms: f64,
    /// Attack knee (`70%` of initial attack peak), matching perceived rhythmic beat center.
    pub attack_knee_ms: f64,
    /// First prominent attack peak time in milliseconds.
    pub first_peak_ms: f64,
    /// Recommended negative delay compensation in milliseconds for DAW beat alignment.
    pub recommended_delay_ms: f64,
}

/// Objective timing metrics (in milliseconds after overlapping Note 2 MIDI NoteOn) for legato transitions.
#[derive(Clone, Copy, Debug, Default)]
pub struct LegatoMetrics {
    /// Envelope dip minimum during bow/breath slur transition (ms after Note 2 NoteOn).
    pub dip_min_ms: f64,
    /// Instant where target pitch harmonic energy crosses `50%` dominance (`E2 / (E1 + E2) >= 0.5`).
    pub pitch_50_ms: f64,
    /// Instant where target pitch harmonic energy stabilizes at `75%` dominance (`E2 / (E1 + E2) >= 0.75`).
    pub pitch_75_ms: f64,
    /// Recommended negative delay compensation for legato melodic phrases.
    pub recommended_delay_ms: f64,
}

/// Computes a zero-phase (forward-backward boxcar) RMS envelope with window `win_ms`.
fn smooth_rms_envelope(mono: &[f32], sample_rate: f64, win_ms: f64) -> Vec<f32> {
    let n = mono.len();
    if n == 0 {
        return Vec::new();
    }
    let half_w = (((sample_rate * win_ms) / 2000.0).round() as usize).max(1);
    let mut prefix = Vec::with_capacity(n + 1);
    prefix.push(0.0f64);
    let mut acc = 0.0f64;
    for &s in mono {
        let v = s as f64;
        acc += v * v;
        prefix.push(acc);
    }
    let mut env = Vec::with_capacity(n);
    for i in 0..n {
        let lo = i.saturating_sub(half_w);
        let hi = (i + half_w + 1).min(n);
        let mean_sq = (prefix[hi] - prefix[lo]) / ((hi - lo) as f64);
        env.push(mean_sq.max(0.0).sqrt() as f32);
    }
    env
}

/// Analyzes a rendered single-note mono waveform starting at MIDI NoteOn (`frame 0`).
pub fn analyze_attack(mono: &[f32], sample_rate: f64, is_short: bool) -> AttackMetrics {
    let peak_abs = mono.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
    if peak_abs < 1e-5 || mono.is_empty() {
        return AttackMetrics::default();
    }

    // Use 3ms RMS window for short/percussive transients, 8ms RMS window for bowed/blown sustains
    let win_ms = if is_short { 3.0 } else { 8.0 };
    let env = smooth_rms_envelope(mono, sample_rate, win_ms);

    // Search window for initial attack: 220ms for shorts, 420ms for longs
    let search_ms = if is_short { 220.0 } else { 420.0 };
    let search_frames = (((sample_rate * search_ms) / 1000.0) as usize).min(env.len());
    let global_env_max = env[..search_frames].iter().fold(0.0f32, |m, &x| m.max(x));
    if global_env_max < 1e-6 {
        return AttackMetrics {
            peak_abs,
            ..AttackMetrics::default()
        };
    }

    // Find the FIRST prominent attack peak:
    // For shorts, first local plateau/peak >= 75% of search max;
    // For longs (which may crescendo slowly), find the end of the primary initial bow/breath rise:
    // locate max positive slope first, then trace forward until slope flattens or reaches local peak.
    let onset_thresh = global_env_max * 0.03; // ~ -30 dB
    let onset_frame = env[..search_frames]
        .iter()
        .position(|&e| e >= onset_thresh)
        .unwrap_or(0);

    let slope_step = (((sample_rate * 4.0) / 1000.0).round() as usize).max(1);
    let mut max_slope = 0.0f32;
    let mut max_slope_frame = onset_frame;
    // Restrict max-slope search to the initial attack zone (within 180ms of physical onset)
    let slope_end = (onset_frame + ((sample_rate * 180.0) / 1000.0) as usize).min(search_frames);
    for i in onset_frame..slope_end.saturating_sub(slope_step) {
        // Ignore tiny late vibrato bumps once envelope already reached 85% of max
        if env[i] > global_env_max * 0.85 {
            break;
        }
        let d = env[i + slope_step] - env[i];
        if d > max_slope {
            max_slope = d;
            max_slope_frame = i + (slope_step / 2);
        }
    }

    // Trace forward from max_slope_frame to find the primary attack peak / sustain shoulder
    let mut first_peak_frame = max_slope_frame;
    if is_short {
        let min_peak = global_env_max * 0.72;
        let hold_frames = ((sample_rate * 6.0) / 1000.0) as usize;
        let max_transient_span = ((sample_rate * 75.0) / 1000.0) as usize;
        let scan_end = (max_slope_frame + max_transient_span).min(search_frames);
        for i in max_slope_frame..scan_end {
            if env[i] >= env[first_peak_frame] {
                first_peak_frame = i;
            }
            if env[first_peak_frame] >= min_peak
                && (i > first_peak_frame + hold_frames
                    || env[i] < env[first_peak_frame] * 0.88)
            {
                break;
            }
        }
    } else {
        // Sustained articulation: follow rising slope until derivative drops below 12% of max_slope
        // (the "bow/breath lock knee" where attack transitions into sustain)
        let flat_thresh = max_slope * 0.12;
        for i in max_slope_frame..search_frames.saturating_sub(slope_step) {
            first_peak_frame = i;
            if env[i] >= global_env_max * 0.45 && (env[i + slope_step] - env[i]) <= flat_thresh {
                break;
            }
        }
    }

    let ref_level = env[first_peak_frame].max(global_env_max * 0.5);
    let knee_target = if is_short {
        ref_level * 0.75
    } else {
        ref_level * 0.72
    };
    let knee_frame = env[onset_frame..=first_peak_frame]
        .iter()
        .position(|&e| e >= knee_target)
        .map(|off| onset_frame + off)
        .unwrap_or(first_peak_frame);

    let to_ms = |f: usize| (f as f64) * 1000.0 / sample_rate;
    let onset_ms = to_ms(onset_frame);
    let max_slope_ms = to_ms(max_slope_frame);
    let attack_knee_ms = to_ms(knee_frame);
    let first_peak_ms = to_ms(first_peak_frame);

    // For short articulations, aligning the transient knee/peak (~75% up the initial transient) puts
    // the percussive snap dead on the metronome click. For long articulations, the attack knee puts
    // the bow/column engagement right on the beat while keeping natural pre-bow air before the beat.
    let recommended_delay_ms = attack_knee_ms;

    AttackMetrics {
        peak_abs,
        onset_ms,
        max_slope_ms,
        attack_knee_ms,
        first_peak_ms,
        recommended_delay_ms,
    }
}

/// Computes summed harmonic Goertzel power at `f0_hz` (`harmonics 1..=4`) over a Hann-windowed slice.
fn harmonic_power(slice: &[f32], sample_rate: f64, f0_hz: f64) -> f64 {
    let n = slice.len();
    if n < 8 {
        return 0.0;
    }
    let nf = n as f64;
    let mut total_power = 0.0f64;
    for h in 1..=4 {
        let freq = f0_hz * (h as f64);
        if freq >= sample_rate * 0.45 {
            break;
        }
        let omega = TAU * freq / sample_rate;
        let coeff = 2.0 * omega.cos();
        let mut s1 = 0.0f64;
        let mut s2 = 0.0f64;
        for (i, &x) in slice.iter().enumerate() {
            let hann = 0.5 * (1.0 - (TAU * (i as f64) / (nf - 1.0)).cos());
            let s0 = (x as f64) * hann + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
        // Weight fundamental & 2nd harmonic strongest
        let weight = 1.0 / (h as f64);
        total_power += power.max(0.0) * weight;
    }
    total_power
}

/// Analyzes a two-note overlapping legato render where Note 1 (`f1_hz`) is playing and Note 2 (`f2_hz`)
/// triggers at `note2_trigger_frame`, measuring exact pitch-transition arrival in milliseconds.
pub fn analyze_legato_transition(
    mono: &[f32],
    sample_rate: f64,
    note2_trigger_frame: usize,
    f1_hz: f64,
    f2_hz: f64,
) -> LegatoMetrics {
    if note2_trigger_frame >= mono.len() {
        return LegatoMetrics::default();
    }
    // 56ms symmetric Hann window resolves intervals down to low brass/basses cleanly with zero group delay
    let win_frames = (((sample_rate * 56.0) / 1000.0).round() as usize).max(128);
    let hop_frames = (((sample_rate * 2.0) / 1000.0).round() as usize).max(1);
    let max_scan_frames = (((sample_rate * 440.0) / 1000.0) as usize)
        .min(mono.len().saturating_sub(note2_trigger_frame + win_frames));

    let post_slice =
        &mono[note2_trigger_frame..(note2_trigger_frame + max_scan_frames).min(mono.len())];
    let peak_post = post_slice.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
    if peak_post < 1e-4 {
        return LegatoMetrics::default();
    }

    // Measure Note 1 steady-state spectral leakage into `f2_hz` 120ms BEFORE Note 2 triggers
    let pre_off = ((sample_rate * 0.120) as usize).min(note2_trigger_frame);
    let pre_center = note2_trigger_frame - pre_off;
    let pre_start = pre_center.saturating_sub(win_frames / 2);
    let pre_end = (pre_start + win_frames).min(note2_trigger_frame);
    let base_p1 = harmonic_power(&mono[pre_start..pre_end], sample_rate, f1_hz);
    let base_p2 = harmonic_power(&mono[pre_start..pre_end], sample_rate, f2_hz);
    if base_p1 < 1e-10 {
        return LegatoMetrics::default();
    }
    let leak_ratio = (base_p2 / base_p1).min(0.85);

    let env = smooth_rms_envelope(post_slice, sample_rate, 10.0);
    let dip_end = (((sample_rate * 280.0) / 1000.0) as usize).min(env.len());
    let mut dip_min_idx = 0usize;
    for i in 0..dip_end {
        if env[i] < env[dip_min_idx] {
            dip_min_idx = i;
        }
    }
    let dip_min_ms = (dip_min_idx as f64) * 1000.0 / sample_rate;

    let mut pitch_50_ms = 0.0f64;
    let mut pitch_75_ms = 0.0f64;
    let mut found_50 = false;
    let mut found_75 = false;

    let mut off = 0usize;
    while off < max_scan_frames {
        let center = note2_trigger_frame + off;
        let start = center.saturating_sub(win_frames / 2);
        let end = (start + win_frames).min(mono.len());
        let p1 = harmonic_power(&mono[start..end], sample_rate, f1_hz);
        let raw_p2 = harmonic_power(&mono[start..end], sample_rate, f2_hz);
        let p2 = (raw_p2 - p1 * leak_ratio * 1.15).max(0.0);
        let sum = p1 + p2;
        if sum > 1e-10 {
            let ratio = p2 / sum;
            let ms = (off as f64) * 1000.0 / sample_rate;
            if !found_50 && ratio >= 0.50 {
                pitch_50_ms = ms;
                found_50 = true;
            }
            if found_50 && !found_75 && ratio >= 0.75 {
                pitch_75_ms = ms;
                found_75 = true;
                break;
            }
        }
        off += hop_frames;
    }

    if !found_75 {
        pitch_75_ms = pitch_50_ms;
    }
    let recommended_delay_ms = if pitch_50_ms > 5.0 {
        pitch_50_ms
    } else {
        dip_min_ms
    };

    LegatoMetrics {
        dip_min_ms,
        pitch_50_ms,
        pitch_75_ms,
        recommended_delay_ms,
    }
}

/// Converts a MIDI note number (`69 = A4 = 440 Hz`) to frequency in Hz.
#[inline(always)]
pub fn midi_note_to_hz(note: u8) -> f64 {
    440.0 * 2.0f64.powf(((note as f64) - 69.0) / 12.0)
}
