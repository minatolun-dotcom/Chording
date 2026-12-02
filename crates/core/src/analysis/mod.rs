//! Deterministic DSP analysis: chroma → chords, key and tempo.

pub mod chords;
pub mod chroma;
pub mod key;
pub mod tempo;

pub use crate::theory::ChordComplexity;

use crate::theory::Analysis;

use crate::audio::Audio;

/// Run the full deterministic pipeline with the default (precise) chord detail.
pub fn analyze(audio: &Audio) -> Analysis {
    analyze_with(audio, ChordComplexity::Precise)
}

/// Run the full deterministic pipeline over decoded audio.
pub fn analyze_with(audio: &Audio, complexity: ChordComplexity) -> Analysis {
    let chroma = chroma::compute(audio);
    let bpm = tempo::detect_bpm(audio);
    let beat_phase = bpm.and_then(|value| tempo::detect_beat_phase(audio, value));
    // The beat phase locates a beat, not the bar. Chords change on the bar or
    // half-bar, so place the downbeat first and decode against that; without
    // one the plain beat phase still gives a usable grid.
    let bar_phase = match (bpm, beat_phase) {
        (Some(bpm), Some(phase)) => tempo::detect_downbeat(&chroma, bpm, phase),
        _ => None,
    };
    let grid_phase = bar_phase.or(beat_phase);
    // With a tempo, chords are decoded on the beat grid: real songs change
    // harmony on the bar or half-bar, not on every analysis frame.
    let segments = bpm.map_or_else(
        || chords::detect_with(&chroma, complexity),
        |bpm| chords::detect_with_grid(&chroma, complexity, bpm, grid_phase.unwrap_or(0.0)),
    );
    Analysis {
        segments,
        key: key::detect(&chroma),
        bpm,
        beat_phase: grid_phase,
        complexity,
        revision: crate::theory::ANALYSIS_REVISION,
        duration: audio.duration,
    }
}
