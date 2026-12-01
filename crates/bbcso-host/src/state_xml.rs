//! Safe codec and standalone generator for JUCE VST3 `VstW`/`VC2!` state blobs and Spitfire
//! `<SPITFIREAUDIO_AUNTIE>` single-articulation XML states (BBCSO Core v1.5.0).

#![forbid(unsafe_code)]

use std::path::Path;

/// Exact 60-byte `JUCEPrivateData` trailer emitted by BBCSO's JUCE VST3 wrapper (`Bypass = false`).
const JUCE_PRIVATE_TRAILER: [u8; 60] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x4a, 0x55, 0x43, 0x45, 0x50, 0x72, 0x69, 0x76,
    0x61, 0x74, 0x65, 0x44, 0x61, 0x74, 0x61, 0x00, 0x01, 0x01, 0x42, 0x79, 0x70, 0x61, 0x73, 0x73,
    0x00, 0x01, 0x01, 0x03, 0x00, 0x1d, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x4a, 0x55, 0x43,
    0x45, 0x50, 0x72, 0x69, 0x76, 0x61, 0x74, 0x65, 0x44, 0x61, 0x74, 0x61,
];

/// Static `<MIX>` block for BBCSO Core with both orchestral Mix 1 (`m_flmxrl`) and percussion Mix 1 (`m_pmix1`) active.
const CORE_MIX_XML: &str = concat!(
    r#"<MIX>"#,
    r#"<SETTING id="m_mono" value="0.0" micId="1"/><SETTING id="e_mono" value="0" micId="1"/><SETTING id="b_mono" value="0" micId="1"/>"#,
    r#"<SETTING id="m_tree" value="0.0" micId="2"/><SETTING id="e_tree" value="0" micId="2"/><SETTING id="b_tree" value="0" micId="2"/>"#,
    r#"<SETTING id="m_out" value="0.0" micId="3"/><SETTING id="e_out" value="0" micId="3"/><SETTING id="b_out" value="0" micId="3"/>"#,
    r#"<SETTING id="m_amb" value="0.0" micId="4"/><SETTING id="e_amb" value="0" micId="4"/><SETTING id="b_amb" value="0" micId="4"/>"#,
    r#"<SETTING id="m_balcony" value="0.0" micId="5"/><SETTING id="e_balcony" value="0" micId="5"/><SETTING id="b_balcony" value="0" micId="5"/>"#,
    r#"<SETTING id="m_sides" value="0.0" micId="6"/><SETTING id="e_sides" value="0" micId="6"/><SETTING id="b_sides" value="0" micId="6"/>"#,
    r#"<SETTING id="m_atmosf" value="0.0" micId="7"/><SETTING id="e_atmosf" value="0" micId="7"/><SETTING id="b_atmosf" value="0" micId="7"/>"#,
    r#"<SETTING id="m_atmosr" value="0.0" micId="8"/><SETTING id="e_atmosr" value="0" micId="8"/><SETTING id="b_atmosr" value="0" micId="8"/>"#,
    r#"<SETTING id="m_mids" value="0.0" micId="9"/><SETTING id="e_mids" value="0" micId="9"/><SETTING id="b_mids" value="0" micId="9"/>"#,
    r#"<SETTING id="m_stereo" value="0.0" micId="10"/><SETTING id="e_stereo" value="0" micId="10"/><SETTING id="b_stereo" value="0" micId="10"/>"#,
    r#"<SETTING id="m_leader" value="0.0" micId="11"/><SETTING id="e_leader" value="0" micId="11"/><SETTING id="b_leader" value="0" micId="11"/>"#,
    r#"<SETTING id="m_close" value="0.0" micId="12"/><SETTING id="e_close" value="0" micId="12"/><SETTING id="b_close" value="0" micId="12"/>"#,
    r#"<SETTING id="m_clwdpan" value="0.0" micId="13"/><SETTING id="e_clwdpan" value="0" micId="13"/><SETTING id="b_clwdpan" value="0" micId="13"/>"#,
    r#"<SETTING id="m_spllstr" value="0.0" micId="14"/><SETTING id="e_spllstr" value="0" micId="14"/><SETTING id="b_spllstr" value="0" micId="14"/>"#,
    r#"<SETTING id="m_spllwnd" value="0.0" micId="15"/><SETTING id="e_spllwnd" value="0" micId="15"/><SETTING id="b_spllwnd" value="0" micId="15"/>"#,
    r#"<SETTING id="m_spllbr" value="0.0" micId="16"/><SETTING id="e_spllbr" value="0" micId="16"/><SETTING id="b_spllbr" value="0" micId="16"/>"#,
    r#"<SETTING id="m_spllper" value="0.0" micId="17"/><SETTING id="e_spllper" value="0" micId="17"/><SETTING id="b_spllper" value="0" micId="17"/>"#,
    r#"<SETTING id="m_spllfll" value="0.0" micId="18"/><SETTING id="e_spllfll" value="0" micId="18"/><SETTING id="b_spllfll" value="0" micId="18"/>"#,
    r#"<SETTING id="m_flmxrl" value="1.0" micId="19"/><SETTING id="e_flmxrl" value="1" micId="19"/><SETTING id="b_flmxrl" value="0" micId="19"/>"#,
    r#"<SETTING id="m_flmxjj" value="0.0" micId="20"/><SETTING id="e_flmxjj" value="0" micId="20"/><SETTING id="b_flmxjj" value="0" micId="20"/>"#,
    r#"<SETTING id="m_pmix1" value="1.0" micId="21"/><SETTING id="e_pmix1" value="1" micId="21"/><SETTING id="b_pmix1" value="0" micId="21"/>"#,
    r#"<SETTING id="m_pmix2" value="0.0" micId="22"/><SETTING id="e_pmix2" value="0" micId="22"/><SETTING id="b_pmix2" value="0" micId="22"/>"#,
    r#"<SETTING id="m_pham" value="0.0" micId="23"/><SETTING id="e_pham" value="0" micId="23"/><SETTING id="b_pham" value="0" micId="23"/>"#,
    r#"<SETTING id="m_prib" value="0.0" micId="24"/><SETTING id="e_prib" value="0" micId="24"/><SETTING id="b_prib" value="0" micId="24"/>"#,
    r#"<SETTING id="m_pmid" value="0.0" micId="25"/><SETTING id="e_pmid" value="0" micId="25"/><SETTING id="b_pmid" value="0" micId="25"/>"#,
    r#"<SETTING id="m_pfar" value="0.0" micId="26"/><SETTING id="e_pfar" value="0" micId="26"/><SETTING id="b_pfar" value="0" micId="26"/>"#,
    r#"<SETTING id="m_spillall" value="0.0" micId="27"/><SETTING id="e_spillall" value="0" micId="27"/><SETTING id="b_spillall" value="0" micId="27"/>"#,
    r#"</MIX>"#,
);

/// Static `<PARAMETERS>` block preserving BBCSO Core's standard CC mappings:
/// CC1=Dynamics, CC7=Gain, CC10=Pan, CC11=Expression, CC16=PedalVol, CC17=Release,
/// CC18=Tightness, CC19=Reverb, CC20=Variation, CC21=Vibrato.
const CORE_PARAMETERS_XML: &str = concat!(
    r#"<PARAMETERS>"#,
    r#"<PARAM id="g_gain" value="1.0" cc="7" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="g_pan" value="0.5" cc="10" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="g_tune" value="0.0" cc="-1" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="i_reverb" value="0.0" cc="19" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="i_tight" value="0.0" cc="18" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="i_release" value="0.5" cc="17" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="i_expression" value="1.0" cc="11" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="i_dynamics" value="1.0" cc="1" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="i_variation" value="0.0" cc="20" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="i_vibrato" value="1.0" cc="21" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="i_pedvol" value="0.5" cc="16" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="i_direction" value="0.0" cc="-1" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="i_mixsimple" value="0.5" cc="-1" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="s_flip" value="0.0" cc="-1" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="s_width" value="0.5" cc="-1" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="s_pan" value="0.5" cc="-1" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="i_meta[18]" value="0.0" cc="-1" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="m_flmxrl" value="1.0" cc="22" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="m_pmix1" value="1.0" cc="43" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"<PARAM id="m_virt_actual" value="1.0" cc="-1" ccFrom="0.0" ccTo="1.0" ccSkew="1.0" ccFlip="0"/>"#,
    r#"</PARAMETERS>"#,
);

/// Builds the default 172-byte JUCE `VstW` + `CcnK`/`FBCh` (`Sant` v1.5) prefix header.
fn default_sant_prefix_172() -> [u8; 172] {
    let mut p = [0u8; 172];
    p[0..4].copy_from_slice(b"VstW");
    p[4..8].copy_from_slice(&8u32.to_be_bytes());
    p[8..12].copy_from_slice(&1u32.to_be_bytes());
    p[12..16].copy_from_slice(&0u32.to_be_bytes());
    p[16..20].copy_from_slice(b"CcnK");
    // p[20..24] = CcnK BE size (patched in `to_bytes`)
    p[24..28].copy_from_slice(b"FBCh");
    p[28..32].copy_from_slice(&2u32.to_be_bytes());
    p[32..36].copy_from_slice(b"Sant");
    p[36..40].copy_from_slice(&0x0001_0f00u32.to_be_bytes());
    p[40..44].copy_from_slice(&1u32.to_be_bytes());
    // p[44..172] = 128 zero bytes (`future`)
    p
}

/// Parsed or synthesized JUCE VST3 component state (`VstW` + `CcnK`/`FBCh` + `VC2!` XML + trailer).
#[derive(Clone, Debug)]
pub struct JuceVst3State {
    prefix_172: [u8; 172],
    /// UTF-8 XML payload inside `VC2!` (without trailing NUL).
    pub xml: String,
    trailer: Vec<u8>,
}

impl JuceVst3State {
    /// Parses a raw `IComponent::getState` byte slice produced by a JUCE-based VST3 plugin.
    pub fn parse(raw: &[u8]) -> Option<Self> {
        if raw.len() < 185 || &raw[0..4] != b"VstW" || &raw[16..20] != b"CcnK" {
            return None;
        }
        if &raw[176..180] != b"VC2!" {
            return None;
        }
        let xml_nul_len = u32::from_le_bytes([raw[180], raw[181], raw[182], raw[183]]) as usize;
        let xml_start = 184usize;
        let xml_end = xml_start.checked_add(xml_nul_len)?;
        if xml_end > raw.len() {
            return None;
        }
        let xml_slice = &raw[xml_start..xml_end];
        let trimmed = xml_slice.strip_suffix(b"\0").unwrap_or(xml_slice);
        let xml = std::str::from_utf8(trimmed).ok()?.to_string();
        let mut prefix_172 = [0u8; 172];
        prefix_172.copy_from_slice(&raw[0..172]);
        let trailer = raw[xml_end..].to_vec();
        Some(Self {
            prefix_172,
            xml,
            trailer,
        })
    }

    /// Synthesizes a standalone BBCSO Core v1.5.0 single-articulation `IComponent` state directly
    /// without requiring any seed file.
    ///
    /// - `family`: `"Strings"`, `"Woodwinds"`, `"Brass"`, or `"Percussion"`
    /// - `instrument_display`: e.g. `"Violins 1"`, `"Horns a4"`, `"Timpani"`
    /// - `artic_a_name`: e.g. `"b - Violins 1 - Legato"` (derived from `.zmulti` filename)
    /// - `midi_channel`: `0` = Omni (`Any` MIDI channel — ideal when `VFX Color Mapper` routes voices!),
    ///   `1..=16` = lock BBCSO instance to a specific MIDI channel.
    pub fn new_bbcso_single_articulation(
        family: &str,
        instrument_display: &str,
        artic_a_name: &str,
        midi_channel: u8,
    ) -> Self {
        let mut rr_map = String::with_capacity(400);
        for i in 0..128 {
            if i > 0 {
                rr_map.push(' ');
            }
            rr_map.push_str(&i.to_string());
        }

        let xml = format!(
            concat!(
                r#"<?xml version="1.0" encoding="UTF-8"?> "#,
                r#"<SPITFIREAUDIO_AUNTIE>"#,
                r#"<META family="{family}" name="Core - {inst}" productMode="5" version="1.5.0" modified="1"/>"#,
                r#"<UI uisize="1.0" uicollapsed="0"/>"#,
                r#"<ARTICS>"#,
                r#"<SETTING id="p_syncToTempo" value="1"/>"#,
                r#"<SETTING id="p_dynamicsVelocityMode" value="FULL VELOCITY RANGE"/>"#,
                r#"<SETTING id="p_shortRTMode" value="-2.0"/>"#,
                r#"<SETTING id="p_velocityCurve" value="LINEAR VELOCITY"/>"#,
                r#"<SETTING id="p_quantiseMode" value=""/>"#,
                r#"<SETTING id="p_mixerAdvanced" value="1"/>"#,
                r#"<SETTING id="p_mixerGlobal" value="1"/>"#,
                r#"<SETTING id="p_mixerLock" value="0"/>"#,
                r#"<SETTING id="p_mixerPage" value=""/>"#,
                r#"<SETTING id="p_articLock" value="0"/>"#,
                r#"<SETTING id="p_lastSelectedPrimaryArtic" value="0"/>"#,
                r#"<SETTING id="p_midiChannel" value="{ch}"/>"#,
                r#"<SETTING id="p_octave" value="0"/>"#,
                r#"<SETTING id="p_timeStretch" value="Default"/>"#,
                r#"<SETTING id="p_voiceChoke" value="0.0"/>"#,
                r#"<SETTING id="p_loopEnd" value="0.0"/>"#,
                r#"<SETTING id="p_dynamicSmooth" value="0.0"/>"#,
                r#"<ARTIC>"#,
                r#"<SETTING id="a_name" value="{a_name}"/>"#,
                r#"<SETTING id="a_version" value="17104896"/>"#,
                r#"<SETTING id="a_templateIdx" value="0"/>"#,
                r#"<SETTING id="layerIdx" value="0"/>"#,
                r#"<SETTING id="a_voiceLimit" value="-1"/>"#,
                r#"<SETTING id="a_odest" value="REVERB"/>"#,
                r#"<SETTING id="a_active" value="2"/>"#,
                r#"<SETTING id="a_backActive" value="0"/>"#,
                r#"<SETTING id="a_evoOverlay" value="0"/>"#,
                r#"<SETTING id="a_twoHanded" value="0"/>"#,
                r#"<SETTING id="a_overridesToApplyId" value=""/>"#,
                r#"<SETTING id="a_hallTriggerMode" value="-1"/>"#,
                r#"<SETTING id="a_autoMakeUp" value="0"/>"#,
                r#"<SETTING id="t_type" value="1"/>"#,
                r#"<SETTING id="t_enabled" value="1"/>"#,
                r#"<SETTING id="t_latch" value="0"/>"#,
                r#"<SETTING id="t_keyswitch" value="0"/>"#,
                r#"<SETTING id="t_midiChannel" value="{t_ch}"/>"#,
                r#"<SETTING id="t_velFrom" value="1"/>"#,
                r#"<SETTING id="t_velTo" value="127"/>"#,
                r#"<SETTING id="t_cc" value="32"/>"#,
                r#"<SETTING id="t_ccValueFrom" value="0"/>"#,
                r#"<SETTING id="t_ccValueTo" value="127"/>"#,
                r#"<SETTING id="t_speedFrom" value="0.0"/>"#,
                r#"<SETTING id="t_speedTo" value="0.5"/>"#,
                r#"<SETTING id="t_programChange" value="0"/>"#,
                r#"<SETTING id="t_tempoFrom" value="0.0"/>"#,
                r#"<SETTING id="t_tempoTo" value="0.0"/>"#,
                r#"<SETTING id="rr_timeout" value="-1.0"/>"#,
                r#"<SETTING id="rr_useNeighbour" value="0"/>"#,
                r#"<SETTING id="rr_inc" value="1"/>"#,
                r#"<SETTING id="rr_layers" value="1"/>"#,
                r#"<SETTING id="rr_gain" value="1.0"/>"#,
                r#"<SETTING id="rr_start" value="0"/>"#,
                r#"<SETTING id="rr_sync" value="0"/>"#,
                r#"<SETTING id="rr_play" value="1"/>"#,
                r#"<SETTING id="rr_keyswitchFrom" value="-1"/>"#,
                r#"<SETTING id="rr_keyswitchTo" value="-1"/>"#,
                r#"<SETTING id="rr_mode" value="0"/>"#,
                r#"<SETTING id="rr_map" value="{rr_map}"/>"#,
                r#"<RRPATTERNS><RRPATTERN rr_patternKey="-1" rr_patternStart="0" rr_pattern="" rr_patternValidation=""/></RRPATTERNS>"#,
                r#"<SETTING id="r_midiChannel" value="0"/>"#,
                r#"<SETTING id="r_transpose" value="0"/>"#,
                r#"<SETTING id="r_layerTranspose" value="0"/>"#,
                r#"<SETTING id="i_expression" value="1.0"/>"#,
                r#"<SETTING id="i_dynamics" value="1.0"/>"#,
                r#"<SETTING id="i_reverb" value="0.0"/>"#,
                r#"<SETTING id="i_release" value="0.5"/>"#,
                r#"<SETTING id="i_tight" value="0.0"/>"#,
                r#"<SETTING id="i_vibrato" value="1.0"/>"#,
                r#"<SETTING id="i_variation" value="0.0"/>"#,
                r#"<SETTING id="s_pan" value="0.5"/>"#,
                r#"<SETTING id="s_width" value="0.5"/>"#,
                r#"<SETTING id="s_flip" value="0.0"/>"#,
                r#"{mix}"#,
                r#"</ARTIC>"#,
                r#"</ARTICS>"#,
                r#"{params}"#,
                r#"</SPITFIREAUDIO_AUNTIE>"#,
            ),
            family = xml_escape(family),
            inst = xml_escape(instrument_display),
            ch = midi_channel,
            t_ch = midi_channel.max(1),
            a_name = xml_escape(artic_a_name),
            rr_map = rr_map,
            mix = CORE_MIX_XML,
            params = CORE_PARAMETERS_XML,
        );

        Self {
            prefix_172: default_sant_prefix_172(),
            xml,
            trailer: JUCE_PRIVATE_TRAILER.to_vec(),
        }
    }

    /// Synthesizes a silent barrier state (`g_gain = 0.0`, zero `<ARTIC>` slots) used between batch
    /// measurements to guarantee the previous `.zmulti` patch has been completely unloaded on
    /// Spitfire's asynchronous background loader thread before probing the next patch.
    pub fn new_bbcso_empty_barrier() -> Self {
        let muted_params = CORE_PARAMETERS_XML.replace(
            r#"<PARAM id="g_gain" value="1.0""#,
            r#"<PARAM id="g_gain" value="0.0""#,
        );
        let xml = format!(
            concat!(
                r#"<?xml version="1.0" encoding="UTF-8"?> "#,
                r#"<SPITFIREAUDIO_AUNTIE>"#,
                r#"<META family="Strings" name="Core - Unload Barrier" productMode="5" version="1.5.0" modified="1"/>"#,
                r#"<UI uisize="1.0" uicollapsed="0"/>"#,
                r#"<ARTICS><SETTING id="p_midiChannel" value="0"/></ARTICS>"#,
                r#"{params}"#,
                r#"</SPITFIREAUDIO_AUNTIE>"#,
            ),
            params = muted_params,
        );
        Self {
            prefix_172: default_sant_prefix_172(),
            xml,
            trailer: JUCE_PRIVATE_TRAILER.to_vec(),
        }
    }

    /// Encodes this JUCE VST3 component state into raw `IComponent::setState` bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let xml_bytes = self.xml.as_bytes();
        let xml_nul_len = xml_bytes.len() + 1;
        let fbch_chunk_len = 8 + xml_nul_len + self.trailer.len();
        let total_len = 176 + fbch_chunk_len;
        let ccnk_len = total_len - 24;

        let mut out = Vec::with_capacity(total_len);
        out.extend_from_slice(&self.prefix_172);
        // Patch big-endian CcnK length at offset 20..24
        out[20..24].copy_from_slice(&(ccnk_len as u32).to_be_bytes());
        // Write big-endian FBCh chunk length at offset 172..176
        out.extend_from_slice(&(fbch_chunk_len as u32).to_be_bytes());
        // Write VC2! magic + little-endian XML+NUL length
        out.extend_from_slice(b"VC2!");
        out.extend_from_slice(&(xml_nul_len as u32).to_le_bytes());
        out.extend_from_slice(xml_bytes);
        out.push(0);
        out.extend_from_slice(&self.trailer);
        out
    }
}

/// Converts a `.zmulti` file stem (e.g. `"BBCSOC_b___Violins_1___Trill_(Major_2nd)"`) into BBCSO's
/// internal `a_name` attribute (`"b - Violins 1 - Trill (Major 2nd)"`).
pub fn zmulti_path_to_artic_name(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let rest = stem
        .strip_prefix("BBCSOC_")
        .or_else(|| stem.strip_prefix("BBCSO_"))?;
    Some(rest.replace("___", " - ").replace('_', " "))
}

/// Escapes XML attribute special characters.
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
