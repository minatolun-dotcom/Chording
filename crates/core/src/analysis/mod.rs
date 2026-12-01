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
    Analysis {
        segments: chords::detect_with(&chroma, complexity),
        key: key::detect(&chroma),
        bpm,
        beat_phase: bpm.and_then(|value| tempo::detect_beat_phase(audio, value)),
        complexity,
        duration: audio.duration,
    }
}
