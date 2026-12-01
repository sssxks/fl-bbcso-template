//! Unified end-to-end BBCSO Core orchestral preset, template, and objective latency generator.

mod ensembles;

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use bbcso_host::catalog::{
    MeasuredArticulation, MeasuredInstrument, Section, measure_filtered_core_catalog,
};
use bbcso_host::state_xml::JuceVst3State;
use fl_fst::brso::{BrsoColorSlot, BrsoIcon, BrsoPresetSpec, encode_brso_d5, encode_brso_fst};
use fl_fst::flp::{
    FlpChannelSpec, FlpMixerInsertSpec, FlpNoteSpec, FlpProjectSpec, build_flp_from_empty_seed,
};
use fl_fst::patcher::{PatcherBranchSpec, PatcherPresetSpec, encode_patcher_d5, encode_patcher_fst};
use fl_fst::wrapper::{
    Vst3WrapperSpec, encode_standalone_vst3_fst, encode_wrapper_header_d4,
};
use neg_delay_vst3::PROCESSOR_CID as NEG_DELAY_TUID;
use neg_delay_vst3::dsp::PluginState as NegDelayState;

use crate::ensembles::ENSEMBLE_GROUPS;

const BBCSO_VST3_PATH: &str = r"C:\Program Files\Common Files\VST3\BBC Symphony Orchestra (64 Bit).vst3\Contents\x86_64-win\BBC Symphony Orchestra (64 Bit).vst3";
const NEG_DELAY_VST3_PATH: &str = r"C:\Program Files\Common Files\VST3\BBCSO NegDelay.vst3\Contents\x86_64-win\BBCSO NegDelay.vst3";
const PATCHES_V15_DIR: &str = r"C:\Users\27773\apps\spitfire\Spitfire Audio - BBC Symphony Orchestra\Patches\v1.5.0";
const USER_FL_DIR: &str = r"C:\Users\27773\Documents\Image-Line\FL Studio";
const EMPTY_FLP_PATH: &str = r"C:\Program Files\Image-Line\FL Studio 2026\Data\Templates\Minimal\Empty\Empty.flp";

struct VerifyTarget {
    brso: BrsoPresetSpec,
    patcher_title: String,
    patcher_d5: Vec<u8>,
    slot_pitches: Vec<(u8, u16)>,
}

fn tuid_to_u8_16(t: [i8; 16]) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (d, &s) in out.iter_mut().zip(t.iter()) {
        *d = s as u8;
    }
    out
}

fn icon_for_artic(title: &str) -> BrsoIcon {
    if title.starts_with("Legato") {
        BrsoIcon::Legato
    } else if title.contains("Pizzicato") {
        BrsoIcon::Pizzicato
    } else if title.contains("Tremolo") || title.contains("Rolls") || title.contains("Bisbig") {
        BrsoIcon::Tremolo
    } else if title.contains("Trill") {
        BrsoIcon::Trill
    } else if title.contains("Marcato") {
        BrsoIcon::Marcato
    } else if title.contains("CS") || title.contains("Muted") {
        BrsoIcon::Muted
    } else if title.starts_with("Short") || title == "Multitongue" || title.contains("Hits") {
        BrsoIcon::Short
    } else {
        BrsoIcon::Long
    }
}

fn section_filter_group(sec: Section) -> u8 {
    match sec {
        Section::Strings => 1,
        Section::Woodwinds => 2,
        Section::Brass => 3,
        Section::Percussion => 4,
    }
}

fn brso_wrapper_d4() -> [u8; 52] {
    let mut d4 = [0u8; 52];
    d4[8..12].copy_from_slice(&2u32.to_le_bytes());
    d4[16..20].copy_from_slice(&0x0000_0151u32.to_le_bytes());
    d4[36..40].copy_from_slice(&373u32.to_le_bytes());
    d4[40..44].copy_from_slice(&4u32.to_le_bytes());
    d4[44..48].copy_from_slice(&240u32.to_le_bytes());
    d4[48..52].copy_from_slice(&237u32.to_le_bytes());
    d4
}

fn build_branch_for_slot(
    slot_idx: usize,
    section: Section,
    inst_name: &str,
    node_label: String,
    short_caption: String,
    artic: &MeasuredArticulation,
) -> PatcherBranchSpec {
    let ch_1based = (slot_idx + 1) as u8;
    let bbc_state = JuceVst3State::new_bbcso_single_articulation(
        section.xml_family(),
        inst_name,
        &artic.artic_a_name,
        ch_1based,
    )
    .to_bytes();
    let nd_wire = NegDelayState::from_ms(artic.neg_delay_ms, 0.8).to_wire();

    PatcherBranchSpec {
        node_label,
        short_caption,
        bbcso_component_state: bbc_state,
        neg_delay_component_state: nd_wire,
        neg_delay_ms: artic.neg_delay_ms,
        volume_norm: 0.8,
    }
}

fn register_neg_delay_plugin_db(user_fl: &Path, neg_cid: [u8; 16]) -> std::io::Result<()> {
    let default_wire = NegDelayState::default().to_wire();
    let spec = Vst3WrapperSpec {
        plugin_name: "BBCSO NegDelay",
        vendor: "OrchestralToolsRS",
        dll_path: NEG_DELAY_VST3_PATH,
        processor_cid: neg_cid,
        is_generator: false,
        num_inputs: 1,
        num_outputs: 1,
        midi_in_port: -1,
        midi_out_port: -1,
        component_state: Some(&default_wire),
    };
    let fst_bytes = encode_standalone_vst3_fst("BBCSO NegDelay", &spec);
    for rel in [
        r"Presets\Plugin database\Installed\Effects\VST3",
        r"Presets\Plugin database\Effects\Delay reverb",
        r"Presets\Plugin database\Effects",
    ] {
        let dir = user_fl.join(rel);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("BBCSO NegDelay.fst"), &fst_bytes)?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let quick_verify = std::env::args().any(|a| a == "--quick-verify");
    let neg_cid = tuid_to_u8_16(NEG_DELAY_TUID);
    let user_fl = Path::new(USER_FL_DIR);

    // 1. Register `BBCSO NegDelay.fst` into FL Studio's Plugin Database
    register_neg_delay_plugin_db(user_fl, neg_cid)?;
    eprintln!("[1/5] Registered BBCSO NegDelay.fst in FL Studio Plugin Database.");

    // 2. Measure BBCSO Core instruments objectively via headless VST3!
    let filter = if quick_verify {
        eprintln!("[2/5] Quick-verify mode: measuring Strings Short Spiccato...");
        Some("Short Spiccato")
    } else {
        eprintln!(
            "[2/5] Running objective VST3 acoustic & legato-transition measurements across BBCSO Core..."
        );
        None
    };
    let (bbc_cid, catalog) = measure_filtered_core_catalog(
        Path::new(BBCSO_VST3_PATH),
        Path::new(PATCHES_V15_DIR),
        filter,
    )?;
    let total_artics: usize = catalog.iter().map(|i| i.articulations.len()).sum();
    eprintln!(
        "[2/5] Completed objective measurement of {} instruments ({} articulations).",
        catalog.len(),
        total_artics
    );

    if quick_verify {
        let empty_seed = fs::read(EMPTY_FLP_PATH)?;
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        if let Some(grp) = ENSEMBLE_GROUPS
            .iter()
            .find(|g| g.title == "Strings Group - Short Spiccato")
        {
            let mut branches = Vec::new();
            let mut brso_slots = Vec::new();
            let mut slot_pitches = Vec::new();
            for (slot_i, mem) in grp.members.iter().enumerate() {
                if let Some(inst) = catalog.iter().find(|i| i.spec.name == mem.instrument_name)
                    && let Some(art) = inst.articulations.first()
                {
                    branches.push(build_branch_for_slot(
                        slot_i,
                        inst.spec.section,
                        inst.spec.name,
                        format!("{}: {}", slot_i + 1, inst.spec.name),
                        inst.spec.short_name.to_string(),
                        art,
                    ));
                    brso_slots.push(BrsoColorSlot {
                        name: inst.spec.name.to_string(),
                        icon: BrsoIcon::Instrument,
                    });
                    slot_pitches.push((slot_i as u8, art.measured_pitch as u16));
                }
            }
            let patcher_title = format!("BBCSO - {}", grp.title);
            let brso_title = format!("BRSO - {}", grp.title);
            let p_spec = PatcherPresetSpec {
                title: &patcher_title,
                color_bgr: grp.section.fl_color_bgr(),
                external_midi_port: grp.midi_port,
                bbcso_dll_path: BBCSO_VST3_PATH,
                bbcso_cid: bbc_cid,
                neg_delay_dll_path: NEG_DELAY_VST3_PATH,
                neg_delay_cid: neg_cid,
                branches,
            };
            let b_spec = BrsoPresetSpec {
                channel_title: brso_title,
                color_bgr: grp.section.fl_color_bgr(),
                midi_port: grp.midi_port,
                slots: brso_slots,
            };
            let p_d5 = encode_patcher_d5(&p_spec);
            let verify_flp_path = repo_root.join("target").join("verify_grid_alignment.flp");
            write_verification_flp(
                &empty_seed,
                &verify_flp_path,
                &b_spec,
                &patcher_title,
                &p_d5,
                &slot_pitches,
            )?;
            eprintln!(
                "[quick-verify] Wrote {}",
                verify_flp_path.display()
            );
        }
        return Ok(());
    }

    // Output directories inside User FL Studio Presets
    let patcher_base = user_fl.join(r"Presets\Plugin presets\Generators\Patcher\BBCSO Orchestral");
    let brso_base =
        user_fl.join(r"Presets\Plugin presets\Generators\BRSO Articulate\BBCSO Orchestral");

    // 3. Generate Type 1 Presets: Single Instrument, 1 Color = 1 Articulation (Ports 10..56)
    let mut next_single_port = 10i32;
    let mut single_preset_count = 0usize;
    let mut strings_template_pairs: Vec<(BrsoPresetSpec, String, Section, Vec<u8>)> = Vec::new();

    for inst in &catalog {
        let chunks: Vec<&[MeasuredArticulation]> = inst.articulations.chunks(16).collect();
        for (chunk_idx, slice) in chunks.iter().enumerate() {
            let port = next_single_port;
            next_single_port += 1;

            let suffix = if chunk_idx == 0 {
                ""
            } else {
                " (Ext CS-FX)"
            };
            let patcher_title = format!("BBCSO - {}{}", inst.spec.name, suffix);
            let brso_title = format!("BRSO - {}{}", inst.spec.name, suffix);

            let branches: Vec<PatcherBranchSpec> = slice
                .iter()
                .enumerate()
                .map(|(slot_i, art)| {
                    build_branch_for_slot(
                        slot_i,
                        inst.spec.section,
                        inst.spec.name,
                        format!("{}: {}", slot_i + 1, art.title),
                        art.short_label.clone(),
                        art,
                    )
                })
                .collect();

            let brso_slots: Vec<BrsoColorSlot> = slice
                .iter()
                .map(|art| BrsoColorSlot {
                    name: art.title.clone(),
                    icon: icon_for_artic(&art.title),
                })
                .collect();

            let p_spec = PatcherPresetSpec {
                title: &patcher_title,
                color_bgr: inst.spec.section.fl_color_bgr(),
                external_midi_port: port,
                bbcso_dll_path: BBCSO_VST3_PATH,
                bbcso_cid: bbc_cid,
                neg_delay_dll_path: NEG_DELAY_VST3_PATH,
                neg_delay_cid: neg_cid,
                branches,
            };
            let b_spec = BrsoPresetSpec {
                channel_title: brso_title.clone(),
                color_bgr: inst.spec.section.fl_color_bgr(),
                midi_port: port,
                slots: brso_slots,
            };

            let sub_folder = Path::new("01 Single Instruments (Color = Articulation)")
                .join(inst.spec.section.folder_name());
            let p_dir = patcher_base.join(&sub_folder);
            let b_dir = brso_base.join(&sub_folder);
            fs::create_dir_all(&p_dir)?;
            fs::create_dir_all(&b_dir)?;

            let p_fst = encode_patcher_fst(&p_spec);
            let b_fst = encode_brso_fst(&b_spec);
            fs::write(p_dir.join(format!("{patcher_title}.fst")), &p_fst)?;
            fs::write(b_dir.join(format!("{brso_title}.fst")), &b_fst)?;
            single_preset_count += 1;

            if inst.spec.section == Section::Strings && chunk_idx == 0 {
                let p_d5 = encode_patcher_d5(&p_spec);
                strings_template_pairs.push((b_spec, patcher_title, inst.spec.section, p_d5));
            }
        }
    }
    eprintln!(
        "[3/5] Generated {} Type-1 (Single Instrument, Color=Articulation) Patcher + BRSO preset pairs.",
        single_preset_count
    );

    // 4. Generate Type 2 Presets: Ensemble Group, 1 Color = 1 Instrument (Ports 60..91)
    let mut group_preset_count = 0usize;
    let mut sketch_template_pairs: Vec<(BrsoPresetSpec, String, Section, Vec<u8>)> = Vec::new();
    let mut verify_pair: Option<VerifyTarget> = None;

    for grp in ENSEMBLE_GROUPS {
        let mut branches = Vec::with_capacity(grp.members.len());
        let mut brso_slots = Vec::with_capacity(grp.members.len());
        let mut verify_notes_info = Vec::new();

        for (slot_i, mem) in grp.members.iter().enumerate() {
            let Some(inst) = catalog.iter().find(|i| i.spec.name == mem.instrument_name) else {
                continue;
            };
            let chosen = mem
                .artic_candidates
                .iter()
                .find_map(|cand| inst.articulations.iter().find(|a| a.title == *cand))
                .or_else(|| inst.articulations.first());
            let Some(art) = chosen else {
                continue;
            };

            let display_member = if grp.title.contains("Timpani & Drums") && inst.spec.name == "Untuned Percussion" {
                art.title.clone()
            } else if grp.title.contains("Timpani & Drums") {
                format!("Timp {}", art.short_label)
            } else {
                inst.spec.name.to_string()
            };
            let short_cap = if grp.title.contains("Timpani & Drums") && inst.spec.name == "Untuned Percussion" {
                art.short_label.clone()
            } else if grp.title.contains("Timpani & Drums") {
                format!("Timp {}", art.short_label)
            } else {
                inst.spec.short_name.to_string()
            };

            branches.push(build_branch_for_slot(
                slot_i,
                inst.spec.section,
                inst.spec.name,
                format!("{}: {}", slot_i + 1, display_member),
                short_cap,
                art,
            ));
            brso_slots.push(BrsoColorSlot {
                name: display_member,
                icon: BrsoIcon::Instrument,
            });
            verify_notes_info.push((slot_i as u8, art.measured_pitch as u16));
        }

        if branches.is_empty() {
            continue;
        }

        let patcher_title = format!("BBCSO - {}", grp.title);
        let brso_title = format!("BRSO - {}", grp.title);
        let p_spec = PatcherPresetSpec {
            title: &patcher_title,
            color_bgr: grp.section.fl_color_bgr(),
            external_midi_port: grp.midi_port,
            bbcso_dll_path: BBCSO_VST3_PATH,
            bbcso_cid: bbc_cid,
            neg_delay_dll_path: NEG_DELAY_VST3_PATH,
            neg_delay_cid: neg_cid,
            branches,
        };
        let b_spec = BrsoPresetSpec {
            channel_title: brso_title.clone(),
            color_bgr: grp.section.fl_color_bgr(),
            midi_port: grp.midi_port,
            slots: brso_slots,
        };

        let sub_folder =
            Path::new("02 Ensemble Groups (Color = Instrument)").join(grp.section.folder_name());
        let p_dir = patcher_base.join(&sub_folder);
        let b_dir = brso_base.join(&sub_folder);
        fs::create_dir_all(&p_dir)?;
        fs::create_dir_all(&b_dir)?;

        let p_fst = encode_patcher_fst(&p_spec);
        let b_fst = encode_brso_fst(&b_spec);
        fs::write(p_dir.join(format!("{patcher_title}.fst")), &p_fst)?;
        fs::write(b_dir.join(format!("{brso_title}.fst")), &b_fst)?;
        group_preset_count += 1;

        let p_d5 = encode_patcher_d5(&p_spec);
        if grp.title == "Strings Group - Short Spiccato" {
            verify_pair = Some(VerifyTarget {
                brso: b_spec.clone(),
                patcher_title: patcher_title.clone(),
                patcher_d5: p_d5.clone(),
                slot_pitches: verify_notes_info,
            });
        }
        if grp.include_in_sketch_template {
            sketch_template_pairs.push((b_spec, patcher_title, grp.section, p_d5));
        }
    }
    eprintln!(
        "[4/5] Generated {} Type-2 (Ensemble Group, Color=Instrument) Patcher + BRSO preset pairs.",
        group_preset_count
    );

    // 5. Generate FL Studio 2026 `.flp` Orchestral Templates + Verification `.flp` + Markdown Report!
    let empty_seed = fs::read(EMPTY_FLP_PATH)?;
    let templates_root = user_fl.join(r"Projects\Templates\BBCSO Orchestral");

    // 5a. `BBCSO Ensemble Sketch Template.flp`
    write_orchestral_template_flp(
        &empty_seed,
        &templates_root.join("BBCSO Ensemble Sketch"),
        "BBCSO Ensemble Sketch.flp",
        "Ensemble group orchestral template (Color = Instrument) with objective latency compensation.",
        &sketch_template_pairs,
    )?;

    // 5b. `BBCSO Strings Multi-Articulation Template.flp`
    write_orchestral_template_flp(
        &empty_seed,
        &templates_root.join("BBCSO Strings Multi-Artic"),
        "BBCSO Strings Multi-Artic.flp",
        "Strings 5-section single-instrument template (Color = Articulation) with per-technique negative delay.",
        &strings_template_pairs,
    )?;

    // 5c. Generate `verify_grid_alignment.flp` in workspace `target/` for automated `FL64.exe /R` render test!
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    if let Some(vt) = verify_pair {
        let verify_flp_path = repo_root.join("target").join("verify_grid_alignment.flp");
        write_verification_flp(
            &empty_seed,
            &verify_flp_path,
            &vt.brso,
            &vt.patcher_title,
            &vt.patcher_d5,
            &vt.slot_pitches,
        )?;
        eprintln!("[5/5] Wrote FL Studio CLI verification project: {}", verify_flp_path.display());
    }

    // 5d. Write complete Markdown objective latency table into repo `docs/LATENCY_REPORT.md`
    let docs_dir = repo_root.join("docs");
    fs::create_dir_all(&docs_dir)?;
    let report_md = render_latency_markdown(&catalog, single_preset_count, group_preset_count);
    let report_path = docs_dir.join("LATENCY_REPORT.md");
    fs::write(&report_path, report_md)?;
    eprintln!("[5/5] Wrote full objective latency report: {}", report_path.display());

    Ok(())
}

fn write_orchestral_template_flp(
    empty_seed: &[u8],
    folder: &Path,
    flp_filename: &str,
    description: &str,
    pairs: &[(BrsoPresetSpec, String, Section, Vec<u8>)],
) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(folder)?;
    let mut channels = Vec::with_capacity(pairs.len() * 2);
    let mut mixer_inserts = Vec::with_capacity(pairs.len());

    for (idx, (b_spec, p_title, sec, p_d5)) in pairs.iter().enumerate() {
        let insert_num = (idx + 1) as u8;
        let fg = section_filter_group(*sec);

        // Channel 2*idx: BRSO Articulate (Piano Roll input channel with 16 custom color names + CC lanes)
        channels.push(FlpChannelSpec {
            plugin_internal_name: "BRSO Articulate".to_string(),
            display_name: b_spec.channel_title.clone(),
            color_bgr: b_spec.color_bgr,
            wrapper_d4: brso_wrapper_d4(),
            plugin_state_d5: encode_brso_d5(b_spec),
            mixer_insert: 0,
            filter_group: fg,
        });

        // Channel 2*idx + 1: Patcher (Audio engine + BBCSO instances + NegDelay compensation)
        channels.push(FlpChannelSpec {
            plugin_internal_name: "Patcher".to_string(),
            display_name: p_title.clone(),
            color_bgr: b_spec.color_bgr,
            wrapper_d4: encode_wrapper_header_d4(true, 1040, 640),
            plugin_state_d5: p_d5.clone(),
            mixer_insert: insert_num,
            filter_group: fg,
        });

        mixer_inserts.push(FlpMixerInsertSpec {
            insert_index: insert_num as usize,
            name: p_title.trim_start_matches("BBCSO - ").to_string(),
            color_bgr: b_spec.color_bgr,
        });
    }

    let proj = FlpProjectSpec {
        tempo_bpm: 120.0,
        filter_groups: vec![
            "01 Strings".to_string(),
            "02 Woodwinds".to_string(),
            "03 Brass".to_string(),
            "04 Percussion".to_string(),
        ],
        channels,
        mixer_inserts,
        pattern1_notes: Vec::new(),
    };
    let flp_bytes =
        build_flp_from_empty_seed(empty_seed, &proj).ok_or("failed to build template .flp")?;
    fs::write(folder.join(flp_filename), flp_bytes)?;

    // FL Studio `.nfo` file so FL's "New from template" menu shows a clean description!
    let nfo = format!("Description={description}\r\nMenuIndex=-100\r\n");
    fs::write(
        folder.join(flp_filename.replace(".flp", ".nfo")),
        nfo.as_bytes(),
    )?;
    Ok(())
}

fn write_verification_flp(
    empty_seed: &[u8],
    out_path: &Path,
    brso_spec: &BrsoPresetSpec,
    patcher_title: &str,
    patcher_d5: &[u8],
    slot_pitches: &[(u8, u16)],
) -> Result<(), Box<dyn std::error::Error>> {
    // Channel 0: Instantaneous `Fruit Kick` click reference on Beat 2 (tick 96) & Beat 4 (tick 288)
    // Channel 1: BRSO Articulate (Port 65)
    // Channel 2: Patcher `Strings Group - Short Spiccato` playing Violins 1 (Color 1) on Beat 1 (tick 0) & Beat 2 (tick 96)
    //            and Celli (Color 4) on Beat 3 (tick 192) & Beat 4 (tick 288)!
    // Note: Because Beat 1 (tick 0 = 0.000s) only has `500ms` of PDC lookahead when transport starts at 0.0s,
    // Beat 2 (`t = 0.500s`), Beat 3 (`t = 1.000s`), and Beat 4 (`t = 1.500s`) have full negative-delay lookahead!
    let mut kick_d5 = [0u8; 28];
    kick_d5[4..8].copy_from_slice(&12000i32.to_le_bytes()); // sharp high click
    kick_d5[8..12].copy_from_slice(&2000i32.to_le_bytes());
    kick_d5[12..16].copy_from_slice(&8i32.to_le_bytes()); // ultra-short 5ms decay
    kick_d5[16..20].copy_from_slice(&8i32.to_le_bytes());
    kick_d5[20..24].copy_from_slice(&64u32.to_le_bytes());

    let channels = vec![
        FlpChannelSpec {
            plugin_internal_name: "Fruit Kick".to_string(),
            display_name: "Grid Click Ref".to_string(),
            color_bgr: 0x0040_C040,
            wrapper_d4: encode_wrapper_header_d4(true, 300, 200),
            plugin_state_d5: kick_d5.to_vec(),
            mixer_insert: 1,
            filter_group: 0,
        },
        FlpChannelSpec {
            plugin_internal_name: "BRSO Articulate".to_string(),
            display_name: brso_spec.channel_title.clone(),
            color_bgr: brso_spec.color_bgr,
            wrapper_d4: brso_wrapper_d4(),
            plugin_state_d5: encode_brso_d5(brso_spec),
            mixer_insert: 0,
            filter_group: 0,
        },
        FlpChannelSpec {
            plugin_internal_name: "Patcher".to_string(),
            display_name: patcher_title.to_string(),
            color_bgr: brso_spec.color_bgr,
            wrapper_d4: encode_wrapper_header_d4(true, 1040, 640),
            plugin_state_d5: patcher_d5.to_vec(),
            mixer_insert: 2,
            filter_group: 0,
        },
    ];

    let v1_pitch = slot_pitches.first().map_or(69, |x| x.1);
    let vc_pitch = slot_pitches.get(3).map_or(48, |x| x.1);

    // At 120 BPM, 96 PPQ (1 bar = 384 ticks = 2.000s, giving 2s spacing so hall reverb tails decay cleanly!):
    // t = 1.000s (tick 192)  -> Click Reference #1 (`Fruit Kick`)
    // t = 3.000s (tick 576)  -> BRSO Color 1 (`Violins 1 Spiccato`, MIDI Ch 1 -> Port 65 -> Patcher!)
    // t = 5.000s (tick 960)  -> BRSO Color 4 (`Celli Spiccato`, MIDI Ch 4 -> Port 65 -> Patcher!)
    // t = 7.000s (tick 1344) -> Direct Patcher Piano Roll Color 3 (`Violas Spiccato` via VFX Color Mapper!)
    // t = 9.000s (tick 1728) -> Click Reference #2 (`Fruit Kick`)
    let notes = vec![
        FlpNoteSpec {
            position_ticks: 192, // t = 1.000s: Click Reference #1
            length_ticks: 24,
            rack_channel: 0,
            key: 60,
            color_index: 0,
            velocity: 100,
        },
        FlpNoteSpec {
            position_ticks: 576, // t = 3.000s: BRSO -> Port -> Patcher Color 1 (Violins 1)
            length_ticks: 48,
            rack_channel: 1,
            key: v1_pitch,
            color_index: 0,
            velocity: 100,
        },
        FlpNoteSpec {
            position_ticks: 960, // t = 5.000s: BRSO -> Port -> Patcher Color 4 (Celli)
            length_ticks: 48,
            rack_channel: 1,
            key: vc_pitch,
            color_index: 3,
            velocity: 100,
        },
        FlpNoteSpec {
            position_ticks: 1344, // t = 7.000s: Direct Patcher Piano Roll Color 3 (Violas)
            length_ticks: 48,
            rack_channel: 2,
            key: 60,
            color_index: 2,
            velocity: 100,
        },
        FlpNoteSpec {
            position_ticks: 1728, // t = 9.000s: Click Reference #2
            length_ticks: 24,
            rack_channel: 0,
            key: 60,
            color_index: 0,
            velocity: 80,
        },
    ];

    let proj = FlpProjectSpec {
        tempo_bpm: 120.0,
        filter_groups: Vec::new(),
        channels,
        mixer_inserts: Vec::new(),
        pattern1_notes: notes,
    };
    let bytes =
        build_flp_from_empty_seed(empty_seed, &proj).ok_or("failed to build verify .flp")?;
    fs::write(out_path, bytes)?;
    Ok(())
}

fn render_latency_markdown(
    catalog: &[MeasuredInstrument],
    single_count: usize,
    group_count: usize,
) -> String {
    let mut md = String::with_capacity(32_768);
    let _ = writeln!(md, "# BBCSO Core v1.5.0 客观声学延迟测量报告 (48 kHz Offline VST3)");
    let _ = writeln!(md);
    let _ = writeln!(
        md,
        "- **单乐器多技法预设对 (`Patcher` + `BRSO`)**: `{single_count}` 套（覆盖全部 32 件 Core 乐器及扩展技法）"
    );
    let _ = writeln!(
        md,
        "- **乐器组同技法预设对 (`Patcher` + `BRSO`)**: `{group_count}` 套"
    );
    let _ = writeln!(
        md,
        "- **测量方法**: 离线 48 kHz 宿主直接驱动 `BBC Symphony Orchestra (64 Bit).vst3`（Core `Mix 1` 麦克风，含 AIR Lyndhurst Hall 空间传播延迟）："
    );
    let _ = writeln!(
        md,
        "  - **短音/打击技法**: 3 ms 零相位 RMS 包络，提取 `-30 dB` 物理起音点 (`Onset`)、最大包络斜率点 (`Max Slope`)、瞬态节拍膝点 (`Attack Knee`, 75% 首峰) 与首峰 (`Peak`)。"
    );
    let _ = writeln!(
        md,
        "  - **持续长音技法**: 8 ms 零相位 RMS 包络，追踪起弓/起吹最大斜率至包络斜率收敛肩膀点，取 `72%` 节拍感知膝点。"
    );
    let _ = writeln!(
        md,
        "  - **连奏 (`Legato`) 技法**: 双音重叠触发（Note 1 持续 900 ms 后以 20 ms 重叠触发小三度连奏 Note 2），基于前音稳态泄漏校准与 56 ms 对称 Hann 窗 4 次谐波加权双路 Goertzel 能量比，精确捕捉目标音高能量超越前音大厅尾音的交叉时刻 (`Legato Pitch 50%`)。"
    );
    let _ = writeln!(md);

    for sec in [
        Section::Strings,
        Section::Woodwinds,
        Section::Brass,
        Section::Percussion,
    ] {
        let _ = writeln!(md, "## {}", sec.folder_name());
        let _ = writeln!(md);
        for inst in catalog.iter().filter(|i| i.spec.section == sec) {
            let _ = writeln!(md, "### {} (`{}`)", inst.spec.name, inst.spec.short_name);
            let _ = writeln!(md);
            let _ = writeln!(
                md,
                "| 颜色槽 | 技法 (`Articulation`) | 测试音高 | 物理起音 (ms) | 最大斜率 (ms) | 攻击膝点 (ms) | 连奏过渡 (ms) | 设定负延迟 (ms) |"
            );
            let _ = writeln!(
                md,
                "| :---: | :--- | :---: | :---: | :---: | :---: | :---: | :---: |"
            );
            for (idx, a) in inst.articulations.iter().enumerate() {
                let slot_str = if idx < 16 {
                    format!("C{}", idx + 1)
                } else {
                    format!("Ext C{}", idx - 15)
                };
                let leg_str = match a.legato {
                    Some(l) if l.recommended_delay_ms > 0.0 => {
                        format!("{:.1}", l.recommended_delay_ms)
                    }
                    _ => "—".to_string(),
                };
                let _ = writeln!(
                    md,
                    "| {} | {} | {} | {:.1} | {:.1} | {:.1} | {} | **-{:.1}** |",
                    slot_str,
                    a.title,
                    a.measured_pitch,
                    a.attack.onset_ms,
                    a.attack.max_slope_ms,
                    a.attack.attack_knee_ms,
                    leg_str,
                    a.neg_delay_ms
                );
            }
            let _ = writeln!(md);
        }
    }
    md
}
