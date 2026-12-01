//! Complete FL Studio `Patcher` (`.fst` and `0xd5` state) procedural node-graph generator.
//!
//! Synthesizes ready-to-load BBCSO orchestral Patcher presets containing:
//! - `From FL Studio` exposing both `Notes` (direct Piano Roll) and `MIDI port X` (from `BRSO Articulate`)
//! - `VFX Color Mapper` splitting direct Piano Roll `Notes` Colors `1..N` onto independent voice lines
//! - `MIDI Out` (`BBCSO CCs`) driven by the `Surface` Control Surface tab (`CC1, CC11, CC21, CC17, CC18, CC19`)
//! - `N` parallel `[BBC Symphony Orchestra]` -> `[BBCSO NegDelay]` audio & compensation chains (`N <= 16`)
//! - 3 dedicated `Control Surface` tabs at the top of Patcher: `Surface` (CCs), `Volume` (trims), `Delay` (ms)

#![forbid(unsafe_code)]

use crate::midi_and_vfx::{
    BBCSO_STANDARD_CC_KNOBS, encode_midi_out_cc_state, encode_vfx_color_mapper_state,
};
use crate::surface::{SurfaceSliderSpec, encode_control_surface_state};
use crate::tlv::{FlFileBuilder, push_chunk, push_utf16_chunk};
use crate::wrapper::{Vst3WrapperSpec, encode_vst3_wrapper_d5, encode_wrapper_header_d4};

/// One parallel instrument or articulation voice branch (`Color 1..=16`) inside a Patcher preset.
#[derive(Clone, Debug)]
pub struct PatcherBranchSpec {
    /// Node & fader label (e.g. `"1: Legato"` or `"1: Violins 1"`).
    pub node_label: String,
    /// Compact fader caption (`<= 11` chars, e.g. `"Legato"` or `"Vln 1"`).
    pub short_caption: String,
    /// Raw `IComponent::setState` bytes for this branch's single-articulation BBCSO instance
    /// (configured with `p_midiChannel = slot_1_based` and `t_midiChannel = slot_1_based`).
    pub bbcso_component_state: Vec<u8>,
    /// Raw 16-byte `IComponent::setState` wire payload for this branch's `BBCSO NegDelay` instance.
    pub neg_delay_component_state: [u8; 16],
    /// Objectively measured negative delay in milliseconds (`0.0..=500.0`), used to initialize and
    /// default-snap the `Delay` Control Surface slider.
    pub neg_delay_ms: f64,
    /// Initial normalized volume (`0.8` = `0.0 dB` unity).
    pub volume_norm: f32,
}

/// Complete specification for generating a BBCSO Patcher preset.
#[derive(Clone, Debug)]
pub struct PatcherPresetSpec<'a> {
    /// Preset title stored in `.fst` (`0xcb`), e.g. `"BBCSO - Violins 1"` or `"BBCSO - Strings Full Legato"`.
    pub title: &'a str,
    /// Channel BGR24 color (`0x80`).
    pub color_bgr: u32,
    /// External MIDI Port (`0..=255`) exposed on `From FL Studio` (paired with `BRSO Articulate`).
    pub external_midi_port: i32,
    /// Absolute path to `BBC Symphony Orchestra (64 Bit).vst3` binary.
    pub bbcso_dll_path: &'a str,
    /// 16-byte VST3 processor CID of `BBC Symphony Orchestra`.
    pub bbcso_cid: [u8; 16],
    /// Absolute path to `BBCSO NegDelay.vst3` binary.
    pub neg_delay_dll_path: &'a str,
    /// 16-byte VST3 processor CID of `BBCSO NegDelay`.
    pub neg_delay_cid: [u8; 16],
    /// Ordered parallel branches (`1..=16`, corresponding to Piano Roll Colors `1..=16`).
    pub branches: Vec<PatcherBranchSpec>,
}

/// Monotonic ID allocator for Patcher internal node and jack identifiers (`>= 1000`).
struct IdGen {
    next: u32,
}

impl IdGen {
    const fn new() -> Self {
        Self { next: 1000 }
    }

    #[inline(always)]
    fn alloc(&mut self) -> u32 {
        let id = self.next;
        self.next += 1;
        id
    }
}

/// Pin descriptor `(domain, pin_idx, jack_id, flags)` emitted as `tag=5009` inside a plugin node.
#[derive(Clone, Copy)]
struct Pin5009 {
    /// `0` = Audio (yellow), `1` = Event/MIDI (green), `2` = Parameter/Controller (red).
    domain: u32,
    /// Pin index (`0x1000_0000 | i` for Control Surface controller outputs).
    index: u32,
    /// Unique jack ID referenced by `tag=1300` cables.
    jack: u32,
    /// `3` = Audio/Event In, `2` = Active Audio/Event Out, `0` = Hidden Out, `11` = Param In, `10` = Param Out.
    flags: u32,
}

impl Pin5009 {
    #[inline(always)]
    const fn is_input(self) -> bool {
        (self.flags & 1) != 0
    }

    fn write_to(self, buf: &mut Vec<u8>) {
        let mut p = [0u8; 28];
        p[0..4].copy_from_slice(&self.domain.to_le_bytes());
        p[4..8].copy_from_slice(&self.index.to_le_bytes());
        p[8..16].copy_from_slice(&(self.jack as u64).to_le_bytes());
        p[16..20].copy_from_slice(&self.flags.to_le_bytes());
        push_chunk(buf, 5009, &p);
    }
}

/// Cable descriptor `(dst_input_jack, src_output_jack, domain)` emitted as `tag=1300`.
#[derive(Clone, Copy)]
struct Cable1300 {
    dst_jack: u32,
    src_jack: u32,
    domain: u32,
}

impl Cable1300 {
    fn write_container(self, out: &mut Vec<u8>) {
        let mut inner = Vec::with_capacity(56);
        let mut p = [0u8; 32];
        p[0..8].copy_from_slice(&(self.dst_jack as u64).to_le_bytes());
        p[8..16].copy_from_slice(&(self.src_jack as u64).to_le_bytes());
        p[16..20].copy_from_slice(&1.0f32.to_le_bytes());
        p[20..24].copy_from_slice(&2u32.to_le_bytes());
        p[24..28].copy_from_slice(&self.domain.to_le_bytes());
        push_chunk(&mut inner, 1300, &p);
        push_chunk(&mut inner, 1301, &[]);
        push_chunk(out, 0, &inner);
    }
}

/// FL Studio Piano Roll default 16-color palette (BGR24) so `Volume` & `Delay` faders visually
/// match the exact Piano Roll note color of each slot!
const PIANO_ROLL_SLOT_BGR: [i32; 16] = [
    0x009ED1A5, 0x009FD3BA, 0x00A1D6D0, 0x00A3CAD8, 0x00A5B8DB, 0x00A8A7DE, 0x00BCA7DE, 0x00D1A7DE,
    0x00DDA7D6, 0x00DBA5C0, 0x00D9A3A9, 0x00D6AFA2, 0x00D4C1A0, 0x00D1D29E, 0x00BDD19E, 0x00A9D19D,
];

/// Encodes the inner `0xd5` binary payload of a complete `Patcher` generator instance.
pub fn encode_patcher_d5(spec: &PatcherPresetSpec<'_>) -> Vec<u8> {
    let n_branches = spec.branches.len().clamp(1, 16);
    let mut ids = IdGen::new();
    let mut plugin_containers: Vec<Vec<u8>> = Vec::with_capacity(5 + n_branches * 2);
    let mut node_coords: Vec<(u32, f32, f32)> = Vec::with_capacity(5 + n_branches * 2);
    let mut cables: Vec<Cable1300> = Vec::with_capacity(32 + n_branches * 6);

    // --- 1. Allocate `From FL Studio` & `To FL Studio` terminal jacks ---
    let notes_in_jack = ids.alloc();
    let midi_port_in_jack = ids.alloc();
    let master_audio_out_jack = ids.alloc();

    // --- 2. Build 3 Control Surface Tabs (`Surface`, `Volume`, `Delay`) ---
    // Tab 0: `Surface` (6 BBCSO MIDI CC sliders)
    let cc_colors: [i32; 6] = [
        0x0078B856, // Dynamics - emerald
        0x00C89246, // Expression - ocean blue
        0x00B8689E, // Vibrato - orchid
        0x005898D0, // Release - amber
        0x006268D4, // Tightness - coral
        0x00B08868, // Reverb - slate
    ];
    let cc_sliders: Vec<SurfaceSliderSpec> = BBCSO_STANDARD_CC_KNOBS
        .iter()
        .enumerate()
        .map(|(i, k)| {
            let norm = (k.initial_value as f32) / 127.0;
            SurfaceSliderSpec {
                param_name: k.long_name.to_string(),
                caption: k.long_name.split(" (").next().unwrap_or(k.short_name).to_string(),
                top_badge: format!("CC {}", k.cc_number),
                value: norm,
                default_value: norm,
                fill_color_bgr: cc_colors[i],
            }
        })
        .collect();
    let (cs_cc_node, cs_cc_out_jacks) =
        build_control_surface_node(&mut ids, "Surface", &cc_sliders);
    plugin_containers.push(cs_cc_node.1);
    node_coords.push((cs_cc_node.0, 140.0, 52.0));

    // Tab 1: `Volume` (N per-slot trim sliders)
    let vol_sliders: Vec<SurfaceSliderSpec> = spec
        .branches
        .iter()
        .take(n_branches)
        .enumerate()
        .map(|(i, br)| SurfaceSliderSpec {
            param_name: format!("Vol - {}", br.node_label),
            caption: br.short_caption.clone(),
            top_badge: format!("#{}", i + 1),
            value: br.volume_norm,
            default_value: 0.8,
            fill_color_bgr: PIANO_ROLL_SLOT_BGR[i],
        })
        .collect();
    let (cs_vol_node, cs_vol_out_jacks) =
        build_control_surface_node(&mut ids, "Volume", &vol_sliders);
    plugin_containers.push(cs_vol_node.1);
    node_coords.push((cs_vol_node.0, 560.0, 52.0));

    // Tab 2: `Delay` (N per-slot objectively calibrated negative-delay sliders)
    let dly_sliders: Vec<SurfaceSliderSpec> = spec
        .branches
        .iter()
        .take(n_branches)
        .enumerate()
        .map(|(i, br)| {
            let norm = ((br.neg_delay_ms / 500.0) as f32).clamp(0.0, 1.0);
            SurfaceSliderSpec {
                param_name: format!("Delay - {}", br.node_label),
                caption: br.short_caption.clone(),
                top_badge: format!("-{:.0}ms", br.neg_delay_ms),
                value: norm,
                default_value: norm,
                fill_color_bgr: PIANO_ROLL_SLOT_BGR[i],
            }
        })
        .collect();
    let (cs_dly_node, cs_dly_out_jacks) =
        build_control_surface_node(&mut ids, "Delay", &dly_sliders);
    plugin_containers.push(cs_dly_node.1);
    node_coords.push((cs_dly_node.0, 740.0, 52.0));

    // --- 3. Build `VFX Color Mapper` node (splits direct Piano Roll `Notes` by Color 1..N) ---
    let vfx_cm_id = ids.alloc();
    let vfx_ev_in = ids.alloc();
    let vfx_param_in = ids.alloc();
    let mut vfx_pins = Vec::with_capacity(18);
    vfx_pins.push(Pin5009 {
        domain: 1,
        index: 0,
        jack: vfx_ev_in,
        flags: 3,
    });
    vfx_pins.push(Pin5009 {
        domain: 2,
        index: 0,
        jack: vfx_param_in,
        flags: 11,
    });
    let mut vfx_voice_outs = [0u32; 16];
    for (c, slot_out) in vfx_voice_outs.iter_mut().enumerate() {
        let j = ids.alloc();
        *slot_out = j;
        vfx_pins.push(Pin5009 {
            domain: 1,
            index: (c + 1) as u32,
            jack: j,
            flags: if c < n_branches { 2 } else { 0 },
        });
    }
    let vfx_state = encode_vfx_color_mapper_state();
    plugin_containers.push(encode_plugin_node(
        2, // Effect/VFX
        vfx_cm_id,
        0,
        "VFX Color Mapper",
        "VFX Color Mapper",
        "Color Router",
        &vfx_state,
        &vfx_pins,
    ));
    let mid_y = 140.0 + (n_branches as f32) * 34.0;
    node_coords.push((vfx_cm_id, 210.0, mid_y - 40.0));

    // Wire `From FL Studio (Notes)` -> `VFX Color Mapper`
    cables.push(Cable1300 {
        dst_jack: vfx_ev_in,
        src_jack: notes_in_jack,
        domain: 1,
    });

    // --- 4. Build `MIDI Out` (`BBCSO CCs`) node driven by `Surface` sliders ---
    let midi_out_id = ids.alloc();
    let mo_ev_in = ids.alloc();
    let mo_ev_out = ids.alloc();
    let mut mo_pins = Vec::with_capacity(8);
    mo_pins.push(Pin5009 {
        domain: 1,
        index: 0,
        jack: mo_ev_in,
        flags: 3,
    });
    for (i, k) in BBCSO_STANDARD_CC_KNOBS.iter().enumerate() {
        let param_jack = ids.alloc();
        mo_pins.push(Pin5009 {
            domain: 2,
            index: (k.knob_index as u32) + 1, // MIDI Out Knob k is Patcher parameter k + 1!
            jack: param_jack,
            flags: 11,
        });
        cables.push(Cable1300 {
            dst_jack: param_jack,
            src_jack: cs_cc_out_jacks[i],
            domain: 2,
        });
    }
    mo_pins.push(Pin5009 {
        domain: 1,
        index: 0,
        jack: mo_ev_out,
        flags: 2,
    });
    let mo_state = encode_midi_out_cc_state(spec.external_midi_port, &BBCSO_STANDARD_CC_KNOBS);
    plugin_containers.push(encode_plugin_node(
        3, // Generator
        midi_out_id,
        0,
        "MIDI Out",
        "MIDI Out",
        "CC Hub",
        &mo_state,
        &mo_pins,
    ));
    node_coords.push((midi_out_id, 210.0, 130.0));

    // --- 5. Build `N` parallel `[BBCSO #k] -> [NegDelay #k] -> To FL Studio` chains ---
    for (i, br) in spec.branches.iter().take(n_branches).enumerate() {
        let row_y = 140.0 + (i as f32) * 68.0;

        // 5a. BBCSO VST3 Generator Node
        let bbc_node_id = ids.alloc();
        let bbc_ev_in = ids.alloc();
        let bbc_audio_out = ids.alloc();
        let bbc_pins = [
            Pin5009 {
                domain: 1,
                index: 0,
                jack: bbc_ev_in,
                flags: 3,
            },
            Pin5009 {
                domain: 0,
                index: 0,
                jack: bbc_audio_out,
                flags: 2,
            },
        ];
        let bbc_w_spec = Vst3WrapperSpec {
            plugin_name: "BBC Symphony Orchestra (64 Bit)",
            vendor: "Spitfire Audio",
            dll_path: spec.bbcso_dll_path,
            processor_cid: spec.bbcso_cid,
            is_generator: true,
            num_inputs: 0,
            num_outputs: 16,
            midi_in_port: -1, // Routed cleanly via Patcher's `From FL Studio -> MIDI port X` cable
            midi_out_port: -1,
            component_state: Some(&br.bbcso_component_state),
        };
        let bbc_d5 = encode_vst3_wrapper_d5(&bbc_w_spec);
        plugin_containers.push(encode_plugin_node(
            3, // Generator
            bbc_node_id,
            0,
            "Fruity Wrapper",
            "Fruity Wrapper",
            &br.node_label,
            &bbc_d5,
            &bbc_pins,
        ));
        node_coords.push((bbc_node_id, 460.0, row_y));

        // Wire 3 event sources into `BBCSO #k`:
        // (1) `VFX Color Mapper` Voice Output `i` (direct Piano Roll Color `i + 1` notes)
        cables.push(Cable1300 {
            dst_jack: bbc_ev_in,
            src_jack: vfx_voice_outs[i],
            domain: 1,
        });
        // (2) `From FL Studio (MIDI port X)` (external `BRSO Articulate` notes on Ch `i + 1` + Piano Roll CC Events!)
        cables.push(Cable1300 {
            dst_jack: bbc_ev_in,
            src_jack: midi_port_in_jack,
            domain: 1,
        });
        // (3) `MIDI Out (CC Hub)` (`Surface` CC sliders)
        cables.push(Cable1300 {
            dst_jack: bbc_ev_in,
            src_jack: mo_ev_out,
            domain: 1,
        });

        // 5b. `BBCSO NegDelay` VST3 Effect Node
        let nd_node_id = ids.alloc();
        let nd_audio_in = ids.alloc();
        let nd_audio_out = ids.alloc();
        let nd_param_delay = ids.alloc();
        let nd_param_vol = ids.alloc();
        let nd_pins = [
            Pin5009 {
                domain: 0,
                index: 0,
                jack: nd_audio_in,
                flags: 3,
            },
            Pin5009 {
                domain: 2,
                index: 0, // Param 0 = Negative Delay
                jack: nd_param_delay,
                flags: 11,
            },
            Pin5009 {
                domain: 2,
                index: 1, // Param 1 = Volume
                jack: nd_param_vol,
                flags: 11,
            },
            Pin5009 {
                domain: 0,
                index: 0,
                jack: nd_audio_out,
                flags: 2,
            },
        ];
        let nd_w_spec = Vst3WrapperSpec {
            plugin_name: "BBCSO NegDelay",
            vendor: "OrchestralToolsRS",
            dll_path: spec.neg_delay_dll_path,
            processor_cid: spec.neg_delay_cid,
            is_generator: false,
            num_inputs: 1,
            num_outputs: 1,
            midi_in_port: -1,
            midi_out_port: -1,
            component_state: Some(&br.neg_delay_component_state),
        };
        let nd_d5 = encode_vst3_wrapper_d5(&nd_w_spec);
        let nd_title = format!("Dly {} (-{:.0}ms)", br.short_caption, br.neg_delay_ms);
        plugin_containers.push(encode_plugin_node(
            2, // Effect
            nd_node_id,
            0,
            "Fruity Wrapper",
            "Fruity Wrapper",
            &nd_title,
            &nd_d5,
            &nd_pins,
        ));
        node_coords.push((nd_node_id, 710.0, row_y));

        // Audio cables: `BBCSO #k` -> `NegDelay #k` -> `To FL Studio`
        cables.push(Cable1300 {
            dst_jack: nd_audio_in,
            src_jack: bbc_audio_out,
            domain: 0,
        });
        cables.push(Cable1300 {
            dst_jack: master_audio_out_jack,
            src_jack: nd_audio_out,
            domain: 0,
        });

        // Parameter cables: `Delay` tab -> `Param 0`, `Volume` tab -> `Param 1`
        cables.push(Cable1300 {
            dst_jack: nd_param_delay,
            src_jack: cs_dly_out_jacks[i],
            domain: 2,
        });
        cables.push(Cable1300 {
            dst_jack: nd_param_vol,
            src_jack: cs_vol_out_jacks[i],
            domain: 2,
        });
    }

    // --- 6. Assemble Complete Patcher `0xd5` Stream ---
    let mut d5 = Vec::with_capacity(16_384 + n_branches * 5000);
    // Patcher stream version = 4
    d5.extend_from_slice(&4u32.to_le_bytes());

    // tag = 1000: 64-byte Patcher header (`next_id` at 0..4, `1` at 8..12)
    let mut hdr1000 = [0u8; 64];
    hdr1000[0..4].copy_from_slice(&ids.alloc().to_le_bytes());
    hdr1000[8..12].copy_from_slice(&1u32.to_le_bytes());
    push_chunk(&mut d5, 1000, &hdr1000);

    // tag = 1002: 44-byte `From FL Studio` / `To FL Studio` canvas positions
    let mut hdr1002 = [0u8; 44];
    hdr1002[0..4].copy_from_slice(&1u32.to_le_bytes()); // Open on first Control Surface tab (`Surface`)!
    hdr1002[17] = 0x0f;
    hdr1002[20..24].copy_from_slice(&44.0f32.to_le_bytes());
    hdr1002[24..28].copy_from_slice(&mid_y.to_le_bytes());
    hdr1002[28..32].copy_from_slice(&940.0f32.to_le_bytes());
    hdr1002[32..36].copy_from_slice(&mid_y.to_le_bytes());
    push_chunk(&mut d5, 1002, &hdr1002);

    // tag = 1003: Surface tab viewport dimensions
    for tab_idx in 0u32..3 {
        let mut t1003 = [0u8; 12];
        t1003[0..4].copy_from_slice(&tab_idx.to_le_bytes());
        t1003[4..8].copy_from_slice(&980u32.to_le_bytes());
        t1003[8..12].copy_from_slice(&360u32.to_le_bytes());
        push_chunk(&mut d5, 1003, &t1003);
    }

    // Plugin Node containers
    for pc in &plugin_containers {
        push_chunk(&mut d5, 0, pc);
    }

    // Terminal Jack containers (`tag = 1400..1402`):
    // (a) `From FL Studio` -> `Notes` (`dir = 1, kind = 7, sub = -256 (-0x100), chan_mask = 255`)
    append_terminal_jack(&mut d5, notes_in_jack, 1, 7, -256, 255, "Notes");
    // (b) `From FL Studio` -> `MIDI port X` (`dir = 1, kind = 5, sub = external_midi_port << 8`)
    append_terminal_jack(
        &mut d5,
        midi_port_in_jack,
        1,
        5,
        spec.external_midi_port << 8,
        0,
        &format!("MIDI port {}", spec.external_midi_port),
    );
    // (c) `To FL Studio` -> `Audio output` (`dir = 0, kind = 6, sub = 2`)
    append_terminal_jack(&mut d5, master_audio_out_jack, 0, 6, 2, 0, "Audio output");

    // Cable containers (`tag = 1300`)
    for c in cables {
        c.write_container(&mut d5);
    }

    // tag = 1500: Patcher window size & map zoom
    let mut t1500 = [0u8; 40];
    t1500[0..4].copy_from_slice(&1.0f32.to_le_bytes());
    t1500[12..16].copy_from_slice(&1040u32.to_le_bytes());
    t1500[16..20].copy_from_slice(&640u32.to_le_bytes());
    push_chunk(&mut d5, 1500, &t1500);

    // Two empty `tag = 0` placeholders before `tag = 1600` coordinates (matching FL factory presets)
    push_chunk(&mut d5, 0, &[]);
    push_chunk(&mut d5, 0, &[]);

    // Node X/Y coordinates on Patcher Map (`tag = 1600`)
    for (nid, x, y) in node_coords {
        let mut inner = Vec::with_capacity(36);
        let mut p = [0u8; 24];
        p[0..8].copy_from_slice(&(nid as u64).to_le_bytes());
        p[8..12].copy_from_slice(&x.to_le_bytes());
        p[12..16].copy_from_slice(&y.to_le_bytes());
        push_chunk(&mut inner, 1600, &p);
        push_chunk(&mut d5, 0, &inner);
    }

    // End marker `tag = 1001`
    push_chunk(&mut d5, 1001, &[]);
    d5
}

/// Encodes a complete standalone `.fst` Patcher preset file.
pub fn encode_patcher_fst(spec: &PatcherPresetSpec<'_>) -> Vec<u8> {
    let mut fb = FlFileBuilder::new_plugin_fst();
    fb.push_ascii_nul(199, "26.1.5.5618");
    fb.push_dword(159, 5618);
    fb.push_byte(28, 1);
    fb.push_byte(37, 1);
    fb.push_utf16le_nul(201, "Patcher");
    let d4 = encode_wrapper_header_d4(true, 1040, 640);
    fb.push_data(212, &d4);
    fb.push_utf16le_nul(203, spec.title);
    fb.push_dword(155, 0);
    fb.push_dword(128, spec.color_bgr);
    let d5 = encode_patcher_d5(spec);
    fb.push_data(213, &d5);
    fb.finish()
}

fn build_control_surface_node(
    ids: &mut IdGen,
    tab_title: &str,
    sliders: &[SurfaceSliderSpec],
) -> ((u32, Vec<u8>), Vec<u32>) {
    let node_id = ids.alloc();
    let mut pins = Vec::with_capacity(1 + sliders.len() * 2);
    let mut out_jacks = Vec::with_capacity(sliders.len());

    // Parameter input pins (allowing external FL automation of the surface sliders!)
    for i in 0..sliders.len() {
        pins.push(Pin5009 {
            domain: 2,
            index: i as u32,
            jack: ids.alloc(),
            flags: 11,
        });
    }
    // Standard Control Surface event output pin
    pins.push(Pin5009 {
        domain: 1,
        index: 0,
        jack: ids.alloc(),
        flags: 2,
    });
    // Controller red-dot output pins (`0x1000_0000 | i`)
    for i in 0..sliders.len() {
        let j = ids.alloc();
        out_jacks.push(j);
        pins.push(Pin5009 {
            domain: 2,
            index: 0x1000_0000 | (i as u32),
            jack: j,
            flags: 10,
        });
    }

    let cs_state = encode_control_surface_state(sliders);
    let bytes = encode_plugin_node(
        2,
        node_id,
        1, // `flags = 1` exposes this Control Surface as a top tab in Patcher!
        "Control Surface",
        "Control Surface",
        tab_title,
        &cs_state,
        &pins,
    );
    ((node_id, bytes), out_jacks)
}

#[allow(clippy::too_many_arguments)]
fn encode_plugin_node(
    plugin_kind: u32,
    node_id: u32,
    surface_tab_flag: u32,
    internal_name: &str,
    scan_name: &str,
    display_title: &str,
    state_5005: &[u8],
    pins: &[Pin5009],
) -> Vec<u8> {
    let num_ins = pins.iter().filter(|p| p.is_input()).count() as u32;
    let num_outs = (pins.len() as u32) - num_ins;

    let mut inner = Vec::with_capacity(256 + state_5005.len() + pins.len() * 40);
    let mut hdr5000 = [0u8; 40];
    hdr5000[0..4].copy_from_slice(&plugin_kind.to_le_bytes());
    hdr5000[4..12].copy_from_slice(&(node_id as u64).to_le_bytes());
    hdr5000[12..16].copy_from_slice(&surface_tab_flag.to_le_bytes());
    hdr5000[16..20].copy_from_slice(&num_ins.to_le_bytes());
    hdr5000[20..24].copy_from_slice(&num_outs.to_le_bytes());
    push_chunk(&mut inner, 5000, &hdr5000);

    push_utf16_chunk(&mut inner, 5004, internal_name);
    push_utf16_chunk(&mut inner, 5008, scan_name);
    push_utf16_chunk(&mut inner, 5010, display_title);
    push_chunk(&mut inner, 5005, state_5005);

    let mut hdr5007 = [0u8; 40];
    hdr5007[0..4].copy_from_slice(&1.0f32.to_le_bytes());
    hdr5007[4..8].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
    hdr5007[16..20].copy_from_slice(&0x7fff_ffffu32.to_le_bytes());
    hdr5007[20..24].copy_from_slice(&60u32.to_le_bytes());
    push_chunk(&mut inner, 5007, &hdr5007);

    for p in pins {
        p.write_to(&mut inner);
    }
    push_chunk(&mut inner, 5001, &[]);
    inner
}

fn append_terminal_jack(
    out: &mut Vec<u8>,
    jack_id: u32,
    dir: u32,
    kind: u32,
    port_or_sub: i32,
    chan_or_flags: u32,
    label: &str,
) {
    let mut inner = Vec::with_capacity(96);
    let mut p = [0u8; 28];
    p[0..8].copy_from_slice(&(jack_id as u64).to_le_bytes());
    p[8..12].copy_from_slice(&dir.to_le_bytes());
    p[12..16].copy_from_slice(&kind.to_le_bytes());
    p[16..20].copy_from_slice(&port_or_sub.to_le_bytes());
    p[20..24].copy_from_slice(&chan_or_flags.to_le_bytes());
    push_chunk(&mut inner, 1400, &p);
    push_utf16_chunk(&mut inner, 1402, label);
    push_chunk(&mut inner, 1401, &[]);
    push_chunk(out, 0, &inner);
}
