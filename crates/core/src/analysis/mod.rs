//! Deterministic DSP analysis: chroma → chords, key and tempo.

pub mod chords;
pub mod chroma;
pub mod key;
pub mod tempo;
pub mod tuning;

pub use crate::theory::ChordComplexity;

use crate::theory::Analysis;

use crate::audio::Audio;
use crate::theory::ChordSegment;

/// Run the full deterministic pipeline with the default (precise) chord detail.
pub fn analyze(audio: &Audio) -> Analysis {
    analyze_with(audio, ChordComplexity::Precise)
}

/// Run the full deterministic pipeline over decoded audio.
pub fn analyze_with(audio: &Audio, complexity: ChordComplexity) -> Analysis {
    let chroma = chroma::compute(audio);
    let bpm = tempo::detect_bpm(audio);
    let beat_phase = bpm.and_then(|value| tempo::detect_beat_phase(audio, value));
    let (key, grid_phase, segments) = detect_from_features(&chroma, bpm, beat_phase, complexity);
    Analysis {
        segments,
        key,
        bpm,
        beat_phase: grid_phase,
        complexity,
        revision: crate::theory::ANALYSIS_REVISION,
        transpose: 0,
        capo: 0,
        bpm_offset: 0,
        trim_start: 0.0,
        duration: audio.duration,
    }
}

/// Run the key and chord pass on already computed features.
///
/// This is the same pipeline as [`analyze_with`] after chroma and tempo
/// extraction, so the overnight search can score many tunings without decoding
/// the recordings again.
pub fn detect_from_features(
    chroma: &chroma::Chroma,
    bpm: Option<f32>,
    beat_phase: Option<f32>,
    complexity: ChordComplexity,
) -> (Option<String>, Option<f32>, Vec<ChordSegment>) {
    let tune = tuning::current();
    // The onset envelope can lock onto a loud off-beat attack; check the
    // harmonic changes, which sit on the beat, and move the grid if they
    // clearly prefer another phase.
    let beat_phase = match (bpm, beat_phase) {
        (Some(bpm), Some(phase)) => Some(tempo::refine_beat_phase_from_chroma(chroma, bpm, phase)),
        _ => beat_phase,
    };
    // The beat phase locates a beat, not the bar. Chords change on the bar or
    // half-bar, so place the downbeat first and decode against that; without
    // one the plain beat phase still gives a usable grid.
    let bar_phase = match (bpm, beat_phase) {
        (Some(bpm), Some(phase)) => tempo::detect_downbeat(chroma, bpm, phase),
        _ => None,
    };
    let grid_phase = bar_phase.or(beat_phase);
    // A confident key is offered to the chord decoder as a tie-breaker, so a
    // blurred third cannot turn the tonic major into its parallel minor. A
    // weak key estimate is ignored rather than steering the chords wrong.
    let key = key::detect_with_confidence(chroma)
        .map(|(label, score)| key::refine_key(chroma, complexity, &label, score, bpm, grid_phase));
    let key_hint = key
        .as_ref()
        .filter(|(_, score)| *score >= tune.key_hint_threshold)
        .map(|(key, _)| key.as_str());
    // With a tempo, chords are decoded on the beat grid: real songs change
    // harmony on the bar or half-bar, not on every analysis frame.
    let segments = bpm.map_or_else(
        || chords::detect_with_key(chroma, complexity, key_hint),
        |bpm| {
            chords::detect_with_grid_key(
                chroma,
                complexity,
                bpm,
                grid_phase.unwrap_or(0.0),
                key_hint,
            )
        },
    );
    (key.map(|(key, _)| key), grid_phase, segments)
}
