//! Declarative definitions of Type 2 Ensemble Group presets (same technique, each color = one instrument).

#![forbid(unsafe_code)]

use bbcso_host::catalog::Section;

/// Member instrument + target articulation title within an Ensemble Group preset.
#[derive(Clone, Copy, Debug)]
pub struct EnsembleMemberSpec {
    /// Canonical `InstrumentSpec::name` (e.g. `"Violins 1"`).
    pub instrument_name: &'static str,
    /// Exact articulation `title` (or fallback candidates in priority order) to pick from that instrument.
    pub artic_candidates: &'static [&'static str],
}

/// Complete specification of one Type 2 Ensemble Group preset (`Color 1..N = Instrument 1..N`).
#[derive(Clone, Copy, Debug)]
pub struct EnsembleGroupSpec {
    /// Orchestral section folder & color theme.
    pub section: Section,
    /// Preset filename stem & display title (e.g. `"Strings Group - Legato"`).
    pub title: &'static str,
    /// Dedicated non-colliding MIDI Port (`60..=99`) shared by the paired BRSO & Patcher presets.
    pub midi_port: i32,
    /// Whether this group should be pre-loaded in `BBCSO Ensemble Sketch Template.flp`.
    pub include_in_sketch_template: bool,
    /// Ordered instrument members (`0..N` -> `Color 1..=N` -> `MIDI Ch 1..=N`).
    pub members: &'static [EnsembleMemberSpec],
}

const STR_LEGATO: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Violins 1", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Violins 2", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Violas", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Celli", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Basses", artic_candidates: &["Legato"] },
];

const STR_LONG: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Violins 1", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Violins 2", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Violas", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Celli", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Basses", artic_candidates: &["Long"] },
];

const STR_LONG_CS: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Violins 1", artic_candidates: &["Long CS"] },
    EnsembleMemberSpec { instrument_name: "Violins 2", artic_candidates: &["Long CS"] },
    EnsembleMemberSpec { instrument_name: "Violas", artic_candidates: &["Long CS"] },
    EnsembleMemberSpec { instrument_name: "Celli", artic_candidates: &["Long CS"] },
    EnsembleMemberSpec { instrument_name: "Basses", artic_candidates: &["Long CS"] },
];

const STR_SUL_TASTO: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Violins 1", artic_candidates: &["Long Sul Tasto"] },
    EnsembleMemberSpec { instrument_name: "Violins 2", artic_candidates: &["Long Sul Tasto"] },
    EnsembleMemberSpec { instrument_name: "Violas", artic_candidates: &["Long Sul Tasto"] },
    EnsembleMemberSpec { instrument_name: "Celli", artic_candidates: &["Long Sul Tasto"] },
    EnsembleMemberSpec { instrument_name: "Basses", artic_candidates: &["Long Sul Tasto"] },
];

const STR_FLAUTANDO: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Violins 1", artic_candidates: &["Long Flautando"] },
    EnsembleMemberSpec { instrument_name: "Violins 2", artic_candidates: &["Long Flautando"] },
    EnsembleMemberSpec { instrument_name: "Violas", artic_candidates: &["Long Flautando"] },
    EnsembleMemberSpec { instrument_name: "Celli", artic_candidates: &["Long Flautando"] },
    EnsembleMemberSpec { instrument_name: "Basses", artic_candidates: &["Long Flautando"] },
];

const STR_SPICCATO: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Violins 1", artic_candidates: &["Short Spiccato"] },
    EnsembleMemberSpec { instrument_name: "Violins 2", artic_candidates: &["Short Spiccato"] },
    EnsembleMemberSpec { instrument_name: "Violas", artic_candidates: &["Short Spiccato"] },
    EnsembleMemberSpec { instrument_name: "Celli", artic_candidates: &["Short Spiccato"] },
    EnsembleMemberSpec { instrument_name: "Basses", artic_candidates: &["Short Spiccato"] },
];

const STR_STACCATO: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Violins 1", artic_candidates: &["Short Staccato"] },
    EnsembleMemberSpec { instrument_name: "Violins 2", artic_candidates: &["Short Staccato"] },
    EnsembleMemberSpec { instrument_name: "Violas", artic_candidates: &["Short Staccato"] },
    EnsembleMemberSpec { instrument_name: "Celli", artic_candidates: &["Short Staccato"] },
    EnsembleMemberSpec { instrument_name: "Basses", artic_candidates: &["Short Staccato"] },
];

const STR_PIZZ: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Violins 1", artic_candidates: &["Short Pizzicato"] },
    EnsembleMemberSpec { instrument_name: "Violins 2", artic_candidates: &["Short Pizzicato"] },
    EnsembleMemberSpec { instrument_name: "Violas", artic_candidates: &["Short Pizzicato"] },
    EnsembleMemberSpec { instrument_name: "Celli", artic_candidates: &["Short Pizzicato"] },
    EnsembleMemberSpec { instrument_name: "Basses", artic_candidates: &["Short Pizzicato"] },
];

const STR_TREMOLO: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Violins 1", artic_candidates: &["Tremolo"] },
    EnsembleMemberSpec { instrument_name: "Violins 2", artic_candidates: &["Tremolo"] },
    EnsembleMemberSpec { instrument_name: "Violas", artic_candidates: &["Tremolo"] },
    EnsembleMemberSpec { instrument_name: "Celli", artic_candidates: &["Tremolo"] },
    EnsembleMemberSpec { instrument_name: "Basses", artic_candidates: &["Tremolo"] },
];

const WW_SOLO_LEGATO: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Piccolo", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Flute", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Oboe", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Clarinet", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Bassoon", artic_candidates: &["Legato"] },
];

const WW_SOLO_LONG: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Piccolo", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Flute", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Oboe", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Clarinet", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Bassoon", artic_candidates: &["Long"] },
];

const WW_SOLO_STACC: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Piccolo", artic_candidates: &["Short Staccatissimo"] },
    EnsembleMemberSpec { instrument_name: "Flute", artic_candidates: &["Short Staccatissimo"] },
    EnsembleMemberSpec { instrument_name: "Oboe", artic_candidates: &["Short Staccatissimo"] },
    EnsembleMemberSpec { instrument_name: "Clarinet", artic_candidates: &["Short Staccatissimo"] },
    EnsembleMemberSpec { instrument_name: "Bassoon", artic_candidates: &["Short Staccatissimo"] },
];

const WW_A3_LEGATO: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Flutes a3", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Oboes a3", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Clarinets a3", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Bassoons a3", artic_candidates: &["Legato"] },
];

const WW_A3_LONG: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Flutes a3", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Oboes a3", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Clarinets a3", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Bassoons a3", artic_candidates: &["Long"] },
];

const WW_A3_STACC: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Flutes a3", artic_candidates: &["Short Staccatissimo"] },
    EnsembleMemberSpec { instrument_name: "Oboes a3", artic_candidates: &["Short Staccatissimo"] },
    EnsembleMemberSpec { instrument_name: "Clarinets a3", artic_candidates: &["Short Staccatissimo"] },
    EnsembleMemberSpec { instrument_name: "Bassoons a3", artic_candidates: &["Short Staccatissimo"] },
];

const BRASS_SOLO_LEGATO: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Trumpet", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Horn", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Tenor Trombone", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Tuba", artic_candidates: &["Legato"] },
];

const BRASS_ENS_LEGATO: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Trumpets a2", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Horns a4", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Tenor Trombones a3", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Bass Trombones a2", artic_candidates: &["Legato"] },
    EnsembleMemberSpec { instrument_name: "Tuba", artic_candidates: &["Legato"] },
];

const BRASS_ENS_LONG: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Trumpets a2", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Horns a4", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Tenor Trombones a3", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Bass Trombones a2", artic_candidates: &["Long"] },
    EnsembleMemberSpec { instrument_name: "Tuba", artic_candidates: &["Long"] },
];

const BRASS_ENS_MARCATO: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Trumpets a2", artic_candidates: &["Short Marcato"] },
    EnsembleMemberSpec { instrument_name: "Horns a4", artic_candidates: &["Short Marcato"] },
    EnsembleMemberSpec { instrument_name: "Tenor Trombones a3", artic_candidates: &["Short Marcato"] },
    EnsembleMemberSpec { instrument_name: "Bass Trombones a2", artic_candidates: &["Short Marcato"] },
    EnsembleMemberSpec { instrument_name: "Tuba", artic_candidates: &["Short Marcato"] },
];

const BRASS_ENS_STACC: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Trumpets a2", artic_candidates: &["Short Staccatissimo"] },
    EnsembleMemberSpec { instrument_name: "Horns a4", artic_candidates: &["Short Staccatissimo"] },
    EnsembleMemberSpec { instrument_name: "Tenor Trombones a3", artic_candidates: &["Short Staccatissimo"] },
    EnsembleMemberSpec { instrument_name: "Bass Trombones a2", artic_candidates: &["Short Staccatissimo"] },
    EnsembleMemberSpec { instrument_name: "Tuba", artic_candidates: &["Short Staccatissimo"] },
];

const PERC_TUNED_GROUP: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Harp", artic_candidates: &["Short Sustained"] },
    EnsembleMemberSpec { instrument_name: "Celeste", artic_candidates: &["Short Sustained"] },
    EnsembleMemberSpec { instrument_name: "Glockenspiel", artic_candidates: &["Short Hits"] },
    EnsembleMemberSpec { instrument_name: "Vibraphone", artic_candidates: &["Short Hits"] },
    EnsembleMemberSpec { instrument_name: "Marimba", artic_candidates: &["Short Hits"] },
    EnsembleMemberSpec { instrument_name: "Xylophone", artic_candidates: &["Short Hits"] },
    EnsembleMemberSpec { instrument_name: "Tubular Bells", artic_candidates: &["Short Hits"] },
    EnsembleMemberSpec { instrument_name: "Crotales", artic_candidates: &["Short Hits"] },
];

const PERC_DRUMS_GROUP: &[EnsembleMemberSpec] = &[
    EnsembleMemberSpec { instrument_name: "Timpani", artic_candidates: &["Short Hits"] },
    EnsembleMemberSpec { instrument_name: "Timpani", artic_candidates: &["Long Rolls"] },
    EnsembleMemberSpec { instrument_name: "Untuned Percussion", artic_candidates: &["Bass Drum 1"] },
    EnsembleMemberSpec { instrument_name: "Untuned Percussion", artic_candidates: &["Snare 1"] },
    EnsembleMemberSpec { instrument_name: "Untuned Percussion", artic_candidates: &["Piatti"] },
    EnsembleMemberSpec { instrument_name: "Untuned Percussion", artic_candidates: &["Cymbal"] },
    EnsembleMemberSpec { instrument_name: "Untuned Percussion", artic_candidates: &["Tam Tam"] },
    EnsembleMemberSpec { instrument_name: "Untuned Percussion", artic_candidates: &["Triangle"] },
    EnsembleMemberSpec { instrument_name: "Untuned Percussion", artic_candidates: &["Tambourine"] },
];

/// All 22 curated Type 2 Ensemble Group presets (`Color = Instrument`).
pub const ENSEMBLE_GROUPS: [EnsembleGroupSpec; 22] = [
    // Strings Groups (Ports 60..68)
    EnsembleGroupSpec { section: Section::Strings, title: "Strings Group - Legato", midi_port: 60, include_in_sketch_template: true, members: STR_LEGATO },
    EnsembleGroupSpec { section: Section::Strings, title: "Strings Group - Long", midi_port: 61, include_in_sketch_template: true, members: STR_LONG },
    EnsembleGroupSpec { section: Section::Strings, title: "Strings Group - Long CS", midi_port: 62, include_in_sketch_template: false, members: STR_LONG_CS },
    EnsembleGroupSpec { section: Section::Strings, title: "Strings Group - Sul Tasto", midi_port: 63, include_in_sketch_template: false, members: STR_SUL_TASTO },
    EnsembleGroupSpec { section: Section::Strings, title: "Strings Group - Flautando", midi_port: 64, include_in_sketch_template: false, members: STR_FLAUTANDO },
    EnsembleGroupSpec { section: Section::Strings, title: "Strings Group - Short Spiccato", midi_port: 65, include_in_sketch_template: true, members: STR_SPICCATO },
    EnsembleGroupSpec { section: Section::Strings, title: "Strings Group - Short Staccato", midi_port: 66, include_in_sketch_template: false, members: STR_STACCATO },
    EnsembleGroupSpec { section: Section::Strings, title: "Strings Group - Short Pizzicato", midi_port: 67, include_in_sketch_template: true, members: STR_PIZZ },
    EnsembleGroupSpec { section: Section::Strings, title: "Strings Group - Tremolo", midi_port: 68, include_in_sketch_template: false, members: STR_TREMOLO },
    // Woodwinds Groups (Ports 70..75)
    EnsembleGroupSpec { section: Section::Woodwinds, title: "Woodwinds Solo - Legato", midi_port: 70, include_in_sketch_template: true, members: WW_SOLO_LEGATO },
    EnsembleGroupSpec { section: Section::Woodwinds, title: "Woodwinds Solo - Long", midi_port: 71, include_in_sketch_template: false, members: WW_SOLO_LONG },
    EnsembleGroupSpec { section: Section::Woodwinds, title: "Woodwinds Solo - Staccatissimo", midi_port: 72, include_in_sketch_template: true, members: WW_SOLO_STACC },
    EnsembleGroupSpec { section: Section::Woodwinds, title: "Woodwinds a3 - Legato", midi_port: 73, include_in_sketch_template: true, members: WW_A3_LEGATO },
    EnsembleGroupSpec { section: Section::Woodwinds, title: "Woodwinds a3 - Long", midi_port: 74, include_in_sketch_template: false, members: WW_A3_LONG },
    EnsembleGroupSpec { section: Section::Woodwinds, title: "Woodwinds a3 - Staccatissimo", midi_port: 75, include_in_sketch_template: false, members: WW_A3_STACC },
    // Brass Groups (Ports 80..84)
    EnsembleGroupSpec { section: Section::Brass, title: "Brass Solo - Legato", midi_port: 80, include_in_sketch_template: true, members: BRASS_SOLO_LEGATO },
    EnsembleGroupSpec { section: Section::Brass, title: "Brass Ensemble - Legato", midi_port: 81, include_in_sketch_template: true, members: BRASS_ENS_LEGATO },
    EnsembleGroupSpec { section: Section::Brass, title: "Brass Ensemble - Long", midi_port: 82, include_in_sketch_template: true, members: BRASS_ENS_LONG },
    EnsembleGroupSpec { section: Section::Brass, title: "Brass Ensemble - Short Marcato", midi_port: 83, include_in_sketch_template: true, members: BRASS_ENS_MARCATO },
    EnsembleGroupSpec { section: Section::Brass, title: "Brass Ensemble - Staccatissimo", midi_port: 84, include_in_sketch_template: true, members: BRASS_ENS_STACC },
    // Percussion & Harp Groups (Ports 90..91)
    EnsembleGroupSpec { section: Section::Percussion, title: "Percussion - Harp & Mallets", midi_port: 90, include_in_sketch_template: true, members: PERC_TUNED_GROUP },
    EnsembleGroupSpec { section: Section::Percussion, title: "Percussion - Timpani & Drums", midi_port: 91, include_in_sketch_template: true, members: PERC_DRUMS_GROUP },
];
