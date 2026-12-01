//! Deterministic DSP analysis: chroma → chords, key and tempo.

pub mod chords;
pub mod chroma;
pub mod key;
pub mod tempo;

use crate::theory::Analysis;

use crate::audio::Audio;

/// Run the full deterministic pipeline over decoded audio.
pub fn analyze(audio: &Audio) -> Analysis {
    let chroma = chroma::compute(audio);
    Analysis {
        segments: chords::detect(&chroma),
        key: key::detect(&chroma),
        bpm: tempo::detect_bpm(audio),
        duration: audio.duration,
    }
}
