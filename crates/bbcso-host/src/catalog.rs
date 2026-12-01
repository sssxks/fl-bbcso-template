//! Complete BBCSO Core v1.5.0 instrument catalog and adaptive batch VST3 latency measurement.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use crate::analyzer::{
    AttackMetrics, LegatoMetrics, analyze_attack, analyze_legato_transition, midi_note_to_hz,
};
use crate::com_host::{HostError, ScheduledNote, Vst3HostInstance, pump_win32_messages};
use crate::state_xml::{JuceVst3State, zmulti_path_to_artic_name};

/// Orchestral section family in BBCSO Core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// Bowed & plucked strings (`Violins 1`, `Violins 2`, `Violas`, `Celli`, `Basses`).
    Strings,
    /// Solo & `a3` woodwinds (`Piccolo`, `Flute`, `Oboe`, `Clarinet`, `Bassoon`).
    Woodwinds,
    /// Solo & ensemble brass (`Horn`, `Trumpet`, `Tenor Trombone`, `Bass Trombones`, `Tuba`).
    Brass,
    /// Harp, Celeste, Timpani, Tuned Mallets, and Untuned Percussion.
    Percussion,
}

impl Section {
    /// BBCSO XML `<META family="..."/>` string.
    #[inline(always)]
    pub const fn xml_family(self) -> &'static str {
        match self {
            Self::Strings => "Strings",
            Self::Woodwinds => "Woodwinds",
            Self::Brass => "Brass",
            Self::Percussion => "Percussion",
        }
    }

    /// Subfolder under `Patches/v1.5.0/`.
    #[inline(always)]
    pub const fn patches_subdir(self) -> &'static str {
        match self {
            Self::Strings => "Core Strings",
            Self::Woodwinds => "Core Woodwinds",
            Self::Brass => "Core Brass",
            Self::Percussion => "Core Percussion",
        }
    }

    /// Human-readable Chinese + English folder label for organized preset output.
    #[inline(always)]
    pub const fn folder_name(self) -> &'static str {
        match self {
            Self::Strings => "01 Strings",
            Self::Woodwinds => "02 Woodwinds",
            Self::Brass => "03 Brass",
            Self::Percussion => "04 Percussion & Harp",
        }
    }

    /// Subtle BGR24 tint color used on FL Studio Channel Rack & Mixer tracks.
    #[inline(always)]
    pub const fn fl_color_bgr(self) -> u32 {
        match self {
            Self::Strings => 0x0052_6E9C,    // Warm amber-brown
            Self::Woodwinds => 0x008A_7A4B,  // Teal-slate
            Self::Brass => 0x0044_77A8,      // Brass gold
            Self::Percussion => 0x0078_587C, // Plum-violet
        }
    }
}

/// Static specification of one licensed BBCSO Core instrument.
#[derive(Clone, Copy, Debug)]
pub struct InstrumentSpec {
    /// Orchestral family.
    pub section: Section,
    /// Canonical BBCSO Core display name (e.g. `"Violins 1"`, `"Horns a4"`).
    pub name: &'static str,
    /// Compact short label for Control Surface faders & Piano Roll color tags (e.g. `"Vln 1"`).
    pub short_name: &'static str,
    /// Exact `.zmulti` filename prefix before the articulation suffix.
    pub zmulti_prefix: &'static str,
    /// Representative mid-compass MIDI pitch (`60 = C4`) for objective measurement.
    pub test_pitch: i16,
}

/// All 32 licensed instruments in BBC Symphony Orchestra Core v1.5.0, ordered in standard orchestral score order.
pub const CORE_INSTRUMENTS: [InstrumentSpec; 32] = [
    // --- Woodwinds (9) ---
    InstrumentSpec {
        section: Section::Woodwinds,
        name: "Piccolo",
        short_name: "Picc",
        zmulti_prefix: "BBCSOC_c___Piccolo___",
        test_pitch: 79,
    },
    InstrumentSpec {
        section: Section::Woodwinds,
        name: "Flute",
        short_name: "Fl Solo",
        zmulti_prefix: "BBCSOC_a___Flute___",
        test_pitch: 72,
    },
    InstrumentSpec {
        section: Section::Woodwinds,
        name: "Flutes a3",
        short_name: "Fl a3",
        zmulti_prefix: "BBCSOC_b___Flutes_a3___",
        test_pitch: 72,
    },
    InstrumentSpec {
        section: Section::Woodwinds,
        name: "Oboe",
        short_name: "Ob Solo",
        zmulti_prefix: "BBCSOC_d___Oboe___",
        test_pitch: 67,
    },
    InstrumentSpec {
        section: Section::Woodwinds,
        name: "Oboes a3",
        short_name: "Ob a3",
        zmulti_prefix: "BBCSOC_e___Oboes_a3___",
        test_pitch: 67,
    },
    InstrumentSpec {
        section: Section::Woodwinds,
        name: "Clarinet",
        short_name: "Cl Solo",
        zmulti_prefix: "BBCSOC_f___Clarinet___",
        test_pitch: 62,
    },
    InstrumentSpec {
        section: Section::Woodwinds,
        name: "Clarinets a3",
        short_name: "Cl a3",
        zmulti_prefix: "BBCSOC_g___Clarinets_a3___",
        test_pitch: 62,
    },
    InstrumentSpec {
        section: Section::Woodwinds,
        name: "Bassoon",
        short_name: "Bsn Solo",
        zmulti_prefix: "BBCSOC_h___Bassoon___",
        test_pitch: 48,
    },
    InstrumentSpec {
        section: Section::Woodwinds,
        name: "Bassoons a3",
        short_name: "Bsn a3",
        zmulti_prefix: "BBCSOC_i___Bassoons_a3___",
        test_pitch: 48,
    },
    // --- Brass (8) ---
    InstrumentSpec {
        section: Section::Brass,
        name: "Horn",
        short_name: "Hn Solo",
        zmulti_prefix: "BBCSOC_a___Horn___",
        test_pitch: 55,
    },
    InstrumentSpec {
        section: Section::Brass,
        name: "Horns a4",
        short_name: "Hn a4",
        zmulti_prefix: "BBCSOC_b___Horns_a4___",
        test_pitch: 55,
    },
    InstrumentSpec {
        section: Section::Brass,
        name: "Trumpet",
        short_name: "Tpt Solo",
        zmulti_prefix: "BBCSOC_c___Trumpet___",
        test_pitch: 65,
    },
    InstrumentSpec {
        section: Section::Brass,
        name: "Trumpets a2",
        short_name: "Tpt a2",
        zmulti_prefix: "BBCSOC_d___Trumpets_a2___",
        test_pitch: 65,
    },
    InstrumentSpec {
        section: Section::Brass,
        name: "Tenor Trombone",
        short_name: "Tbn Solo",
        zmulti_prefix: "BBCSOC_e___Tenor_Trombone___",
        test_pitch: 50,
    },
    InstrumentSpec {
        section: Section::Brass,
        name: "Tenor Trombones a3",
        short_name: "Tbn a3",
        zmulti_prefix: "BBCSOC_f___Tenor_Trombones_a3___",
        test_pitch: 50,
    },
    InstrumentSpec {
        section: Section::Brass,
        name: "Bass Trombones a2",
        short_name: "BTbn a2",
        zmulti_prefix: "BBCSOC_h___Bass_Trombones_a2___",
        test_pitch: 43,
    },
    InstrumentSpec {
        section: Section::Brass,
        name: "Tuba",
        short_name: "Tuba",
        zmulti_prefix: "BBCSOC_i___Tuba___",
        test_pitch: 38,
    },
    // --- Percussion & Harp (10) ---
    InstrumentSpec {
        section: Section::Percussion,
        name: "Timpani",
        short_name: "Timp",
        zmulti_prefix: "BBCSOC_b___Timpani___",
        test_pitch: 48,
    },
    InstrumentSpec {
        section: Section::Percussion,
        name: "Untuned Percussion",
        short_name: "Perc",
        zmulti_prefix: "BBCSOC_a___Untuned_Percussion___",
        test_pitch: 48,
    },
    InstrumentSpec {
        section: Section::Percussion,
        name: "Harp",
        short_name: "Harp",
        zmulti_prefix: "BBCSOC_c___Harp___",
        test_pitch: 60,
    },
    InstrumentSpec {
        section: Section::Percussion,
        name: "Celeste",
        short_name: "Cel",
        zmulti_prefix: "BBCSOC_e___Celeste___",
        test_pitch: 72,
    },
    InstrumentSpec {
        section: Section::Percussion,
        name: "Tubular Bells",
        short_name: "Bells",
        zmulti_prefix: "BBCSOC_h___Tubular_bells___",
        test_pitch: 65,
    },
    InstrumentSpec {
        section: Section::Percussion,
        name: "Glockenspiel",
        short_name: "Glock",
        zmulti_prefix: "BBCSOC_g___Glockenspiel___",
        test_pitch: 84,
    },
    InstrumentSpec {
        section: Section::Percussion,
        name: "Xylophone",
        short_name: "Xylo",
        zmulti_prefix: "BBCSOC_f___Xylophone___",
        test_pitch: 72,
    },
    InstrumentSpec {
        section: Section::Percussion,
        name: "Marimba",
        short_name: "Mar",
        zmulti_prefix: "BBCSOC_d___Marimba___",
        test_pitch: 60,
    },
    InstrumentSpec {
        section: Section::Percussion,
        name: "Vibraphone",
        short_name: "Vib",
        zmulti_prefix: "BBCSOC_i___Vibraphone___",
        test_pitch: 65,
    },
    InstrumentSpec {
        section: Section::Percussion,
        name: "Crotales",
        short_name: "Crot",
        zmulti_prefix: "BBCSOC_j___Crotales___",
        test_pitch: 84,
    },
    // --- Strings (5) ---
    InstrumentSpec {
        section: Section::Strings,
        name: "Violins 1",
        short_name: "Vln 1",
        zmulti_prefix: "BBCSOC_b___Violins_1___",
        test_pitch: 69,
    },
    InstrumentSpec {
        section: Section::Strings,
        name: "Violins 2",
        short_name: "Vln 2",
        zmulti_prefix: "BBCSOC_d___Violins_2___",
        test_pitch: 67,
    },
    InstrumentSpec {
        section: Section::Strings,
        name: "Violas",
        short_name: "Vla",
        zmulti_prefix: "BBCSOC_f___Violas___",
        test_pitch: 60,
    },
    InstrumentSpec {
        section: Section::Strings,
        name: "Celli",
        short_name: "Vlc",
        zmulti_prefix: "BBCSOC_h___Celli___",
        test_pitch: 48,
    },
    InstrumentSpec {
        section: Section::Strings,
        name: "Basses",
        short_name: "CB",
        zmulti_prefix: "BBCSOC_j___Basses___",
        test_pitch: 40,
    },
];

///Measured articulation entry with synthesized VST3 state and objective acoustic timing.
#[derive(Clone, Debug)]
pub struct MeasuredArticulation {
    /// Clean human-readable articulation title (e.g. `"Legato"`, `"Short Spiccato"`).
    pub title: String,
    /// Compact label (`<= 12` chars) for Control Surface faders (e.g. `"Spicc"`).
    pub short_label: String,
    /// Exact BBCSO `a_name` attribute (e.g. `"b - Violins 1 - Legato"`).
    pub artic_a_name: String,
    /// Whether this articulation is a true overlapping legato patch.
    pub is_legato: bool,
    /// Whether this articulation is a short/percussive one-shot or staccato patch.
    pub is_short: bool,
    /// MIDI note number that produced the measured waveform.
    pub measured_pitch: i16,
    /// Single-note attack metrics.
    pub attack: AttackMetrics,
    /// Optional two-note overlapping legato transition metrics.
    pub legato: Option<LegatoMetrics>,
    /// Final objective negative delay in milliseconds (`0.0..=500.0`) used in `BBCSO NegDelay`.
    pub neg_delay_ms: f64,
    /// Synthesized `IComponent::setState` bytes (`MIDI Ch = Any`) ready for embedding into Fruity Wrapper.
    pub vst3_component_state: Vec<u8>,
}

/// Complete measured BBCSO Core instrument containing all of its ordered articulations.
#[derive(Clone, Debug)]
pub struct MeasuredInstrument {
    /// Static instrument specification.
    pub spec: InstrumentSpec,
    /// Ordered articulations (slot 0 = Color 1 `Legato`, slot 1 = Color 2 `Long`, etc.).
    pub articulations: Vec<MeasuredArticulation>,
}

/// Canonical unified slot sort key so Color 1 is ALWAYS `Legato`, Color 2 is ALWAYS `Long`,
/// followed by expressive longs, shorts, tremolos, and trills across the entire orchestra!
fn articulation_sort_rank(title: &str) -> u32 {
    match title {
        "Legato" => 10,
        "Long" => 20,
        "Legato (Extended)" => 25,
        "Long CS" | "Long (Muted)" | "Short Sustained" => 30,
        "Long Sul Tasto" | "Long Cuivre" | "Long Flutter" => 40,
        "Long Flautando" | "Long Sfz" => 50,
        "Long Sul Pont" => 60,
        "Long Harmonics" => 70,
        "Long Marcato Attack" => 80,
        "Short Marcato" => 85,
        "Short Tenuto" | "Short Marcato (Muted)" | "Short Damped Medium" => 90,
        "Short Spiccato" | "Short Staccatissimo" | "Short Hits" => 100,
        "Short Staccato" | "Short Staccatissimo (Muted)" | "Short Damped" | "Short Hits Damped" => {
            110
        }
        "Short Pizzicato" | "Multitongue" | "Short Hits Soft" => 120,
        "Short Pizzicato Bartok" | "Short Hits Super Damped" => 130,
        "Short Col Legno" | "Short Hits Bowed" => 140,
        "Tremolo" | "Long Rolls" | "Long Bisbigliando Trem" => 150,
        "Trill (Major 2nd)" | "Long Trills" | "Long Rolls Soft" => 160,
        "Trill (Minor 2nd)" | "Long Rolls Hotrods" => 170,
        "Rips" => 175,
        "Falls" | "Short Gliss" => 180,
        // Extended String FX (> 16th slot on Strings, placed into companion Extended preset)
        "Short Spiccato CS" | "Short Spicc CS" => 210,
        "Short Harmonics" => 220,
        "Tremolo CS" => 230,
        "Tremolo Sul Pont" => 240,
        _ => 190,
    }
}

/// Produces a concise label (`<= 10` chars) for Control Surface faders.
pub fn compact_artic_label(title: &str) -> String {
    let mapped = match title {
        "Legato" => "Legato",
        "Legato (Extended)" => "Leg Ext",
        "Long" => "Long",
        "Long CS" => "Long CS",
        "Long (Muted)" => "Long Mute",
        "Long Sul Tasto" => "Sul Tasto",
        "Long Flautando" => "Flautando",
        "Long Sul Pont" => "Sul Pont",
        "Long Harmonics" => "Harm Long",
        "Long Marcato Attack" => "Marc Long",
        "Long Cuivre" => "Cuivre",
        "Long Flutter" => "Flutter",
        "Long Sfz" => "Sfz",
        "Short Marcato" => "Marcato",
        "Short Marcato (Muted)" => "Marc Mute",
        "Short Tenuto" => "Tenuto",
        "Short Spiccato" => "Spiccato",
        "Short Spiccato CS" | "Short Spicc CS" => "Spicc CS",
        "Short Staccato" => "Staccato",
        "Short Staccatissimo" => "Staccmo",
        "Short Staccatissimo (Muted)" => "Stac Mute",
        "Short Pizzicato" => "Pizz",
        "Short Pizzicato Bartok" => "Bartok",
        "Short Col Legno" => "Col Legno",
        "Short Harmonics" => "Harm Shrt",
        "Multitongue" => "MultiTng",
        "Tremolo" => "Tremolo",
        "Tremolo CS" => "Trem CS",
        "Tremolo Sul Pont" => "Trem Pont",
        "Trill (Major 2nd)" => "Trill Maj2",
        "Trill (Minor 2nd)" => "Trill Min2",
        "Long Rolls" => "Rolls",
        "Long Rolls Soft" => "Roll Soft",
        "Long Rolls Hotrods" => "Roll Rods",
        "Short Hits" => "Hits",
        "Short Hits Soft" => "Hits Soft",
        "Short Hits Damped" => "Damped",
        "Short Hits Damped Soft" => "Damp Soft",
        "Short Hits Super Damped" => "Sup Damp",
        "Short Hits Hotrods" => "Hits Rods",
        "Hotrods Hits Damped" => "Rods Damp",
        "Short Sustained" => "Sustained",
        "Short Damped" => "Damped",
        "Short Damped Medium" => "Damp Med",
        "Short Gliss" => "Gliss",
        "Long Bisbigliando Trem" => "Bisbig",
        "Long Trills" => "Trills",
        "Short Hits Bowed" => "Bowed",
        other => other,
    };
    mapped.chars().take(11).collect()
}

/// Discovers `.zmulti` patch files for `spec` under `patches_v15_dir` (excluding `_Discover` duplicates).
fn discover_instrument_patches(patches_v15_dir: &Path, spec: InstrumentSpec) -> Vec<(String, PathBuf)> {
    let dir = patches_v15_dir.join(spec.section.patches_subdir());
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("zmulti") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !stem.starts_with(spec.zmulti_prefix) || stem.ends_with("_Discover") {
            continue;
        }
        let raw_suffix = &stem[spec.zmulti_prefix.len()..];
        let title = raw_suffix.replace('_', " ");
        found.push((title, path));
    }
    found.sort_by(|a, b| {
        articulation_sort_rank(&a.0)
            .cmp(&articulation_sort_rank(&b.0))
            .then_with(|| a.0.cmp(&b.0))
    });
    found
}

/// Drains any residual hall/reverb tail naturally (without `setActive(0)` which can interrupt
/// Spitfire's background sample loader) until two consecutive 200ms blocks fall below `1e-5` (`-100 dBFS`).
fn drain_until_silent(bbc: &Vst3HostInstance) -> Result<(), HostError> {
    pump_win32_messages();
    let mut quiet_streak = 0u32;
    for _ in 0..120 {
        let tail = bbc.render_offline(9600, &[], None)?;
        let max_abs = tail.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
        if max_abs < 1e-5 {
            quiet_streak += 1;
            if quiet_streak >= 2 {
                break;
            }
        } else {
            quiet_streak = 0;
        }
    }
    Ok(())
}

/// Waits adaptively for BBCSO's background sample loader to finish preloading the current patch,
/// returning the active MIDI pitch that triggers genuine sample audio (`peak > 1.5e-4` from a `< 1e-5` floor).
fn wait_preload_and_find_pitch(
    bbc: &Vst3HostInstance,
    spec: InstrumentSpec,
    title: &str,
) -> Result<i16, HostError> {
    let preferred_pitch = spec.test_pitch;
    // Allow Spitfire's single async `setState` job to unload the previous `.zmulti` cleanly
    thread::sleep(Duration::from_millis(150));
    pump_win32_messages();
    drain_until_silent(bbc)?;

    let harmonic_keys: [i16; 5] = [
        preferred_pitch,
        (preferred_pitch + 12).min(96),
        84,
        72,
        60,
    ];
    let general_fallbacks: [i16; 6] = [
        preferred_pitch,
        (preferred_pitch + 12).min(96),
        (preferred_pitch - 12).max(24),
        60,
        48,
        72,
    ];

    let is_untuned = spec.name == "Untuned Percussion" || title == "Short Gliss";
    let is_harmonics = title.contains("Harmonics");

    for attempt in 0..90usize {
        thread::sleep(Duration::from_millis(if is_untuned && attempt >= 4 {
            10
        } else if attempt < 4 {
            35
        } else {
            45
        }));
        pump_win32_messages();

        let pitch = if is_untuned {
            if attempt < 4 {
                preferred_pitch
            } else {
                // Scan full chromatic range 24..=95 (including black keys used by `Toys`!)
                24 + (((attempt - 4) as i16) % 72)
            }
        } else if is_harmonics {
            if attempt < 4 {
                preferred_pitch
            } else {
                harmonic_keys[(attempt - 4) % harmonic_keys.len()]
            }
        } else if attempt < 45 {
            preferred_pitch
        } else {
            general_fallbacks[(attempt - 45) % general_fallbacks.len()]
        };

        let probe_notes = [
            ScheduledNote {
                frame: 0,
                is_on: true,
                channel: 0,
                pitch,
                velocity: 0.85,
                note_id: 900 + attempt as i32,
            },
            ScheduledNote {
                frame: 12_000,
                is_on: false,
                channel: 0,
                pitch,
                velocity: 0.0,
                note_id: 900 + attempt as i32,
            },
        ];
        let audio = bbc.render_offline(19_200, &probe_notes, None)?;
        let max_abs = audio.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
        if max_abs > 1.5e-4 {
            // Brief settle so all round-robin / release layers complete streaming into RAM
            thread::sleep(Duration::from_millis(25));
            pump_win32_messages();
            drain_until_silent(bbc)?;
            if pitch != preferred_pitch && !is_untuned {
                let recheck = [
                    ScheduledNote {
                        frame: 0,
                        is_on: true,
                        channel: 0,
                        pitch: preferred_pitch,
                        velocity: 0.85,
                        note_id: 999,
                    },
                    ScheduledNote {
                        frame: 12_000,
                        is_on: false,
                        channel: 0,
                        pitch: preferred_pitch,
                        velocity: 0.0,
                        note_id: 999,
                    },
                ];
                let audio2 = bbc.render_offline(19_200, &recheck, None)?;
                let max2 = audio2.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
                drain_until_silent(bbc)?;
                if max2 > 1.5e-4 {
                    return Ok(preferred_pitch);
                }
            }
            return Ok(pitch);
        }
    }
    drain_until_silent(bbc)?;
    Ok(preferred_pitch)
}

/// Loads `BBC Symphony Orchestra (64 Bit).vst3` and objectively measures every articulation across
/// all 32 BBCSO Core instruments in batch offline mode.
pub fn measure_full_core_catalog(
    vst3_dll: &Path,
    patches_v15_dir: &Path,
) -> Result<([u8; 16], Vec<MeasuredInstrument>), HostError> {
    measure_filtered_core_catalog(vst3_dll, patches_v15_dir, None)
}

/// Measures either the entire BBCSO Core catalog (`artic_filter = None`) or a specific articulation
/// subset (e.g. `Some("Short Spiccato")` for rapid FL Studio CLI smoke tests).
pub fn measure_filtered_core_catalog(
    vst3_dll: &Path,
    patches_v15_dir: &Path,
    artic_filter: Option<&str>,
) -> Result<([u8; 16], Vec<MeasuredInstrument>), HostError> {
    let sr = 48_000.0;
    let bbc = Vst3HostInstance::load(vst3_dll, sr, 512)?;
    let bbc_cid = bbc.processor_cid();

    let mut results = Vec::with_capacity(CORE_INSTRUMENTS.len());

    for spec in CORE_INSTRUMENTS {
        if artic_filter.is_some() && spec.section != Section::Strings {
            continue;
        }
        let patches = discover_instrument_patches(patches_v15_dir, spec);
        let mut measured_artics = Vec::with_capacity(patches.len());

        for (title, zmulti_path) in patches {
            if let Some(target_title) = artic_filter
                && title != target_title
            {
                continue;
            }
            let Some(a_name) = zmulti_path_to_artic_name(&zmulti_path) else {
                continue;
            };
            let is_legato = title.starts_with("Legato");
            let is_short = (title.starts_with("Short")
                || title == "Multitongue"
                || title.contains("Hits")
                || (spec.section == Section::Percussion
                    && !title.starts_with("Long")
                    && title != "Short Gliss"))
                && title != "Short Hits Bowed";

            drain_until_silent(&bbc)?;
            let state_obj = JuceVst3State::new_bbcso_single_articulation(
                spec.section.xml_family(),
                spec.name,
                &a_name,
                0, // Omni (`Any`) so offline host & VFX Color Mapper voice outputs route seamlessly!
            );
            let comp_bytes = state_obj.to_bytes();

            let gate_frames = if is_short { 9600 } else { 26_400 };
            let render_frames = if is_short { 24_000 } else { 36_000 };
            let mut active_pitch = spec.test_pitch;
            let mut attack = AttackMetrics::default();
            for retry in 0..5usize {
                if retry > 0 {
                    thread::sleep(Duration::from_millis(250));
                    pump_win32_messages();
                    drain_until_silent(&bbc)?;
                }
                bbc.set_component_state(&comp_bytes)?;
                active_pitch = wait_preload_and_find_pitch(&bbc, spec, &title)?;
                let notes = [
                    ScheduledNote {
                        frame: 0,
                        is_on: true,
                        channel: 0,
                        pitch: active_pitch,
                        velocity: 0.80,
                        note_id: 1 + (retry as i32) * 10,
                    },
                    ScheduledNote {
                        frame: gate_frames,
                        is_on: false,
                        channel: 0,
                        pitch: active_pitch,
                        velocity: 0.0,
                        note_id: 1 + (retry as i32) * 10,
                    },
                ];
                let mono = bbc.render_offline(render_frames, &notes, None)?;
                attack = analyze_attack(&mono, sr, is_short);
                drain_until_silent(&bbc)?;
                if attack.peak_abs >= 1e-4 && attack.recommended_delay_ms > 0.0 {
                    break;
                }
            }

            let legato = if is_legato {
                let trig2 = 43_200usize; // 0.90s into Note 1
                let note2_pitch = active_pitch + 3; // Minor 3rd slur (+3 semitones)
                let leg_notes = [
                    ScheduledNote {
                        frame: 0,
                        is_on: true,
                        channel: 0,
                        pitch: active_pitch,
                        velocity: 0.78,
                        note_id: 10,
                    },
                    ScheduledNote {
                        frame: trig2,
                        is_on: true,
                        channel: 0,
                        pitch: note2_pitch,
                        velocity: 0.78,
                        note_id: 11,
                    },
                    ScheduledNote {
                        frame: trig2 + 960, // 20ms legato overlap
                        is_on: false,
                        channel: 0,
                        pitch: active_pitch,
                        velocity: 0.0,
                        note_id: 10,
                    },
                    ScheduledNote {
                        frame: trig2 + 28_800,
                        is_on: false,
                        channel: 0,
                        pitch: note2_pitch,
                        velocity: 0.0,
                        note_id: 11,
                    },
                ];
                let leg_mono = bbc.render_offline(76_800, &leg_notes, None)?;
                let m = analyze_legato_transition(
                    &leg_mono,
                    sr,
                    trig2,
                    midi_note_to_hz(active_pitch as u8),
                    midi_note_to_hz(note2_pitch as u8),
                );
                drain_until_silent(&bbc)?;
                Some(m)
            } else {
                None
            };

            let raw_delay = match legato {
                Some(l) if l.recommended_delay_ms > attack.recommended_delay_ms => {
                    l.recommended_delay_ms
                }
                _ => attack.recommended_delay_ms,
            };
            let neg_delay_ms = raw_delay.clamp(0.0, 480.0);

            eprintln!(
                "[{:<18} | {:<28}] p={} atk_knee={:5.1}ms leg50={:5.1}ms -> -{:.1}ms",
                spec.name,
                title,
                active_pitch,
                attack.attack_knee_ms,
                legato.map_or(0.0, |l| l.pitch_50_ms),
                neg_delay_ms
            );

            measured_artics.push(MeasuredArticulation {
                short_label: compact_artic_label(&title),
                title,
                artic_a_name: a_name,
                is_legato,
                is_short,
                measured_pitch: active_pitch,
                attack,
                legato,
                neg_delay_ms,
                vst3_component_state: comp_bytes,
            });
        }

        results.push(MeasuredInstrument {
            spec,
            articulations: measured_artics,
        });
    }

    Ok((bbc_cid, results))
}
