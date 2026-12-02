//! Key inference by correlating the chroma with a I–IV–V key profile.

use crate::analysis::chroma::Chroma;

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

/// Infer the key and how strongly the chroma supports it.
///
/// The correlation is a plain Pearson coefficient against a rotated key
/// profile, so it is directly comparable across keys. Callers that want to
/// bias chord naming should only do so when this is reasonably high: a
/// borderline key would otherwise drag correct chords toward the wrong scale.
pub fn detect_with_confidence(chroma: &Chroma) -> Option<(String, f32)> {
    if chroma.frames.is_empty() {
        return None;
    }
    let mut average = [0.0f32; 12];
    for frame in &chroma.frames {
        for (index, value) in frame.iter().enumerate() {
            average[index] += value;
        }
    }
    let energy = average.iter().map(|v| v * v).sum::<f32>().sqrt();
    if energy < 1e-4 {
        return None;
    }
    for value in &mut average {
        *value /= chroma.frames.len() as f32;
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
