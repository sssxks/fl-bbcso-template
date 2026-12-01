//! Exact binary `.fst` preset encoder for **BRSO Articulate** (`ver = 8`, 16 Piano Roll Color
//! custom names + 7 named BBCSO MIDI CC Event Lanes + Omni MIDI Port routing).

#![forbid(unsafe_code)]

use crate::tlv::FlFileBuilder;

/// Icon glyph codes inside BRSO Articulate for visual articulation badges in the Piano Roll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum BrsoIcon {
    /// Blank / generic slot.
    Blank = 55,
    /// Legato slur arc.
    Legato = 4,
    /// Sustained whole/long note.
    Long = 68,
    /// Con sordino / muted sustain.
    Muted = 59,
    /// Staccato / spiccato short dot.
    Short = 29,
    /// Marcato accent wedge.
    Marcato = 28,
    /// Plucked pizzicato.
    Pizzicato = 19,
    /// Tremolo slashes.
    Tremolo = 43,
    /// Trill `tr~`.
    Trill = 25,
    /// Ensemble / instrument section icon.
    Instrument = 14,
}

/// Configuration of one of the 16 Piano Roll Note Colors in BRSO Articulate.
#[derive(Clone, Debug)]
pub struct BrsoColorSlot {
    /// Custom label displayed on this color inside FL Studio's Piano Roll Color Picker & notes!
    pub name: String,
    /// Visual articulation icon in BRSO Articulate.
    pub icon: BrsoIcon,
}

/// Complete specification for a BRSO Articulate `.fst` channel preset paired with a Patcher preset.
#[derive(Clone, Debug)]
pub struct BrsoPresetSpec {
    /// Channel title (e.g. `"BRSO - Violins 1"` or `"BRSO - Strings Full Legato"`).
    pub channel_title: String,
    /// Channel Rack BGR24 tint color.
    pub color_bgr: u32,
    /// MIDI Output Port (`0..=255`) matching the target Patcher's `From FL Studio -> MIDI port`.
    pub midi_port: i32,
    /// Up to 16 named Piano Roll color slots (`Color 1 .. Color 16` -> `MIDI Ch 1 .. 16` in Omni mode).
    pub slots: Vec<BrsoColorSlot>,
}

/// Encodes the raw `0xd5` binary plugin state for `BRSO Articulate` (`ver = 10`, 16 color slots,
/// Omni channel preservation so Color `1..16` maps to MIDI Channel `1..16`, no stray keyswitches,
/// and 7 named BBCSO MIDI CC lanes exposed to FL Studio's Piano Roll Event Editor).
pub fn encode_brso_d5(spec: &BrsoPresetSpec) -> Vec<u8> {
    let mut out = Vec::with_capacity(2500);

    // 1. Header: ver = 10 (`u32`), art_count = 16 (`u16`)
    out.extend_from_slice(&10u32.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());

    // 2. Keyswitch action matrix (`16 * 5 * i32 = 320` bytes in ver=10): all `-1` (no extra KS notes!)
    for _ in 0..(16 * 5) {
        out.extend_from_slice(&(-1i32).to_le_bytes());
    }

    // 3. Articulation icon IDs (`16 * i32 = 64` bytes)
    for i in 0..16 {
        let icon = spec.slots.get(i).map_or(BrsoIcon::Blank, |s| s.icon) as i32;
        out.extend_from_slice(&icon.to_le_bytes());
    }

    // 4. 16 Custom Piano Roll Color Names (`u16_le len + ASCII/Latin1 bytes`)
    for i in 0..16 {
        let label = spec.slots.get(i).map_or("", |s| s.name.as_str());
        let ascii: Vec<u8> = label
            .bytes()
            .map(|b| if b.is_ascii() { b } else { b'?' })
            .take(31)
            .collect();
        out.extend_from_slice(&(ascii.len() as u16).to_le_bytes());
        out.extend_from_slice(&ascii);
    }

    // 4b. Per-articulation channel override (`16 * i32 = 64` zero bytes in ver=10; `0` = follow Omni/Color)
    out.extend_from_slice(&[0u8; 64]);

    // 5. MIDI CC Event Lane section (`cc_ver = 10`, `18` zero bytes, `cc_count = 60`)
    out.extend_from_slice(&10u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 18]);
    out.extend_from_slice(&60u16.to_le_bytes());

    // Define the 7 active BBCSO Core CC controllers in Piano Roll Event Editor:
    // (cc_num, init_val, is_switch, name)
    let active_ccs: [(i32, i32, u32, &str); 7] = [
        (1, 127, 0, "Dynamics (CC1)"),
        (11, 127, 0, "Expression (CC11)"),
        (21, 127, 0, "Vibrato (CC21)"),
        (17, 64, 0, "Release (CC17)"),
        (18, 0, 0, "Tightness (CC18)"),
        (19, 0, 0, "Reverb (CC19)"),
        (64, 0, 1, "Hold Pedal (CC64)"),
    ];

    // 5a. Array 0: Initial CC values (`60 * i32`)
    for i in 0..60 {
        let init_v = active_ccs.get(i).map_or(127, |c| c.1);
        out.extend_from_slice(&init_v.to_le_bytes());
    }

    // 5b. Array 1: MIDI CC numbers (`60 * i32`, `255` = unused)
    for i in 0..60 {
        let cc_num = active_ccs.get(i).map_or(255, |c| c.0);
        out.extend_from_slice(&cc_num.to_le_bytes());
    }

    // 5c. Array 2..5: Switch flags (`60 * u32`), default values (`60 * i32`), enabled (`60 * u32` = 1), extra (`60 * u32` = 0)
    for i in 0..60 {
        let sw = active_ccs.get(i).map_or(0, |c| c.2);
        out.extend_from_slice(&sw.to_le_bytes());
    }
    for i in 0..60 {
        let def_v = active_ccs.get(i).map_or(127, |c| c.1);
        out.extend_from_slice(&def_v.to_le_bytes());
    }
    for _ in 0..60 {
        out.extend_from_slice(&1u32.to_le_bytes());
    }
    for _ in 0..60 {
        out.extend_from_slice(&0u32.to_le_bytes());
    }

    // 5d. 60 CC Event Lane Names (`u16_le len + ASCII`) + 4-byte reserved trailer (`0u32`)
    for i in 0..60 {
        if let Some((_, _, _, name)) = active_ccs.get(i) {
            let b = name.as_bytes();
            out.extend_from_slice(&(b.len() as u16).to_le_bytes());
            out.extend_from_slice(b);
        } else {
            out.extend_from_slice(&0u16.to_le_bytes());
        }
    }
    out.extend_from_slice(&0u32.to_le_bytes());

    // 6. Trailing 17 Key-Value plugin settings (`u16 count = 17`, matching ver=10 binary loader)
    // `channel = 256` (`0x100` = `---` Omni in BRSO) routes Piano Roll Color 1..16 -> MIDI Channel 1..16!
    // `allchannelomni = 1` broadcasts Piano Roll CC Events across all 16 MIDI channels in Omni mode!
    // `preserve = 0` ensures loading the preset automatically applies `port` and `channel = 256`!
    // `ghost = 1` displays custom color/articulation names directly on notes inside the Piano Roll!
    let kvs: [(&str, i32); 17] = [
        ("port", spec.midi_port),
        ("channel", 256),
        ("preserve", 0),
        ("allchannelomni", 1),
        ("page", 0),
        ("paramknob", 0),
        ("minimised", 0),
        ("optimiseautomation", 0),
        ("releasecc17", 0),
        ("changeanyrule", 0),
        ("singleeditor", 1),
        ("overlapping", 0),
        ("ghost", 1),
        ("cctimerfix", 0),
        ("ccuacc", 0),
        ("editing", 0),
        ("midixtend", 0),
    ];
    out.extend_from_slice(&(kvs.len() as u16).to_le_bytes());
    for (k, v) in kvs {
        let kb = k.as_bytes();
        out.extend_from_slice(&(kb.len() as u16).to_le_bytes());
        out.extend_from_slice(kb);
        out.extend_from_slice(&v.to_le_bytes());
    }

    out
}

/// Encodes a complete standalone `.fst` preset for `BRSO Articulate`.
pub fn encode_brso_fst(spec: &BrsoPresetSpec) -> Vec<u8> {
    let mut fb = FlFileBuilder::new_plugin_fst();
    fb.push_ascii_nul(199, "26.1.5.5618");
    fb.push_byte(28, 3);
    fb.push_utf16le_nul(201, "BRSO Articulate");
    let mut d4 = [0u8; 52];
    d4[8..12].copy_from_slice(&2u32.to_le_bytes());
    d4[16..20].copy_from_slice(&0x0000_0151u32.to_le_bytes());
    d4[36..40].copy_from_slice(&373u32.to_le_bytes());
    d4[40..44].copy_from_slice(&4u32.to_le_bytes());
    d4[44..48].copy_from_slice(&240u32.to_le_bytes());
    d4[48..52].copy_from_slice(&237u32.to_le_bytes());
    fb.push_data(212, &d4);
    fb.push_utf16le_nul(203, &spec.channel_title);
    fb.push_dword(155, 0);
    fb.push_dword(128, spec.color_bgr);
    let d5 = encode_brso_d5(spec);
    fb.push_data(213, &d5);
    fb.finish()
}
