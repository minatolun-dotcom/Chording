//! Key inference with Krumhansl–Schmuckler key-profile correlation.

use crate::analysis::chroma::Chroma;

const ROOTS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

const MAJOR_PROFILE: [f32; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];

const MINOR_PROFILE: [f32; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];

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
    best.map(|(key, _)| key)
}
