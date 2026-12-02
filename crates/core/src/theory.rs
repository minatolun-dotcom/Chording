use serde::{Deserialize, Serialize};

/// A chord label from the APK's `chords_list.json`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Chord {
    pub mirex: String,
    pub name: String,
    pub notes: Vec<String>,
}

/// How detailed the detected chord labels should be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ChordComplexity {
    /// Major and minor triads only — easier to read while learning a song.
    /// This is the default: a song shows F, not FM7, unless asked otherwise.
    #[default]
    Basic,
    /// Triads plus sevenths, suspended, diminished, augmented and sixth chords.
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

/// Bumped whenever a change to the detector would produce a different
/// timeline for the same audio. Cached analyses from any other revision are
/// stale and are re-analysed the next time the song is opened.
///
/// 2: chords are decoded on the beat grid with a harmonic-rhythm model.
/// 3: the grid is anchored to a detected downbeat, not an arbitrary beat.
/// 4: basic labels are plain triads, chord changes need stronger evidence, and
///    tempo detection folds high subdivision reads back to half time.
/// 5: chroma follows spectral peaks instead of every FFT bin, and a confident
///    key biases near-ties toward scale chords.
/// 6: the key is read from a I–IV–V profile, downbeats are aligned to the bar
///    properly, and a count-in fragment is folded into the first chord.
/// 7: the low band decides relative major/minor pairs, so a B chord with a
///    strong vocal G# is no longer reported as G#m.
/// 8: the key is refined from a sustained opening chord and weak-tonic chord
///    roots, with the low band and chord quality deciding the mode.
/// 9: the opening chord's root and quality refine the key further.
/// 10: tempo correlation discards the onset envelope's noise floor and mean,
///     so dense worship mixes no longer read fast (70 BPM came back as 110).
/// 11: a 6/8 cross-rhythm read at 4/3 of the beat is folded back, so a 78 BPM
///     song no longer reports 104.
pub const ANALYSIS_REVISION: u32 = 11;

/// The complete result of analysing one audio file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Analysis {
    pub segments: Vec<ChordSegment>,
    pub key: Option<String>,
    pub bpm: Option<f32>,
    /// Time in seconds of the first downbeat, used to draw the beat grid and
    /// to place chord changes. Falls back to the first detected beat when the
    /// bar could not be found.
    #[serde(default)]
    pub beat_phase: Option<f32>,
    /// Chord vocabulary used for this analysis, so a changed setting can
    /// trigger a re-analysis when the song is opened again.
    #[serde(default)]
    pub complexity: ChordComplexity,
    /// Detector revision that produced this analysis. Files written before
    /// this field existed read back as 0, which is always stale.
    #[serde(default)]
    pub revision: u32,
    pub duration: f32,
}
