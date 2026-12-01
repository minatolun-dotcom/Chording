//! Deterministic DSP analysis: chroma → chords, key and tempo.

pub mod chords;
pub mod chroma;
pub mod key;
pub mod tempo;

use serde::{Deserialize, Serialize};

use crate::theory::Analysis;

use crate::audio::Audio;

/// How detailed the detected chord labels should be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ChordComplexity {
    /// Major and minor triads only — easier to read while learning a song.
    Basic,
    /// Triads plus sevenths, suspended, diminished, augmented and sixth chords.
    #[default]
    Precise,
}

impl ChordComplexity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Basic => "Basic",
            Self::Precise => "Precise",
        }
    }
}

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
        duration: audio.duration,
    }
}
