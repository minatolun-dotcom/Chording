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

/// Semitone spelling used for transposed labels. The dictionary contains both
/// sharp and flat roots, so a transposed chord always has a diagram.
const SHARP_ROOTS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// Pitch class of a note name such as `C`, `F#` or `Bb`, ignoring an octave.
fn pitch_class(note: &str) -> Option<i32> {
    let mut chars = note.trim().chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let mut pc: i32 = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    for character in chars {
        match character {
            '#' => pc += 1,
            'b' => pc -= 1,
            digit if digit.is_ascii_digit() => break,
            _ => return None,
        }
    }
    Some(pc.rem_euclid(12))
}

/// Split a label such as `F#m7` into `(root length, pitch class)`.
fn split_root(label: &str) -> Option<(usize, i32)> {
    let mut chars = label.chars();
    let first = chars.next()?;
    let mut end = first.len_utf8();
    if let Some(second) = chars.next()
        && matches!(second, '#' | 'b')
    {
        end += second.len_utf8();
    }
    let root = pitch_class(&label[..end])?;
    Some((end, root))
}

/// Move a chord label by `semitones`, keeping its quality.
///
/// `C/E` transposes both the chord and its bass note. A label with no root
/// (`N.C.`, a dash, empty text) is returned unchanged. A zero shift keeps the
/// original spelling, so opening the control at 0 does not turn `Bb` into
/// `A#`.
///
/// ```
/// # use chordai_core::theory::transpose_chord;
/// assert_eq!(transpose_chord("C", 2), "D");
/// assert_eq!(transpose_chord("Am", 3), "Cm");
/// assert_eq!(transpose_chord("F#m7", -2), "Em7");
/// assert_eq!(transpose_chord("C/E", 2), "D/F#");
/// ```
pub fn transpose_chord(label: &str, semitones: i32) -> String {
    let shift = semitones.rem_euclid(12);
    if shift == 0 {
        return label.to_string();
    }
    let Some((root_len, root)) = split_root(label) else {
        return label.to_string();
    };
    let mut out = String::new();
    out.push_str(SHARP_ROOTS[((root + shift) % 12) as usize]);
    let rest = &label[root_len..];
    match rest.split_once('/') {
        Some((quality, bass)) if split_root(bass).is_some() => {
            let (bass_len, bass_pc) = split_root(bass).expect("checked above");
            out.push_str(quality);
            out.push('/');
            out.push_str(SHARP_ROOTS[((bass_pc + shift) % 12) as usize]);
            out.push_str(&bass[bass_len..]);
        }
        _ => out.push_str(rest),
    }
    out
}

/// Move a key label (`G`, `F#m`) by `semitones`, keeping the mode.
pub fn transpose_key(key: &str, semitones: i32) -> String {
    transpose_chord(key, semitones)
}

/// Roman numeral for a chord in a key: `I`, `vi`, `IV` in D major, or `i`,
/// `III`, `VII` in A minor. Borrowed chords use ASCII accidentals (`bVII`).
/// A slash bass is ignored, since the numeral names the chord's function
/// rather than its inversion.
///
/// ```
/// # use chordai_core::theory::roman_numeral;
/// assert_eq!(roman_numeral("G", "D").as_deref(), Some("IV"));
/// assert_eq!(roman_numeral("Bm", "D").as_deref(), Some("vi"));
/// assert_eq!(roman_numeral("C", "Am").as_deref(), Some("III"));
/// assert_eq!(roman_numeral("E7", "Am").as_deref(), Some("V"));
/// assert_eq!(roman_numeral("C/E", "C").as_deref(), Some("I"));
/// ```
pub fn roman_numeral(chord: &str, key: &str) -> Option<String> {
    let (root_len, root) = split_root(chord)?;
    let (_, tonic) = split_root(key)?;
    // ASCII accidentals: the bundled UI font has no flat or sharp glyph.
    const MAJOR: [&str; 12] = [
        "I", "bII", "II", "bIII", "III", "IV", "bV", "V", "bVI", "VI", "bVII", "VII",
    ];
    // Natural minor degrees, with accidentals for borrowed chords.
    const MINOR: [&str; 12] = [
        "I", "bII", "II", "III", "#III", "IV", "bV", "V", "VI", "#VI", "VII", "#VII",
    ];
    let minor_key = key.ends_with('m') && !key.ends_with("maj");
    let degree = (root - tonic).rem_euclid(12) as usize;
    let quality = chord[root_len..].split('/').next().unwrap_or("");
    let mut numeral = if minor_key {
        MINOR[degree]
    } else {
        MAJOR[degree]
    }
    .to_string();
    let lower = quality.starts_with('m') && !quality.starts_with("maj");
    let diminished = quality.starts_with('d') || quality.starts_with('°');
    if lower || diminished {
        numeral = numeral.to_lowercase();
    }
    if diminished {
        numeral.push('°');
    }
    Some(numeral)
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
/// 12: an ending on a sustained non-tonic chord decides the tonic when the
///     chroma and the opening chord were captured by a long intro.
/// 13: the fast-tempo check accepts 85-100 BPM readings, so a song counted at
///     two thirds of its beat (Kill Bill at 59) reports the beat (89).
/// 14: leading near-silence is skipped before analysis, so the timeline starts
///     where the music starts.
/// 15: tempo and beat phase are fitted continuously to the onsets, analysis
///     frames are timed at their window centre, and the downbeat no longer
///     slides a beat when the first beat sits just after zero.
/// 16: the beat phase is checked against harmonic changes, so loud off-beat
///     attacks cannot pull the chord grid half a beat off the bar line, and
///     each chord boundary snaps to the nearby harmonic change.
/// 17: the tempo search admits fast 3/4 beats and promotes a slow pulse to
///     the beat when the beat carries attacks; the metre (3/4 or 4/4) is
///     detected and placed on its downbeat; quiet leading/trailing regions
///     become no-chord N segments.
pub const ANALYSIS_REVISION: u32 = 17;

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
    /// Detected metre as "4/4" or "3/4". None means the audio was too short
    /// to compare bars; the UI and decoder then assume 4/4.
    #[serde(default)]
    pub time_signature: Option<String>,
    /// Chord vocabulary used for this analysis, so a changed setting can
    /// trigger a re-analysis when the song is opened again.
    #[serde(default)]
    pub complexity: ChordComplexity,
    /// Detector revision that produced this analysis. Files written before
    /// this field existed read back as 0, which is always stale.
    #[serde(default)]
    pub revision: u32,
    /// Semitone shift chosen on the song screen. It changes labels and
    /// diagrams, not the stored chords; the detector never writes this.
    #[serde(default)]
    pub transpose: i32,
    /// Capo fret chosen on the song screen. Chord labels, diagrams and the
    /// key badge follow it, so everything on screen is in shape key.
    #[serde(default)]
    pub capo: u8,
    /// Manual tempo trim from the song screen's BPM stepper, in beats per
    /// minute, added to the detected `bpm` for the readout and the beat grid.
    /// Zero shows the detection exactly as it was measured.
    #[serde(default)]
    pub bpm_offset: i32,
    /// Seconds of leading near-silence skipped before this timeline starts.
    /// The audio file still has this offset, so playback adds it when seeking.
    #[serde(default)]
    pub trim_start: f32,
    pub duration: f32,
}

impl Analysis {
    /// Beats in a bar, from the detected time signature (4 when absent).
    pub fn beats_per_bar(&self) -> usize {
        self.time_signature
            .as_deref()
            .and_then(|label| label.split('/').next())
            .and_then(|beats| beats.parse::<usize>().ok())
            .filter(|beats| (2..=8).contains(beats))
            .unwrap_or(4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_transpose_without_losing_their_quality() {
        assert_eq!(transpose_chord("C", 2), "D");
        assert_eq!(transpose_chord("Am", 3), "Cm");
        assert_eq!(transpose_chord("F#m7", -2), "Em7");
        assert_eq!(transpose_chord("Bm7b5", -1), "A#m7b5");
        assert_eq!(transpose_chord("G", 1), "G#");
        assert_eq!(transpose_chord("B", 1), "C");
        assert_eq!(transpose_chord("D", 11), "C#");
    }

    #[test]
    fn chords_read_as_roman_numerals_in_their_key() {
        assert_eq!(roman_numeral("D", "D").as_deref(), Some("I"));
        assert_eq!(roman_numeral("Em", "D").as_deref(), Some("ii"));
        assert_eq!(roman_numeral("F#m", "D").as_deref(), Some("iii"));
        assert_eq!(roman_numeral("G", "D").as_deref(), Some("IV"));
        assert_eq!(roman_numeral("A", "D").as_deref(), Some("V"));
        assert_eq!(roman_numeral("Bm", "D").as_deref(), Some("vi"));
        assert_eq!(roman_numeral("Am", "Am").as_deref(), Some("i"));
        assert_eq!(roman_numeral("C", "Am").as_deref(), Some("III"));
        assert_eq!(roman_numeral("F", "Am").as_deref(), Some("VI"));
        assert_eq!(roman_numeral("G", "Am").as_deref(), Some("VII"));
        assert_eq!(roman_numeral("Bb", "C").as_deref(), Some("bVII"));
        assert_eq!(roman_numeral("C#dim", "D").as_deref(), Some("vii°"));
        assert_eq!(roman_numeral("N.C.", "D"), None);
    }

    #[test]
    fn slash_bass_notes_move_with_the_chord() {
        assert_eq!(transpose_chord("C/E", 2), "D/F#");
        assert_eq!(transpose_chord("Am7/G", -2), "Gm7/F");
        assert_eq!(transpose_chord("D/F#", 0), "D/F#");
    }

    #[test]
    fn a_zero_shift_keeps_the_original_spelling() {
        assert_eq!(transpose_chord("Bb", 0), "Bb");
        assert_eq!(transpose_chord("Ebmaj7", 12), "Ebmaj7");
        assert_eq!(transpose_chord("N.C.", 3), "N.C.");
        assert_eq!(transpose_key("G#m", 0), "G#m");
    }

    #[test]
    fn keys_keep_their_mode() {
        assert_eq!(transpose_key("G", 2), "A");
        assert_eq!(transpose_key("F#m", -2), "Em");
        assert_eq!(transpose_key("B", 1), "C");
    }
}
