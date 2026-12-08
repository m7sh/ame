pub const EQ_BANDS_HZ: [u32; 7] = [60, 150, 400, 1000, 2500, 6000, 14000];

#[derive(Debug, Clone, Copy)]
pub struct EqPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub gains_db: [f64; 7],
}

pub const EQ_PRESETS: [EqPreset; 16] = [
    EqPreset { id: "flat", label: "Flat", gains_db: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    EqPreset { id: "acoustic", label: "Acoustic", gains_db: [3.0, 1.5, 0.0, 1.5, 2.5, 2.0, 1.0] },
    EqPreset { id: "bass_boost", label: "Bass Boost", gains_db: [6.0, 4.0, 1.5, 0.0, 0.0, 0.0, 0.0] },
    EqPreset { id: "bass_cut", label: "Bass Cut", gains_db: [-6.0, -4.0, -1.5, 0.0, 0.0, 0.0, 0.0] },
    EqPreset { id: "vocal", label: "Vocal", gains_db: [-3.0, -1.5, 1.0, 3.5, 3.0, 1.0, -1.0] },
    EqPreset { id: "treble_boost", label: "Treble Boost", gains_db: [0.0, 0.0, 0.0, 0.0, 1.5, 3.5, 5.0] },
    EqPreset { id: "treble_cut", label: "Treble Cut", gains_db: [0.0, 0.0, 0.0, 0.0, -1.5, -3.5, -5.0] },
    EqPreset { id: "loudness", label: "Loudness", gains_db: [6.0, 3.5, 0.0, -1.5, -1.0, 2.0, 5.0] },
    EqPreset { id: "spoken_word", label: "Spoken Word", gains_db: [-5.0, -2.5, 1.5, 4.0, 3.5, 1.5, -2.0] },
    EqPreset { id: "electronic", label: "Electronic", gains_db: [5.0, 3.0, -1.0, 0.0, 1.0, 3.0, 4.0] },
    EqPreset { id: "rock", label: "Rock", gains_db: [4.0, 2.5, -1.0, -1.5, 1.0, 3.0, 3.5] },
    EqPreset { id: "hip_hop", label: "Hip-Hop", gains_db: [6.0, 4.0, 0.5, -1.0, 0.5, 2.0, 2.5] },
    EqPreset { id: "jazz", label: "Jazz", gains_db: [3.0, 1.5, 0.0, 1.0, 1.5, 2.0, 2.5] },
    EqPreset { id: "classical", label: "Classical", gains_db: [3.0, 2.0, 0.0, 0.0, 1.0, 2.5, 3.0] },
    EqPreset { id: "small_speakers", label: "Small Speakers", gains_db: [5.0, 4.0, 2.0, 0.5, 0.0, -1.0, -2.0] },
    EqPreset { id: "late_night", label: "Late Night", gains_db: [3.0, 1.0, 0.0, 1.5, 1.0, -1.0, -3.0] },
];

pub fn get_eq_preset(id: &str) -> &'static EqPreset {
    let norm = id.trim().to_ascii_lowercase();
    EQ_PRESETS
        .iter()
        .find(|p| p.id == norm)
        .unwrap_or(&EQ_PRESETS[0])
}

pub fn next_eq_preset_id(id: &str) -> &'static str {
    let cur = get_eq_preset(id).id;
    let idx = EQ_PRESETS.iter().position(|p| p.id == cur).unwrap_or(0);
    EQ_PRESETS[(idx + 1) % EQ_PRESETS.len()].id
}

pub fn compute_preamp_db(gains: &[f64; 7]) -> f64 {
    let peak = gains.iter().copied().filter(|g| *g > 0.0).fold(0.0f64, f64::max);
    if peak <= 0.0 {
        0.0
    } else {
        -0.5 * peak
    }
}
