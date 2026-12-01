//! Fruity Wrapper (`VSTPluginEvent`) binary encoder for VST3 generators and audio effects.

#![forbid(unsafe_code)]

use crate::tlv::{FlFileBuilder, push_chunk};

/// Specification for wrapping a VST3 plugin inside FL Studio's `Fruity Wrapper`.
#[derive(Clone, Debug)]
pub struct Vst3WrapperSpec<'a> {
    /// Display name inside Fruity Wrapper (`id = 54`), e.g. `"BBC Symphony Orchestra (64 Bit)"`.
    pub plugin_name: &'a str,
    /// Vendor string (`id = 56`), e.g. `"Spitfire Audio"`.
    pub vendor: &'a str,
    /// Absolute `.vst3` binary file path (`id = 55`).
    pub dll_path: &'a str,
    /// 16-byte VST3 processor class UID (`FUID` in Windows COM byte order, `id = 52`).
    pub processor_cid: [u8; 16],
    /// `true` for Generator (instrument), `false` for Effect.
    pub is_generator: bool,
    /// Number of stereo audio input buses (`0` for BBCSO, `1` for `BBCSO NegDelay`).
    pub num_inputs: u32,
    /// Number of stereo audio output buses (`1` or `16` for BBCSO, `1` for `BBCSO NegDelay`).
    pub num_outputs: u32,
    /// MIDI Input Port (`-1` = none, `0..=255` = active port).
    pub midi_in_port: i32,
    /// MIDI Output Port (`-1` = none, `0..=255` = active port).
    pub midi_out_port: i32,
    /// Raw bytes produced by `IComponent::getState` (`None` for uninitialized plugin scanner stub).
    pub component_state: Option<&'a [u8]>,
}

/// Builds the 52-byte `WrapperEvent` (`0xd4`) payload for a generator or effect plugin.
pub fn encode_wrapper_header_d4(is_generator: bool, width: u32, height: u32) -> [u8; 52] {
    let mut d4 = [0u8; 52];
    d4[8..12].copy_from_slice(&2u32.to_le_bytes());
    // Flags at offset 16 (u16): `0x0010` = Generator, `0x0040` = ThreadedProcessing
    let flags: u16 = if is_generator { 0x0050 } else { 0x0040 };
    d4[16..18].copy_from_slice(&flags.to_le_bytes());
    d4[44..48].copy_from_slice(&width.to_le_bytes());
    d4[48..52].copy_from_slice(&height.to_le_bytes());
    d4
}

/// Encodes the inner `Fruity Wrapper` (`0xd5` / Patcher `tag=5005`) payload for a VST3 plugin.
pub fn encode_vst3_wrapper_d5(spec: &Vst3WrapperSpec<'_>) -> Vec<u8> {
    let mut out = Vec::with_capacity(
        512 + spec.component_state.map_or(0, |b| b.len() + 128),
    );
    // Fruity Wrapper VST chunk version (`12` in FL Studio 2026)
    out.extend_from_slice(&12u32.to_le_bytes());

    // id = 1: MIDI options (20 bytes: input_port, output_port, pb_range=12, 8 zeros)
    let mut midi_buf = [0u8; 20];
    midi_buf[0..4].copy_from_slice(&spec.midi_in_port.to_le_bytes());
    midi_buf[4..8].copy_from_slice(&spec.midi_out_port.to_le_bytes());
    midi_buf[8..12].copy_from_slice(&12u32.to_le_bytes());
    push_chunk(&mut out, 1, &midi_buf);

    // id = 2: Wrapper VST flags (25 bytes matching FL Studio 2026 saved defaults)
    let flags_buf: [u8; 25] = [
        0x00, 0xa0, 0x00, 0x00, 0x00, 0x19, 0x00, 0x00, 0x00, 0x8c, 0x7d, 0x00, 0xb4, 0x00, 0x00,
        0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    push_chunk(&mut out, 2, &flags_buf);

    // id = 30: IO bus counts (16 bytes: [num_inputs, num_outputs, 0, 0])
    let mut io_buf = [0u8; 16];
    io_buf[0..4].copy_from_slice(&spec.num_inputs.to_le_bytes());
    io_buf[4..8].copy_from_slice(&spec.num_outputs.to_le_bytes());
    push_chunk(&mut out, 30, &io_buf);

    // id = 31: Input bus info (`12` bytes per input, bus 0 active `flags=1`)
    if spec.num_inputs > 0 {
        let mut in_info = vec![0u8; (spec.num_inputs as usize) * 12];
        in_info[4..8].copy_from_slice(&1u32.to_le_bytes());
        push_chunk(&mut out, 31, &in_info);
    }

    // id = 32: Output bus info (`12` bytes per output, bus 0 active `flags=1`)
    if spec.num_outputs > 0 {
        let mut out_info = vec![0u8; (spec.num_outputs as usize) * 12];
        out_info[4..8].copy_from_slice(&1u32.to_le_bytes());
        push_chunk(&mut out, 32, &out_info);
    }

    // id = 50: PluginInfo (`8` = VST3)
    let mut pinfo = [0u8; 16];
    pinfo[0..4].copy_from_slice(&8u32.to_le_bytes());
    push_chunk(&mut out, 50, &pinfo);

    // id = 52: 16-byte VST3 Class GUID
    push_chunk(&mut out, 52, &spec.processor_cid);

    // id = 54: Plugin Name (UTF-8, no trailing NUL)
    push_chunk(&mut out, 54, spec.plugin_name.as_bytes());

    // id = 55: Plugin DLL Path (UTF-8, no trailing NUL)
    push_chunk(&mut out, 55, spec.dll_path.as_bytes());

    // id = 56: Vendor (UTF-8, no trailing NUL)
    push_chunk(&mut out, 56, spec.vendor.as_bytes());

    // id = 53: VST3 Component State container
    if let Some(comp_bytes) = spec.component_state {
        let mut state_container = Vec::with_capacity(96 + comp_bytes.len());
        state_container.extend_from_slice(&1u32.to_le_bytes());
        let mut hdr64 = [0u8; 64];
        hdr64[0..4].copy_from_slice(&1u32.to_le_bytes());
        push_chunk(&mut state_container, 1, &hdr64);
        push_chunk(&mut state_container, 3, comp_bytes);
        push_chunk(&mut out, 53, &state_container);
    }

    out
}

/// Encodes a standalone `.fst` file for FL Studio's Plugin Database (e.g. `BBCSO NegDelay.fst`).
pub fn encode_standalone_vst3_fst(display_title: &str, spec: &Vst3WrapperSpec<'_>) -> Vec<u8> {
    let mut fb = FlFileBuilder::new_plugin_fst();
    fb.push_ascii_nul(199, "26.1.5.5618");
    fb.push_byte(28, 1);
    fb.push_utf16le_nul(201, "Fruity Wrapper");
    let d4 = encode_wrapper_header_d4(spec.is_generator, 500, 360);
    fb.push_data(212, &d4);
    fb.push_utf16le_nul(203, display_title);
    let d5 = encode_vst3_wrapper_d5(spec);
    fb.push_data(213, &d5);
    fb.finish()
}
