//! Key inference by correlating the chroma with a I–IV–V key profile.

use crate::analysis::chords::{self, Key};
use crate::analysis::chroma::Chroma;
use crate::theory::ChordComplexity;

const ROOTS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// C major: the tonic triad counted twice, then IV and V. `C:3 E:2 G:3 F:1 A:1
/// B:1 D:1`. A I–IV–V profile describes what most popular and worship
/// songs actually play, and weighting the tonic separates a key from its
/// relative minor (which shares all its scale notes). Krumhansl's perceptual
/// profile was pulling keys a fifth away on real recordings: a B major song
/// came back as F# major, so this replaces it.
const MAJOR_PROFILE: [f32; 12] = [3.0, 0.0, 1.0, 0.0, 2.0, 1.0, 0.0, 3.0, 0.0, 1.0, 0.0, 1.0];

/// A minor: tonic triad twice, then the iv and the harmonic major V. `A:3
/// C:2 E:3 D:1 F:1 G#:1 B:1`. The major dominant is what minor-key songs
/// actually play; using the natural minor's minor v would misread them.
const MINOR_PROFILE: [f32; 12] = [2.0, 0.0, 1.0, 0.0, 3.0, 1.0, 0.0, 0.0, 1.0, 3.0, 0.0, 1.0];

fn correlation(a: &[f32; 12], b: &[f32; 12]) -> f32 {
    let mean_a = a.iter().sum::<f32>() / 12.0;
    let mean_b = b.iter().sum::<f32>() / 12.0;
    let mut numerator = 0.0;
    let mut norm_a = 0.0;
    let mut norm_b = 0.0;
    for i in 0..12 {
        let da = a[i] - mean_a;
        let db = b[i] - mean_b;
        numerator += da * db;
        norm_a += da * da;
        norm_b += db * db;
    }
    if norm_a <= 0.0 || norm_b <= 0.0 {
        0.0
    } else {
        numerator / (norm_a.sqrt() * norm_b.sqrt())
    }
}

fn rotate(profile: &[f32; 12], root: usize) -> [f32; 12] {
    let mut rotated = [0.0; 12];
    for (index, value) in profile.iter().enumerate() {
        rotated[(index + root) % 12] = *value;
    }
    rotated
}

/// Infer the most likely major or minor key from the chroma average.
pub fn detect(chroma: &Chroma) -> Option<String> {
    detect_with_confidence(chroma).map(|(key, _)| key)
}

/// Correct the chroma key with the chords the song actually plays.
///
/// Two mistakes survive the chroma profile on real mixes. A major key can be
/// chosen for a minor tonic when the melody supplies the major third (F minor
/// read as F major). And a key can be chosen whose tonic barely sounds at all
/// (C# for a G#-minor loop). The opening sustained chord fixes the first:
/// songs normally state their tonic, and its quality is unambiguous over
/// several seconds. A weak tonic fixes the second. Both cues are only used
/// when they are clear, so a genuine key is left alone.
pub fn refine_key(
    chroma: &Chroma,
    complexity: ChordComplexity,
    label: &str,
    confidence: f32,
    bpm: Option<f32>,
    bar_phase: Option<f32>,
) -> (String, f32) {
    let Some(base) = Key::parse(label) else {
        return (label.to_string(), confidence);
    };
    let (roots, minor_roots) = chords::root_histogram(chroma, complexity);
    if roots.iter().sum::<f32>() == 0.0 {
        return (label.to_string(), confidence);
    }

    let duration = chroma.frames.len() as f32 * chroma.hop_seconds;
    // Frame labels flicker too much to read the opening chord; on the beat
    // grid the sustained opening chord is one segment and its quality is clear.
    let Some(bpm) = bpm else {
        return (label.to_string(), confidence);
    };
    let segments =
        chords::detect_with_grid_key(chroma, complexity, bpm, bar_phase.unwrap_or(0.0), None);
    let opening = segments
        .iter()
        .find(|segment| segment.end - segment.start >= 5.0 && segment.start < duration * 0.25);
    let Some(opening) = opening else {
        return (label.to_string(), confidence);
    };
    let Some(chord) = Key::parse(&opening.chord) else {
        return (label.to_string(), confidence);
    };
    let opening_seconds = opening.end - opening.start;
    let mut root = base.root;
    if chord.root != base.root
        && roots[chord.root] > 0.15
        && (roots[base.root] < 0.12 || opening_seconds >= 10.0)
    {
        // Either the chosen tonic is barely played, or the song opens with a
        // long chord on another root. That root is the key the song rests on.
        root = chord.root;
    }

    // A song can open on a long chord that is not its tonic (an intro on the
    // dominant or subdominant) and then settle elsewhere. The chroma and the
    // opening chord both point at that first chord, so the key stays wrong for
    // the whole song. The chord the song ends on is the strongest remaining
    // cue: arrangements almost always resolve home. Only accept it when it is
    // sustained, materially present, and more of the song than the current
    // tonic; a tie or a short outro chord leaves the key alone.
    const ENDING_MIN_SECONDS: f32 = 4.0;
    const ENDING_MIN_SHARE: f32 = 0.15;
    const ENDING_MARGIN: f32 = 1.15;
    let mut root_seconds = [0.0f32; 12];
    let mut chorded_seconds = 0.0f32;
    for segment in &segments {
        let seconds = (segment.end - segment.start).max(0.0);
        if let Some(chord) = Key::parse(&segment.chord) {
            root_seconds[chord.root] += seconds;
            chorded_seconds += seconds;
        }
    }
    if chorded_seconds > 0.0
        && let Some(ending) = segments
            .iter()
            .rev()
            .find(|segment| segment.end - segment.start >= ENDING_MIN_SECONDS)
        && let Some(ending_key) = Key::parse(&ending.chord)
    {
        let share = root_seconds[ending_key.root] / chorded_seconds;
        if ending_key.root != root
            && share >= ENDING_MIN_SHARE
            && root_seconds[ending_key.root] >= root_seconds[root] * ENDING_MARGIN
        {
            root = ending_key.root;
        }
    }

    // Major or minor is the third above the tonic, not the spelling of a
    // noisy opening label: Fm has A-flat, Em has G, G#m has B. The low band
    // carries the chord's actual third; the chord histogram settles the cases
    // where the bass is ambiguous. Melody notes are only the last tie-break.
    let average = average_chroma(&chroma.frames);
    let low = average_chroma(&chroma.bass);
    let full_minor = average[(root + 3) % 12];
    let full_major = average[(root + 4) % 12];
    let low_minor = low[(root + 3) % 12];
    let low_major = low[(root + 4) % 12];
    let minor_share = if roots[root] > 0.0 {
        minor_roots[root] / roots[root]
    } else {
        0.0
    };
    let minor = if root == base.root && chord.root == base.root {
        // The song opens on its tonic: the sustained opening chord is the
        // cleanest statement of its quality.
        chord.minor
    } else if low_minor > low_major * 1.08 || minor_share > 0.60 {
        true
    } else if low_major > low_minor * 1.08 || minor_share < 0.40 {
        false
    } else {
        full_minor > full_major
    };
    if root == base.root && minor == base.minor {
        return (label.to_string(), confidence);
    }
    let suffix = if minor { "m" } else { "" };
    let key = format!("{}{suffix}", ROOTS[root]);
    (key, confidence.max(0.7))
}

fn average_chroma(frames: &[[f32; 12]]) -> [f32; 12] {
    let mut average = [0.0f32; 12];
    if frames.is_empty() {
        return average;
    }
    for frame in frames {
        for (index, value) in frame.iter().enumerate() {
            average[index] += value;
        }
    }
    for value in &mut average {
        *value /= frames.len() as f32;
    }
    average
}

/// Infer the key and how strongly the chroma supports it.
///
/// The correlation is a plain Pearson coefficient against a rotated key
/// profile, so it is directly comparable across keys. Callers that want to
/// bias chord naming should only do so when this is reasonably high: a
/// borderline key would otherwise drag correct chords toward the wrong scale.
pub fn detect_with_confidence(chroma: &Chroma) -> Option<(String, f32)> {
    // This is the unrefined chroma key; `refine_key` applies chord evidence.
    let average = average_chroma(&chroma.frames);
    let energy = average.iter().map(|v| v * v).sum::<f32>().sqrt();
    if energy < 1e-4 {
        return None;
    }

    let mut best: Option<(String, f32)> = None;
    for (root, root_name) in ROOTS.iter().enumerate() {
        for (profile, mode) in [(&MAJOR_PROFILE, ""), (&MINOR_PROFILE, "m")] {
            let score = correlation(&average, &rotate(profile, root));
            if best
                .as_ref()
                .is_none_or(|(_, best_score)| score > *best_score)
            {
                best = Some((format!("{root_name}{mode}"), score));
            }
        }
    }
    best
}
