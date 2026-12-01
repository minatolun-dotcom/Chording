//! Chord recognition by template matching over chroma frames.

use super::ChordComplexity;
use crate::analysis::chroma::Chroma;
use crate::theory::ChordSegment;

const CONFIDENCE_THRESHOLD: f32 = 0.55;
/// Every template tone must reach this fraction of the strongest template tone.
/// This rejects single notes and root+fifth dyads that would otherwise score as
/// complete triads.
const COVERAGE_RATIO: f32 = 0.20;
/// Median-filter width, in frames, before merging labels into segments.
const SMOOTHING_WINDOW: usize = 5;
/// Segments shorter than this are folded into their neighbour.
const MIN_SEGMENT_SECONDS: f32 = 0.12;

/// Root names in chromatic order starting from C.
const ROOTS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

#[derive(Clone, Copy)]
struct Template {
    intervals: &'static [u8],
    suffix: &'static str,
}

/// The reference app's `basic_list` resource: major/minor triads, dominant and
/// major sevenths, diminished, augmented, suspended and half-diminished.
/// `Precise` adds the remaining extensions (sus2, sixths, minor sevenths).
const BASIC_TEMPLATES: [Template; 8] = [
    Template {
        intervals: &[0, 4, 7],
        suffix: "",
    },
    Template {
        intervals: &[0, 3, 7],
        suffix: "m",
    },
    Template {
        intervals: &[0, 4, 7, 10],
        suffix: "7",
    },
    Template {
        intervals: &[0, 4, 7, 11],
        suffix: "M7",
    },
    Template {
        intervals: &[0, 3, 6],
        suffix: "dim",
    },
    Template {
        intervals: &[0, 4, 8],
        suffix: "aug",
    },
    Template {
        intervals: &[0, 5, 7],
        suffix: "sus4",
    },
    Template {
        intervals: &[0, 3, 6, 10],
        suffix: "m7b5",
    },
];

const PRECISE_TEMPLATES: [Template; 12] = [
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
        suffix: "M7",
    },
    Template {
        intervals: &[0, 3, 7, 10],
        suffix: "m7",
    },
    Template {
        intervals: &[0, 4, 7, 10],
        suffix: "7",
    },
    Template {
        intervals: &[0, 2, 7],
        suffix: "sus2",
    },
    Template {
        intervals: &[0, 5, 7],
        suffix: "sus4",
    },
    Template {
        intervals: &[0, 3, 6],
        suffix: "dim",
    },
    Template {
        intervals: &[0, 4, 8],
        suffix: "aug",
    },
    Template {
        intervals: &[0, 4, 7, 9],
        suffix: "6",
    },
    Template {
        intervals: &[0, 3, 7, 9],
        suffix: "m6",
    },
    Template {
        intervals: &[0, 3, 6, 10],
        suffix: "m7b5",
    },
];

fn templates(complexity: ChordComplexity) -> &'static [Template] {
    match complexity {
        ChordComplexity::Basic => &BASIC_TEMPLATES,
        ChordComplexity::Precise => &PRECISE_TEMPLATES,
    }
}

/// Return the best chord label and its confidence for one frame.
fn classify_with(frame: &[f32; 12], templates: &[Template]) -> Option<(String, f32)> {
    let energy = frame.iter().map(|v| v * v).sum::<f32>().sqrt();
    if energy < 1e-6 {
        return None;
    }

    let mut candidates: Vec<(String, f32)> = Vec::new();
    for (root, root_name) in ROOTS.iter().enumerate() {
        for template in templates.iter() {
            let intervals: Vec<usize> = template
                .intervals
                .iter()
                .map(|i| (usize::from(*i) + root) % 12)
                .collect();
            let strongest = intervals
                .iter()
                .map(|index| frame[*index])
                .fold(0.0f32, f32::max);
            let weakest = intervals
                .iter()
                .map(|index| frame[*index])
                .fold(f32::INFINITY, f32::min);
            // A triad/dyad with a missing note is not a chord: require the
            // weakest required tone to carry a reasonable share of the energy.
            if strongest <= 0.0 || weakest < strongest * COVERAGE_RATIO {
                continue;
            }

            let score = intervals.iter().map(|index| frame[*index]).sum::<f32>()
                / (intervals.len() as f32).sqrt();
            candidates.push((format!("{root_name}{}", template.suffix), score));
        }
    }

    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (label, score) = candidates.first()?;
    if *score < CONFIDENCE_THRESHOLD {
        return None;
    }
    // Symmetric chords have several valid spellings (a sus2 from one root is a
    // sus4 from another). The stable sort keeps the lowest-root spelling rather
    // than dropping the frame, so the timeline shows a plausible label.
    Some((label.clone(), *score))
}

/// Majority label over a window, preserving `None` as a token so silence survives.
fn median_label(labels: &[Option<(String, f32)>], center: usize) -> Option<(String, f32)> {
    let start = center.saturating_sub(SMOOTHING_WINDOW / 2);
    let end = (center + SMOOTHING_WINDOW / 2 + 1).min(labels.len());
    let mut counts: Vec<(Option<&str>, usize, f32)> = Vec::new();
    for label in &labels[start..end] {
        let key = label.as_ref().map(|(name, _)| name.as_str());
        if let Some(entry) = counts.iter_mut().find(|(existing, _, _)| *existing == key) {
            entry.1 += 1;
            entry.2 = entry.2.max(label.as_ref().map_or(0.0, |(_, score)| *score));
        } else {
            counts.push((key, 1, label.as_ref().map_or(0.0, |(_, score)| *score)));
        }
    }
    counts
        .into_iter()
        .filter_map(|(name, count, confidence)| {
            name.map(|name| (name.to_string(), count, confidence))
        })
        .max_by_key(|(_, count, _)| *count)
        .filter(|(_, count, _)| *count * 2 > end - start)
        .map(|(name, _, confidence)| (name, confidence))
}

/// Detect chord segments with the default (precise) template set.
pub fn detect(chroma: &Chroma) -> Vec<ChordSegment> {
    detect_with(chroma, ChordComplexity::Precise)
}

/// Detect chord segments by classifying each chroma frame, smoothing labels,
/// merging runs, and dropping very short segments.
pub fn detect_with(chroma: &Chroma, complexity: ChordComplexity) -> Vec<ChordSegment> {
    let set = templates(complexity);
    let raw: Vec<Option<(String, f32)>> = chroma
        .frames
        .iter()
        .map(|frame| classify_with(frame, set))
        .collect();
    let labels: Vec<Option<(String, f32)>> = (0..raw.len())
        .map(|index| median_label(&raw, index))
        .collect();

    let mut segments: Vec<ChordSegment> = Vec::new();
    let mut previous: Option<String> = None;
    for (index, label) in labels.iter().enumerate() {
        let start = index as f32 * chroma.hop_seconds;
        let end = start + chroma.hop_seconds;
        match label {
            Some((label, confidence)) => {
                if previous.as_deref() == Some(label.as_str()) {
                    if let Some(segment) = segments.last_mut() {
                        segment.end = end;
                        segment.confidence = segment.confidence.max(*confidence);
                    }
                } else {
                    segments.push(ChordSegment {
                        start,
                        end,
                        chord: label.clone(),
                        confidence: *confidence,
                    });
                }
                previous = Some(label.clone());
            }
            None => previous = None,
        }
    }

    // Fold very short segments into the previous chord so the timeline does not
    // fill with one- and two-frame rows on real music.
    let mut merged: Vec<ChordSegment> = Vec::new();
    for segment in segments {
        let short = segment.end - segment.start < MIN_SEGMENT_SECONDS;
        if short {
            if let Some(previous) = merged.last_mut() {
                previous.end = previous.end.max(segment.end);
                previous.confidence = previous.confidence.max(segment.confidence);
            }
            continue;
        }
        merged.push(segment);
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::chroma::Chroma;

    fn major_frame(root: usize) -> [f32; 12] {
        let mut frame = [0.0f32; 12];
        for interval in [0, 4, 7] {
            frame[(root + interval) % 12] = 1.0;
        }
        let norm = frame.iter().map(|v| v * v).sum::<f32>().sqrt();
        frame.map(|value| value / norm)
    }

    #[test]
    fn every_detected_label_exists_in_the_dictionary() {
        let names: std::collections::HashSet<&str> = crate::dictionary::chords()
            .iter()
            .map(|chord| chord.name.as_str())
            .collect();
        for set in [&BASIC_TEMPLATES[..], &PRECISE_TEMPLATES[..]] {
            for root_name in ROOTS {
                for template in set {
                    let label = format!("{root_name}{}", template.suffix);
                    assert!(
                        names.contains(label.as_str()),
                        "detector label {label} is missing from the chord dictionary"
                    );
                }
            }
        }
    }

    #[test]
    fn complexity_controls_extended_labels() {
        let chroma = |intervals: &[usize], value: f32| {
            let mut frame = [0.0f32; 12];
            for interval in intervals {
                frame[*interval] = value;
            }
            let norm = frame.iter().map(|v| v * v).sum::<f32>().sqrt();
            Chroma {
                frames: vec![frame.map(|value| value / norm); 20],
                hop_seconds: 0.02,
            }
        };
        let label = |intervals: &[usize], complexity| {
            let frames = chroma(intervals, 1.0);
            detect_with(&frames, complexity)
                .first()
                .map(|segment| segment.chord.as_str().to_string())
        };

        // Both vocabularies know the reference app's basic chord types.
        assert_eq!(
            label(&[0, 4, 7, 11], ChordComplexity::Basic).as_deref(),
            Some("CM7")
        );
        assert_eq!(
            label(&[0, 4, 7, 11], ChordComplexity::Precise).as_deref(),
            Some("CM7")
        );

        // A sus2 is a sus4 from another root, so the basic vocabulary keeps a
        // valid sus4 spelling while the precise one can name it Csus2.
        assert_eq!(
            label(&[0, 2, 7], ChordComplexity::Precise).as_deref(),
            Some("Csus2")
        );
        assert_eq!(
            label(&[0, 2, 7], ChordComplexity::Basic).as_deref(),
            Some("Gsus4")
        );
        // Sixths are precise-only: basic falls back to the major triad.
        assert_eq!(
            label(&[0, 4, 7, 9], ChordComplexity::Precise).as_deref(),
            Some("C6")
        );
        assert_eq!(
            label(&[0, 4, 7, 9], ChordComplexity::Basic).as_deref(),
            Some("C")
        );
    }

    #[test]
    fn single_note_and_power_chord_are_not_chords() {
        let mut single = [0.0f32; 12];
        single[0] = 1.0;
        assert!(classify_with(&single, &PRECISE_TEMPLATES).is_none());

        let mut dyad = [0.0f32; 12];
        dyad[0] = 1.0;
        dyad[7] = 1.0;
        let norm = dyad.iter().map(|v| v * v).sum::<f32>().sqrt();
        let dyad = dyad.map(|value| value / norm);
        assert!(classify_with(&dyad, &PRECISE_TEMPLATES).is_none());
    }

    #[test]
    fn one_frame_flip_is_smoothed_away() {
        let c = major_frame(0);
        let g = major_frame(7);
        let mut frames = vec![c; 10];
        frames.push(g);
        frames.extend(vec![c; 10]);
        let chroma = Chroma {
            frames,
            hop_seconds: 0.02,
        };
        let segments = detect(&chroma);
        assert!(
            segments.iter().all(|segment| segment.chord == "C"),
            "segments were {:?}",
            segments
        );
    }

    #[test]
    fn seventh_chords_use_dictionary_names() {
        let mut frame = [0.0f32; 12];
        for interval in [0, 4, 7, 11] {
            frame[interval] = 1.0;
        }
        let norm = frame.iter().map(|v| v * v).sum::<f32>().sqrt();
        let frame = frame.map(|value| value / norm);
        assert_eq!(
            classify_with(&frame, &PRECISE_TEMPLATES).map(|(label, _)| label),
            Some("CM7".to_string())
        );
    }
}
