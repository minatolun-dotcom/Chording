//! Numeric settings for the deterministic analysis.
//!
//! Production code uses [`Tunables::default`]. The offline overnight search in
//! `examples/overnight.rs` overrides them with [`set`] while it scores whole
//! catalogs; the app never calls that function.

use std::sync::{OnceLock, RwLock};

/// Settings shared by key, chord and tempo detection.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Tunables {
    // Chord scoring.
    pub coverage_ratio: f32,
    pub simplicity_margin: f32,
    pub confidence_threshold: f32,
    pub foreign_chord_penalty: f32,
    pub quality_mismatch_penalty: f32,
    pub mediant_penalty: f32,
    pub bass_root_bonus: f32,
    pub dominant_major_bonus: f32,
    pub relative_major_bass_ratio: f32,
    pub relative_major_bass_floor: f32,
    pub switch_cost: f32,
    pub change_cost: [f32; 4],
    // Key and harmony.
    pub key_hint_threshold: f32,
    pub chroma_sure_confidence: f32,
    pub opening_minor_confidence: f32,
    pub minor_degrees_confidence: f32,
    pub opening_minor_share: f32,
    pub opening_quality_max_ratio: f32,
    pub low_band_quality_max_ratio: f32,
    pub low_band_minor_ratio: f32,
    pub minor_degrees_chord_share: f32,
    pub minor_share_low: f32,
    pub minor_share_high: f32,
    pub relative_minor_share: f32,
    pub relative_minor_tail_share: f32,
    pub ending_min_share: f32,
    pub ending_margin: f32,
    // Tempo.
    pub preferred_bpm: f32,
    pub prior_sigma: f32,
    pub half_time_above_bpm: f32,
    pub half_time_ratio: f32,
    pub slower_peak_ratio: f32,
    pub slower_peak_strength: f32,
    pub fast_peak_strength: f32,
    pub cross_rhythm_peak_strength: f32,
}

impl Default for Tunables {
    fn default() -> Self {
        Self {
            coverage_ratio: 0.07556918,
            simplicity_margin: 0.0677156,
            confidence_threshold: 0.618581,
            foreign_chord_penalty: 0.39189738,
            quality_mismatch_penalty: 0.3717316,
            mediant_penalty: 0.3174116,
            bass_root_bonus: 0.121222734,
            dominant_major_bonus: 0.0,
            relative_major_bass_ratio: 1.0439398,
            relative_major_bass_floor: 0.23590758,
            switch_cost: 0.3,
            change_cost: [0.0, 1.3178992, 0.25807267, 0.9009732],
            key_hint_threshold: 0.55,
            chroma_sure_confidence: 0.86389273,
            opening_minor_confidence: 0.85,
            minor_degrees_confidence: 0.95,
            opening_minor_share: 0.1752081,
            opening_quality_max_ratio: 1.2,
            low_band_quality_max_ratio: 1.0,
            low_band_minor_ratio: 1.1476293,
            minor_degrees_chord_share: 0.36642554,
            minor_share_low: 0.4,
            minor_share_high: 0.6,
            relative_minor_share: 0.09406381,
            relative_minor_tail_share: 0.2,
            ending_min_share: 0.2752545,
            ending_margin: 1.5,
            preferred_bpm: 100.0,
            prior_sigma: 0.7426305,
            half_time_above_bpm: 130.92393,
            half_time_ratio: 0.50592446,
            slower_peak_ratio: 0.85,
            slower_peak_strength: 0.83807784,
            fast_peak_strength: 0.60163397,
            cross_rhythm_peak_strength: 0.7981458,
        }
    }
}

static CURRENT: OnceLock<RwLock<Tunables>> = OnceLock::new();

/// The settings for this process.
pub fn current() -> Tunables {
    *CURRENT
        .get_or_init(|| RwLock::new(Tunables::default()))
        .read()
        .unwrap_or_else(|poison| poison.into_inner())
}

/// Replace the settings for the rest of this process.
pub fn set(values: Tunables) {
    *CURRENT
        .get_or_init(|| RwLock::new(Tunables::default()))
        .write()
        .unwrap_or_else(|poison| poison.into_inner()) = values;
}

/// Restore [`Tunables::default`].
pub fn reset() {
    set(Tunables::default());
}
