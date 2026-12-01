use serde::{Deserialize, Serialize};

/// A chord label from the APK's `chords_list.json`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Chord {
    pub mirex: String,
    pub name: String,
    pub notes: Vec<String>,
}

/// A key from the APK's `keys_list.json`, including its diatonic chords.
#[derive(Debug, Clone, Deserialize)]
pub struct KeyInfo {
    pub key: String,
    pub notes: Vec<String>,
    pub chords: Vec<String>,
    pub equivalent_chords: Vec<String>,
}

/// A string tuning from the APK's `tunings_list.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct Tuning {
    pub name: String,
    pub instrument: String,
    pub tuning: String,
}

/// One detected chord spanning a time range, in seconds.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChordSegment {
    pub start: f32,
    pub end: f32,
    pub chord: String,
    pub confidence: f32,
}

/// The complete result of analysing one audio file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Analysis {
    pub segments: Vec<ChordSegment>,
    pub key: Option<String>,
    pub bpm: Option<f32>,
    /// Time in seconds of the first detected beat, used to draw a beat grid.
    #[serde(default)]
    pub beat_phase: Option<f32>,
    pub duration: f32,
}
