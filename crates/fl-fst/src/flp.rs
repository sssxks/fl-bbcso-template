//! FL Studio 2026 `.flp` project template builder based on factory `Empty.flp` skeleton.

#![forbid(unsafe_code)]

use crate::tlv::{FlEvent, FlFileBuilder};

/// Generator channel entry inside an `.flp` project (`Patcher`, `BRSO Articulate`, or `3x Osc` click).
#[derive(Clone, Debug)]
pub struct FlpChannelSpec {
    /// Internal Fruity generator name (`"Patcher"` or `"BRSO Articulate"` or `"Fruit Kick"`).
    pub plugin_internal_name: String,
    /// Display title shown in the Channel Rack.
    pub display_name: String,
    /// BGR24 color (`0x00BBGGRR`).
    pub color_bgr: u32,
    /// 52-byte `WrapperEvent` (`0xd4`).
    pub wrapper_d4: [u8; 52],
    /// Raw plugin state payload (`0xd5`).
    pub plugin_state_d5: Vec<u8>,
    /// Target Mixer Insert (`0` = Master, `1..=125` = Insert 1..125).
    pub mixer_insert: u8,
    /// Channel Rack Filter Group index (`0` = Unsorted, `1..` = custom groups).
    pub filter_group: u8,
}

/// Named & colored Mixer Insert customization inside an `.flp` template.
#[derive(Clone, Debug)]
pub struct FlpMixerInsertSpec {
    /// 1-based Mixer Insert index (`1..=125`).
    pub insert_index: usize,
    /// Display name on the Mixer strip.
    pub name: String,
    /// BGR24 color (`0x00BBGGRR`).
    pub color_bgr: u32,
}

/// Single Piano Roll note inside Pattern 1 (`96 PPQ`: `1 beat = 96 ticks`, `1 bar = 384 ticks`).
#[derive(Clone, Copy, Debug)]
pub struct FlpNoteSpec {
    /// Start position in ticks (`96 PPQ`).
    pub position_ticks: u32,
    /// Duration in ticks (`96 PPQ`).
    pub length_ticks: u32,
    /// 0-based Channel Rack index.
    pub rack_channel: u16,
    /// MIDI note number (`60 = C5` in FL Studio UI / middle C).
    pub key: u16,
    /// 0-based Piano Roll Note Color (`0..15` = Color `1..16` = MIDI Ch `1..16`).
    pub color_index: u8,
    /// MIDI velocity (`1..=127`, `100` = default `~78%`).
    pub velocity: u8,
}

/// Complete specification for assembling an `.flp` orchestral template or verification project.
#[derive(Clone, Debug)]
pub struct FlpProjectSpec {
    /// Project tempo in BPM (e.g. `120.0`).
    pub tempo_bpm: f64,
    /// Custom Channel Rack Filter Group names (`index 1..=N`; `0` is `"Unsorted"`).
    pub filter_groups: Vec<String>,
    /// Ordered Channel Rack generator channels (`0..K`).
    pub channels: Vec<FlpChannelSpec>,
    /// Custom Mixer Insert names & colors.
    pub mixer_inserts: Vec<FlpMixerInsertSpec>,
    /// Optional Pattern 1 notes (used for immediate demo playback or `FL64.exe /R` render verification).
    pub pattern1_notes: Vec<FlpNoteSpec>,
}

/// Parses raw `FLdt` bytes into a vector of [`FlEvent`] records.
pub fn parse_flp_events(raw_file: &[u8]) -> Option<(u16, Vec<FlEvent>)> {
    if raw_file.len() < 22 || &raw_file[0..4] != b"FLhd" {
        return None;
    }
    let hdr_len = u32::from_le_bytes([raw_file[4], raw_file[5], raw_file[6], raw_file[7]]) as usize;
    let ppq = u16::from_le_bytes([raw_file[12], raw_file[13]]);
    let dt_pos = 8 + hdr_len;
    if raw_file.len() < dt_pos + 8 || &raw_file[dt_pos..dt_pos + 4] != b"FLdt" {
        return None;
    }
    let dt_len = u32::from_le_bytes([
        raw_file[dt_pos + 4],
        raw_file[dt_pos + 5],
        raw_file[dt_pos + 6],
        raw_file[dt_pos + 7],
    ]) as usize;
    let mut pos = dt_pos + 8;
    let end = (pos + dt_len).min(raw_file.len());
    let mut out = Vec::with_capacity(1500);

    while pos < end {
        let id = raw_file[pos];
        pos += 1;
        if id < 64 {
            if pos >= end {
                break;
            }
            out.push(FlEvent::Byte(id, raw_file[pos]));
            pos += 1;
        } else if id < 128 {
            if pos + 2 > end {
                break;
            }
            let v = u16::from_le_bytes([raw_file[pos], raw_file[pos + 1]]);
            out.push(FlEvent::Word(id, v));
            pos += 2;
        } else if id < 192 {
            if pos + 4 > end {
                break;
            }
            let v = u32::from_le_bytes([
                raw_file[pos],
                raw_file[pos + 1],
                raw_file[pos + 2],
                raw_file[pos + 3],
            ]);
            out.push(FlEvent::Dword(id, v));
            pos += 4;
        } else {
            let mut len = 0usize;
            let mut shift = 0u32;
            loop {
                if pos >= end {
                    return Some((ppq, out));
                }
                let b = raw_file[pos];
                pos += 1;
                len |= ((b & 0x7f) as usize) << shift;
                if (b & 0x80) == 0 {
                    break;
                }
                shift += 7;
            }
            if pos + len > end {
                break;
            }
            out.push(FlEvent::Data(id, raw_file[pos..pos + len].to_vec()));
            pos += len;
        }
    }

    Some((ppq, out))
}

/// Builds a complete FL Studio 2026 `.flp` binary file by transplanting `spec` into `empty_flp_seed`.
pub fn build_flp_from_empty_seed(empty_flp_seed: &[u8], spec: &FlpProjectSpec) -> Option<Vec<u8>> {
    let (ppq, seed_events) = parse_flp_events(empty_flp_seed)?;

    // Locate first channel (`id == 64`) and first arrangement (`id == 99`) in `Empty.flp`
    let ch0_start = seed_events
        .iter()
        .position(|e| matches!(e, FlEvent::Word(64, _)))?;
    let arr_start = seed_events
        .iter()
        .position(|e| matches!(e, FlEvent::Word(99, _)))?;

    // Extract generic channel parameter tail (`id == 0` at offset +8 inside Sampler channel up to `id == 20` filter group)
    let ch_param_start = seed_events[ch0_start..arr_start]
        .iter()
        .position(|e| matches!(e, FlEvent::Byte(0, 1)))
        .map(|off| ch0_start + off)?;
    // Exclude the trailing `FlEvent::Byte(20, 0)` so we emit our own `mixer_insert` (22) + `filter_group` (20)
    let ch_common_tail = &seed_events[ch_param_start..arr_start - 1];

    let mut fb = FlFileBuilder::new_project_flp(spec.channels.len().max(1) as u16, ppq);

    // 1. Emit Project Header `[0..ch0_start]`, updating Tempo (`156`) and injecting Filter Groups (`231`)
    for ev in &seed_events[..ch0_start] {
        match ev {
            FlEvent::Dword(156, _) => {
                let tempo_milli = (spec.tempo_bpm * 1000.0).round() as u32;
                fb.push_dword(156, tempo_milli);
            }
            FlEvent::Data(231, raw) => {
                // Keep Group 0 (`"Unsorted"`) then append custom orchestral filter groups `1..=N`
                fb.push_data(231, raw);
                for grp in &spec.filter_groups {
                    fb.push_utf16le_nul(231, grp);
                }
            }
            other => emit_event(&mut fb, other),
        }
    }

    // Ensure Automatic PDC (`MixerID.APDC = 29`) is explicitly enabled
    fb.push_byte(29, 1);

    // 2. Emit all Channels (`0..K`)
    for (idx, ch) in spec.channels.iter().enumerate() {
        fb.push_word(64, idx as u16); // FLP_NewChan
        fb.push_byte(21, 2); // Generator plugin channel
        fb.push_utf16le_nul(201, &ch.plugin_internal_name);
        fb.push_data(212, &ch.wrapper_d4);
        fb.push_utf16le_nul(203, &ch.display_name);
        fb.push_dword(155, 0);
        fb.push_dword(128, ch.color_bgr);
        fb.push_byte(41, 0);
        fb.push_data(213, &ch.plugin_state_d5);

        for tail_ev in ch_common_tail {
            emit_event(&mut fb, tail_ev);
        }
        fb.push_byte(22, ch.mixer_insert); // Target Mixer Track (`FXTrack`)
        fb.push_byte(20, ch.filter_group); // Channel Rack Filter Group
    }

    // 3. Optional Pattern 1 (`id=65`, `val=1`) with MIDI Notes (`id=224`)
    if !spec.pattern1_notes.is_empty() {
        fb.push_word(67, 1); // CurrentlySelected pattern = 1
        fb.push_word(65, 1); // New Pattern 1
        fb.push_utf16le_nul(193, "Orchestral Test Pattern");
        let mut notes_buf = Vec::with_capacity(spec.pattern1_notes.len() * 24);
        for n in &spec.pattern1_notes {
            notes_buf.extend_from_slice(&n.position_ticks.to_le_bytes());
            notes_buf.extend_from_slice(&0x4000u16.to_le_bytes()); // standard note flag
            notes_buf.extend_from_slice(&n.rack_channel.to_le_bytes());
            notes_buf.extend_from_slice(&n.length_ticks.to_le_bytes());
            notes_buf.extend_from_slice(&n.key.to_le_bytes());
            notes_buf.extend_from_slice(&0u16.to_le_bytes()); // group = 0
            notes_buf.push(120); // fine_pitch = center
            notes_buf.push(0); // _u1
            notes_buf.push(64); // release = 50%
            notes_buf.push(n.color_index & 0x0f); // Piano Roll Color 0..15!
            notes_buf.push(64); // pan = center
            notes_buf.push(n.velocity.clamp(1, 127));
            notes_buf.push(128); // mod_x
            notes_buf.push(128); // mod_y
        }
        fb.push_data(224, &notes_buf);
    }

    // 4. Emit Arrangements & Mixer Inserts `[arr_start..end]`, injecting custom Mixer Insert names & colors
    let mut current_insert_idx = 0usize;
    for ev in &seed_events[arr_start..] {
        if let FlEvent::Data(236, _) = ev {
            if let Some(m_spec) = spec
                .mixer_inserts
                .iter()
                .find(|m| m.insert_index == current_insert_idx)
            {
                fb.push_utf16le_nul(204, &m_spec.name); // InsertID.Name
                fb.push_dword(149, m_spec.color_bgr); // InsertID.Color
            }
            current_insert_idx += 1;
        }
        emit_event(&mut fb, ev);
    }

    Some(fb.finish())
}

fn emit_event(fb: &mut FlFileBuilder, ev: &FlEvent) {
    match ev {
        FlEvent::Byte(id, v) => fb.push_byte(*id, *v),
        FlEvent::Word(id, v) => fb.push_word(*id, *v),
        FlEvent::Dword(id, v) => fb.push_dword(*id, *v),
        FlEvent::Data(id, b) => fb.push_data(*id, b),
    }
}
