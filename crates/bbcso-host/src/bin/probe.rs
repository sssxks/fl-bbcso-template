//! Diagnostic probe verifying `BBCSO NegDelay.vst3` impulse timing and `BBC Symphony Orchestra`
//! headless rendering & latency measurement across representative Core articulations.

use std::path::Path;
use std::thread;
use std::time::Duration;

use bbcso_host::analyzer::{analyze_attack, analyze_legato_transition, midi_note_to_hz};
use bbcso_host::com_host::{ScheduledNote, Vst3HostInstance};
use bbcso_host::state_xml::JuceVst3State;
use neg_delay_vst3::dsp::PluginState;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let sr = 48_000.0;

    // 1. Verify deployed `BBCSO NegDelay.vst3`
    let neg_path = Path::new(
        r"C:\Program Files\Common Files\VST3\BBCSO NegDelay.vst3\Contents\x86_64-win\BBCSO NegDelay.vst3",
    );
    let neg_inst = Vst3HostInstance::load(neg_path, sr, 512)?;
    let pdc = neg_inst.latency_samples();
    println!(
        "[NegDelay] CID={:02x?} PDC={} samples ({:.1} ms)",
        neg_inst.processor_cid(),
        pdc,
        (pdc as f64) * 1000.0 / sr
    );
    neg_inst.set_component_state(&PluginState::from_ms(125.0, 0.8).to_wire())?;
    let mut impulse = vec![0.0f32; 30_000];
    impulse[0] = 1.0;
    let out = neg_inst.render_offline(30_000, &[], Some(&impulse))?;
    let peak_idx = out
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i)
        .unwrap_or(0);
    println!(
        "[NegDelay] peak={} -> net shift = {:.2} ms",
        peak_idx,
        ((peak_idx as f64) - (pdc as f64)) * 1000.0 / sr
    );

    // 2. Load `BBC Symphony Orchestra (64 Bit).vst3` and test synthesized single-articulation XMLs!
    let bbc_path = Path::new(
        r"C:\Program Files\Common Files\VST3\BBC Symphony Orchestra (64 Bit).vst3\Contents\x86_64-win\BBC Symphony Orchestra (64 Bit).vst3",
    );
    let bbc = Vst3HostInstance::load(bbc_path, sr, 512)?;
    let init_parsed = JuceVst3State::parse(&bbc.get_component_state()?)
        .ok_or("failed to parse initial BBCSO state")?;
    println!("[BBCSO] initial XML: {}", init_parsed.xml);

    let test_cases = [
        ("Strings", "Violins 1", "b - Violins 1 - Short Spiccato", 67i16, true, false),
        ("Strings", "Violins 1", "b - Violins 1 - Short Pizzicato", 67i16, true, false),
        ("Strings", "Violins 1", "b - Violins 1 - Long", 67i16, false, false),
        ("Strings", "Violins 1", "b - Violins 1 - Legato", 67i16, false, true),
        ("Strings", "Celli", "h - Celli - Legato", 48i16, false, true),
        ("Brass", "Horns a4", "b - Horns a4 - Legato", 55i16, false, true),
        ("Brass", "Horns a4", "b - Horns a4 - Short Staccatissimo", 55i16, true, false),
        ("Woodwinds", "Flute", "a - Flute - Short Staccatissimo", 72i16, true, false),
        ("Woodwinds", "Flute", "a - Flute - Legato", 72i16, false, true),
        ("Percussion", "Timpani", "b - Timpani - Short Hits", 48i16, true, false),
        ("Percussion", "Harp", "c - Harp - Short Sustained", 60i16, true, false),
    ];

    for (fam, inst, artic, note, is_short, is_legato) in test_cases {
        let st = JuceVst3State::new_bbcso_single_articulation(fam, inst, artic, 0);
        bbc.set_component_state(&st.to_bytes())?;

        // Poll sample preload readiness (up to 1.5s, fast break as soon as samples are in RAM!)
        for _ in 0..25 {
            thread::sleep(Duration::from_millis(50));
            let _ = bbc.render_offline(1024, &[], None)?;
        }

        let notes = [
            ScheduledNote {
                frame: 0,
                is_on: true,
                channel: 0,
                pitch: note,
                velocity: 0.80,
                note_id: 1,
            },
            ScheduledNote {
                frame: if is_short { 9600 } else { 28800 },
                is_on: false,
                channel: 0,
                pitch: note,
                velocity: 0.0,
                note_id: 1,
            },
        ];
        let mono = bbc.render_offline(36_000, &notes, None)?;
        let atk = analyze_attack(&mono, sr, is_short);
        println!(
            "  [{artic:<36}] peak={:.4} onset={:5.1}ms slope={:5.1}ms knee={:5.1}ms pk={:5.1}ms",
            atk.peak_abs, atk.onset_ms, atk.max_slope_ms, atk.attack_knee_ms, atk.first_peak_ms
        );

        // Flush voice release before legato render
        let _ = bbc.render_offline(24_000, &[], None)?;

        if is_legato {
            let trig2 = 48_000usize;
            let leg_notes = [
                ScheduledNote {
                    frame: 0,
                    is_on: true,
                    channel: 0,
                    pitch: note,
                    velocity: 0.78,
                    note_id: 10,
                },
                ScheduledNote {
                    frame: trig2,
                    is_on: true,
                    channel: 0,
                    pitch: note + 2,
                    velocity: 0.78,
                    note_id: 11,
                },
                ScheduledNote {
                    frame: trig2 + 2400,
                    is_on: false,
                    channel: 0,
                    pitch: note,
                    velocity: 0.0,
                    note_id: 10,
                },
                ScheduledNote {
                    frame: trig2 + 33_600,
                    is_on: false,
                    channel: 0,
                    pitch: note + 2,
                    velocity: 0.0,
                    note_id: 11,
                },
            ];
            let leg_mono = bbc.render_offline(86_400, &leg_notes, None)?;
            let leg = analyze_legato_transition(
                &leg_mono,
                sr,
                trig2,
                midi_note_to_hz(note as u8),
                midi_note_to_hz((note + 2) as u8),
            );
            println!(
                "    -> LEGATO transition: dip_min={:5.1}ms pitch50={:5.1}ms pitch75={:5.1}ms rec=-{:.0}ms",
                leg.dip_min_ms, leg.pitch_50_ms, leg.pitch_75_ms, leg.recommended_delay_ms
            );
            let _ = bbc.render_offline(24_000, &[], None)?;
        }
    }

    Ok(())
}
