//! Chord recognition by template matching over chroma frames.

use crate::analysis::chroma::Chroma;
use crate::theory::ChordSegment;

const CONFIDENCE_THRESHOLD: f32 = 0.55;

/// Root names in chromatic order starting from C.
const ROOTS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

#[derive(Clone, Copy)]
struct Template {
    intervals: &'static [u8],
    suffix: &'static str,
}

const TEMPLATES: [Template; 5] = [
    Template {
        intervals: &[0, 4, 7],
        suffix: "",
    },
    Template {
        intervals: &[0, 3, 7],
        suffix: "m",
    },
    Template {
        intervals: &[0, 4, 7, 11],
        suffix: "maj7",
    },
    Template {
        intervals: &[0, 3, 7, 10],
        suffix: "m7",
    },
    Template {
        intervals: &[0, 4, 7, 10],
        suffix: "7",
    },
];

fn similarity(frame: &[f32; 12], intervals: &[u8]) -> f32 {
    let weight = 1.0 / (intervals.len() as f32).sqrt();
    intervals
        .iter()
        .map(|interval| frame[usize::from(*interval)] * weight)
        .sum()
}

/// Return the best chord label and its cosine confidence for one frame.
fn classify(frame: &[f32; 12]) -> Option<(String, f32)> {
    let energy = frame.iter().map(|v| v * v).sum::<f32>().sqrt();
    if energy < 1e-6 {
        return None;
    }

    let mut best: Option<(String, f32)> = None;
    for (root, root_name) in ROOTS.iter().enumerate() {
        for template in TEMPLATES.iter() {
            let intervals: Vec<u8> = template
                .intervals
                .iter()
                .map(|i| (usize::from(*i) + root) as u8 % 12)
                .collect();
            let score = similarity(frame, &intervals);
            let label = format!("{root_name}{}", template.suffix);
            if best
                .as_ref()
                .is_none_or(|(_, best_score)| score > *best_score)
            {
                best = Some((label, score));
            }
        }
    }

    best.filter(|(_, score)| *score >= CONFIDENCE_THRESHOLD)
}

/// Detect chord segments by classifying each chroma frame and merging runs.
pub fn detect(chroma: &Chroma) -> Vec<ChordSegment> {
    let mut segments: Vec<ChordSegment> = Vec::new();
    let mut previous: Option<String> = None;
    for (index, frame) in chroma.frames.iter().enumerate() {
        let start = index as f32 * chroma.hop_seconds;
        let end = start + chroma.hop_seconds;
        match classify(frame) {
            Some((label, confidence)) => {
                if previous.as_deref() == Some(label.as_str()) {
                    if let Some(segment) = segments.last_mut() {
                        segment.end = end;
                        segment.confidence = segment.confidence.max(confidence);
                    }
                } else {
                    segments.push(ChordSegment {
                        start,
                        end,
                        chord: label.clone(),
                        confidence,
                    });
                }
                previous = Some(label);
            }
            None => previous = None,
        }
    }
    segments
}
