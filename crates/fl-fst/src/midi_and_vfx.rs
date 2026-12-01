//! Binary state encoders for `VFX Color Mapper` and `MIDI Out` inside FL Studio Patcher.

#![forbid(unsafe_code)]

/// Definition of a single MIDI CC knob on `MIDI Out` (`Page 1`).
#[derive(Clone, Debug)]
pub struct MidiCcKnob {
    /// 0-based knob index (`0..71`; exposed to Patcher parameter pins at `knob_index + 1`).
    pub knob_index: u8,
    /// Standard MIDI CC number (`0..=127`, e.g. `1` = Dynamics, `11` = Expression).
    pub cc_number: u8,
    /// Initial CC value (`0..=127`).
    pub initial_value: i32,
    /// Full parameter label shown in tooltips/menus (ASCII, `<= 24` chars).
    pub long_name: &'static str,
    /// Short knob label shown beneath the knob in `MIDI Out` (`<= 8` chars).
    pub short_name: &'static str,
}

/// Standard 6 orchestral MIDI CC controllers mapped for BBCSO Core on `MIDI Out` Page 1.
pub const BBCSO_STANDARD_CC_KNOBS: [MidiCcKnob; 6] = [
    MidiCcKnob {
        knob_index: 0,
        cc_number: 1,
        initial_value: 127,
        long_name: "Dynamics (CC1)",
        short_name: "Dyn",
    },
    MidiCcKnob {
        knob_index: 1,
        cc_number: 11,
        initial_value: 127,
        long_name: "Expression (CC11)",
        short_name: "Expr",
    },
    MidiCcKnob {
        knob_index: 2,
        cc_number: 21,
        initial_value: 127,
        long_name: "Vibrato (CC21)",
        short_name: "Vib",
    },
    MidiCcKnob {
        knob_index: 3,
        cc_number: 17,
        initial_value: 64,
        long_name: "Release (CC17)",
        short_name: "Rel",
    },
    MidiCcKnob {
        knob_index: 4,
        cc_number: 18,
        initial_value: 0,
        long_name: "Tightness (CC18)",
        short_name: "Tight",
    },
    MidiCcKnob {
        knob_index: 5,
        cc_number: 19,
        initial_value: 25,
        long_name: "Reverb (CC19)",
        short_name: "Rev",
    },
];

/// Encodes `VFX Color Mapper`'s 132-byte `tag=5005` state routing Piano Roll Color `c` (`0..15`)
/// directly to Voice Output `c` (`0..15`) while preserving Color/MIDI Channel `c` (`0..15`).
pub fn encode_vfx_color_mapper_state() -> [u8; 132] {
    let mut out = [0u8; 132];
    // out[0..4] = 0u32
    for c in 0u32..16 {
        let out_pin_off = 4 + (c as usize) * 4;
        let out_col_off = 68 + (c as usize) * 4;
        out[out_pin_off..out_pin_off + 4].copy_from_slice(&c.to_le_bytes());
        out[out_col_off..out_col_off + 4].copy_from_slice(&c.to_le_bytes());
    }
    out
}

/// Encodes `MIDI Out` `tag=5005` state (`version = 2`, matching FL Studio 2026's factory `MIDI Out`
/// presets) configured on `midi_port` (`0..=255`), `channel = 0` (`Ch 1`), with `knobs` mapped to MIDI CCs.
pub fn encode_midi_out_cc_state(midi_port: i32, knobs: &[MidiCcKnob]) -> Vec<u8> {
    let mut out = Vec::with_capacity(512);
    // Header (8 * i32 = 32 bytes):
    // version=2, channel=0 (Ch 1), patch=-1, bank_msb=-1, bank_lsb=-1, port, page=0, send_pan_vol_pitch=0
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&(-1i32).to_le_bytes());
    out.extend_from_slice(&(-1i32).to_le_bytes());
    out.extend_from_slice(&(-1i32).to_le_bytes());
    out.extend_from_slice(&midi_port.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    // 72 knob current values (72 * i32 = 288 bytes)
    let mut vals = [0i32; 72];
    for k in knobs {
        if (k.knob_index as usize) < 72 {
            vals[k.knob_index as usize] = k.initial_value.clamp(0, 127);
        }
    }
    for v in vals {
        out.extend_from_slice(&v.to_le_bytes());
    }

    // Active knob definitions (`0x8000_0000 | cc_num`), terminated by `0xff`
    for k in knobs {
        out.push(k.knob_index);
        let ctrl_spec: u32 = 0x8000_0000 | (k.cc_number as u32);
        out.extend_from_slice(&ctrl_spec.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes()); // channel = default
        out.extend_from_slice(&0i32.to_le_bytes()); // min = 0
        out.extend_from_slice(&127i32.to_le_bytes()); // max = 127
        push_pascal_ascii(&mut out, k.long_name);
        push_pascal_ascii(&mut out, k.short_name);
    }
    out.push(0xff);

    // 8 page titles
    push_pascal_ascii(&mut out, "BBCSO CCs");
    for page in 2..=8 {
        push_pascal_ascii(&mut out, &format!("Page {page}"));
    }

    out
}

fn push_pascal_ascii(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    let len = bytes.len().min(63);
    buf.push(len as u8);
    buf.extend_from_slice(&bytes[..len]);
}
