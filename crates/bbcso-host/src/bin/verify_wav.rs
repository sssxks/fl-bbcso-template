//! Beat-grid acoustic alignment verifier for FL Studio rendered `.wav` files.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::Path;

use bbcso_host::analyzer::analyze_attack;

struct WavData {
    sample_rate: u32,
    channels: u16,
    mono: Vec<f32>,
}

fn parse_wav(bytes: &[u8]) -> Result<WavData, String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".to_string());
    }
    let mut pos = 12usize;
    let mut audio_format = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits_per_sample = 0u16;
    let mut pcm_slice: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let sz = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let body_start = pos + 8;
        let body_end = (body_start + sz).min(bytes.len());
        let body = &bytes[body_start..body_end];

        if id == b"fmt " && body.len() >= 16 {
            audio_format = u16::from_le_bytes([body[0], body[1]]);
            channels = u16::from_le_bytes([body[2], body[3]]);
            sample_rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            bits_per_sample = u16::from_le_bytes([body[14], body[15]]);
            if audio_format == 0xFFFE && body.len() >= 26 {
                audio_format = u16::from_le_bytes([body[24], body[25]]);
            }
        } else if id == b"data" {
            pcm_slice = Some(body);
        }
        pos = body_start + sz + (sz & 1);
    }

    let raw = pcm_slice.ok_or_else(|| "missing data chunk".to_string())?;
    if channels == 0 || sample_rate == 0 {
        return Err("invalid fmt chunk".to_string());
    }
    let ch = channels as usize;
    let bytes_per_sample = (bits_per_sample as usize) / 8;
    let frame_stride = ch * bytes_per_sample;
    if frame_stride == 0 {
        return Err("zero frame stride".to_string());
    }
    let frames = raw.len() / frame_stride;
    let mut mono = Vec::with_capacity(frames);

    for f in 0..frames {
        let base = f * frame_stride;
        let mut sum = 0.0f32;
        for c in 0..ch {
            let off = base + c * bytes_per_sample;
            let s = match (audio_format, bits_per_sample) {
                (3, 32) => f32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]),
                (1, 16) => {
                    (i16::from_le_bytes([raw[off], raw[off + 1]]) as f32) / 32_768.0
                }
                (1, 24) => {
                    let v = ((raw[off] as i32)
                        | ((raw[off + 1] as i32) << 8)
                        | (((raw[off + 2] as i8) as i32) << 16)) as f32;
                    v / 8_388_608.0
                }
                (1, 32) => {
                    (i32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]])
                        as f32)
                        / 2_147_483_648.0
                }
                _ => {
                    return Err(format!(
                        "unsupported WAV format={audio_format} bits={bits_per_sample}"
                    ));
                }
            };
            sum += s;
        }
        mono.push(sum / (ch as f32));
    }

    Ok(WavData {
        sample_rate,
        channels,
        mono,
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path_str = env::args()
        .nth(1)
        .unwrap_or_else(|| "target/verify_grid_alignment.wav".to_string());
    let raw = fs::read(Path::new(&path_str))?;
    let wav = parse_wav(&raw)?;
    let sr = wav.sample_rate as f64;
    let dur_s = (wav.mono.len() as f64) / sr;
    let global_peak = wav.mono.iter().fold(0.0f32, |m, &x| m.max(x.abs()));

    println!(
        "WAV: {} Hz, {} ch, {} frames ({:.3}s), global_peak={:.5}",
        wav.sample_rate,
        wav.channels,
        wav.mono.len(),
        dur_s,
        global_peak
    );

    // Inspect 50ms windows across the entire timeline first so we see exact energy profile
    println!("\n--- 50ms RMS & Peak Timeline ---");
    let step = ((sr * 0.05) as usize).max(1);
    for (idx, chunk) in wav.mono.chunks(step).enumerate() {
        let t_ms = (idx as f64) * 50.0;
        let pk = chunk.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
        let rms = (chunk.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>()
            / (chunk.len() as f64))
            .sqrt();
        if pk > 1e-4 {
            println!("t={:6.1}ms .. {:6.1}ms | peak={:.5} | rms={:.5}", t_ms, t_ms + 50.0, pk, rms);
        }
    }

    // Inspect each scheduled beat window `[-200ms, +250ms]` around target grid beats:
    // Beat 2 = 500ms (Click Ref)
    // Beat 3 = 1000ms (BRSO Color 1 -> Violins 1 Spiccato)
    // Beat 4 = 1500ms (BRSO Color 4 -> Celli Spiccato)
    // Bar 2 Beat 1 = 2000ms (Direct Patcher Color 3 -> Violas Spiccato)
    // Bar 2 Beat 3 = 3000ms (Click Ref)
    println!("\n--- Beat Grid Alignment Analysis ---");
    let targets: [(f64, &str); 5] = [
        (1000.0, "t=1.000s Fruit Kick Click Ref #1"),
        (3000.0, "t=3.000s BRSO Color 1 -> Violins 1 Spiccato"),
        (5000.0, "t=5.000s BRSO Color 4 -> Celli Spiccato"),
        (7000.0, "t=7.000s Direct Patcher Color 3 -> Violas Spiccato"),
        (9000.0, "t=9.000s Fruit Kick Click Ref #2"),
    ];
    for (beat_ms, label) in targets {
        let win_start_ms = (beat_ms - 180.0).max(0.0);
        let win_end_ms = beat_ms + 220.0;
        let s_idx = ((win_start_ms * sr / 1000.0).round() as usize).min(wav.mono.len());
        let e_idx = ((win_end_ms * sr / 1000.0).round() as usize).min(wav.mono.len());
        if s_idx >= e_idx {
            continue;
        }
        let m = analyze_attack(&wav.mono[s_idx..e_idx], sr, true);
        let abs_onset = win_start_ms + m.onset_ms;
        let abs_knee = win_start_ms + m.attack_knee_ms;
        let abs_peak = win_start_ms + m.first_peak_ms;
        let err_knee = abs_knee - beat_ms;
        println!(
            "{label}:\n  peak={:.5} | onset={:.1}ms ({:+.1}ms) | knee={:.1}ms ({:+.1}ms vs grid) | peak_t={:.1}ms ({:+.1}ms)",
            m.peak_abs,
            abs_onset,
            abs_onset - beat_ms,
            abs_knee,
            err_knee,
            abs_peak,
            abs_peak - beat_ms
        );
    }

    Ok(())
}
