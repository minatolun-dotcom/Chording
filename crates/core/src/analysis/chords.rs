//! Chord recognition by template matching over chroma frames.

use super::ChordComplexity;
use crate::analysis::chroma::Chroma;
use crate::analysis::tuning::{self, Tunables};
use crate::theory::ChordSegment;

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

/// Basic is what a player reads off a lead sheet: major and minor triads only.
/// Sevenths, suspensions and altered chords all collapse to their underlying
/// triad, which keeps the timeline free of `FM7` and `m7b5` on songs that are
/// simply F and C. `Precise` adds the extensions for people who want them.
const BASIC_TEMPLATES: [Template; 2] = [
    Template {
        intervals: &[0, 4, 7],
        suffix: "",
    },
    Template {
        intervals: &[0, 3, 7],
        suffix: "m",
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

/// The song's scale, used to break near-ties in favour of chords the key
/// actually contains.
#[derive(Clone, Copy)]
pub(crate) struct Key {
    pub(crate) root: usize,
    pub(crate) minor: bool,
}

impl Key {
    pub(crate) fn parse(label: &str) -> Option<Self> {
        let (name, minor) = match label.strip_suffix('m') {
            Some(name) => (name, true),
            None => (label, false),
        };
        let root = ROOTS.iter().position(|root| *root == name)?;
        Some(Self { root, minor })
    }

    /// How the scale treats this root.
    ///
    /// `None` means the root is outside the key. `Some(None)` means it is in
    /// the key but its quality is flexible (a minor key's subdominant, which
    /// is played major as often as minor). `Some(Some(minor))` is the expected
    /// triad quality.
    fn degree(&self, root: usize) -> Option<Option<bool>> {
        let degree = (root + 12 - self.root) % 12;
        match (self.minor, degree) {
            (false, 0) => Some(Some(false)),
            (false, 2 | 4 | 9) => Some(Some(true)),
            (false, 5 | 7) => Some(Some(false)),
            // The leading tone is diminished in the scale, so a plain major
            // triad there is a borrowed V/vi and allowed, but a minor triad on
            // it never is: that is how D#m appears in E major.
            (false, 11) => Some(Some(false)),
            (true, 0) => Some(Some(true)),
            (true, 3 | 8 | 10) => Some(Some(false)),
            // The dominant is major in tonal harmony; a natural-minor v is the
            // exception. Expecting major lets a power-chord V be spelled right.
            (true, 7) => Some(Some(false)),
            // Minor-key songs borrow the major IV (Dorian) as often as they
            // use the diatonic minor iv, so both qualities are allowed.
            (true, 5) => Some(None),
            (true, 2) => Some(None),
            _ => None,
        }
    }

    /// Evidence on top of the notes for the quality the key almost always
    /// uses on this degree. Only the minor key's dominant earns a bonus: its
    /// third is the leading tone, which a strummed power chord leaves out, and
    /// the scale's flattened seventh (from the melody or a neighbouring chord)
    /// otherwise outscores it.
    fn bonus(&self, root: usize, suffix: &str, tune: &Tunables) -> f32 {
        let degree = (root + 12 - self.root) % 12;
        if self.minor && degree == 7 && suffix.is_empty() {
            tune.dominant_major_bonus
        } else {
            0.0
        }
    }

    fn penalty(&self, root: usize, suffix: &str, frame: &[f32; 12], tune: &Tunables) -> f32 {
        let interval = (root + 12 - self.root) % 12;
        let penalty = match self.degree(root) {
            // The flat seventh (bVII) is the standard modal borrowing in major
            // keys (G major songs use F all the time). Keep it in the vocabulary
            // with a much lighter penalty so a clear F over an F bass is not
            // forced into Am or C.
            None if !self.minor && interval == 10 => tune.foreign_chord_penalty * 0.4,
            None => tune.foreign_chord_penalty,
            Some(Some(expected_minor)) if matches!(suffix, "" | "m") => {
                if expected_minor == (suffix == "m") {
                    0.0
                } else {
                    // The key's expected quality is only a tie-breaker. A
                    // secondary dominant (A major in F) spells its borrowed
                    // third clearly; do not bury it under the mismatch cost
                    // when the frame itself confirms the chord's own third.
                    let major_third = frame[(root + 4) % 12];
                    let minor_third = frame[(root + 3) % 12];
                    // Only a borrowed major chord (a secondary dominant in a
                    // major key, like A major in F) earns this relaxation.
                    // A minor chord on a major-key dominant stays penalised even
                    // when the melody colours its third flat (Gm in Cm).
                    let borrowed_major = expected_minor
                        && suffix.is_empty()
                        && major_third > minor_third * 1.25;
                    if borrowed_major {
                        tune.quality_mismatch_penalty * 0.25
                    } else {
                        tune.quality_mismatch_penalty
                    }
                }
            }
            Some(_) => 0.0,
        };
        if !self.minor && interval == 4 {
            penalty + tune.mediant_penalty
        } else {
            penalty
        }
    }
}

/// The part of a label after its root, e.g. `m7` in `C#m7`.
fn suffix_of(label: &str) -> &str {
    let mut end = label.chars().next().map_or(0, |ch| ch.len_utf8());
    if matches!(label.chars().nth(1), Some('#' | 'b')) {
        end += 1;
    }
    &label[end..]
}

/// How plain a chord label is: a triad first, then suspended or altered
/// triads, then labels that add a tone (sixths, sevenths). Used to break
/// near-ties in favour of the simpler reading.
fn simplicity(label: &str) -> u8 {
    match suffix_of(label) {
        "" | "m" => 0,
        "sus2" | "sus4" | "dim" | "aug" => 1,
        _ => 2,
    }
}

/// Return the best chord label and its confidence for one frame.
#[cfg(test)]
fn classify_with(frame: &[f32; 12], templates: &[Template]) -> Option<(String, f32)> {
    classify_in_key_tuned(frame, None, templates, None, &tuning::current())
}

#[cfg(test)]
fn classify_in_key(
    frame: &[f32; 12],
    bass: Option<&[f32; 12]>,
    templates: &[Template],
    key: Option<Key>,
) -> Option<(String, f32)> {
    classify_in_key_tuned(frame, bass, templates, key, &tuning::current())
}

fn classify_in_key_tuned(
    frame: &[f32; 12],
    bass: Option<&[f32; 12]>,
    templates: &[Template],
    key: Option<Key>,
    tune: &Tunables,
) -> Option<(String, f32)> {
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
            if strongest <= 0.0 || weakest < strongest * tune.coverage_ratio {
                continue;
            }

            let mut score = intervals.iter().map(|index| frame[*index]).sum::<f32>()
                / (intervals.len() as f32).sqrt();
            if let Some(bass) = bass {
                score += tune.bass_root_bonus * bass[root];
            }
            let label = format!("{root_name}{}", template.suffix);
            if let Some(key) = key {
                score -= key.penalty(root, template.suffix, frame, tune);
                score += key.bonus(root, template.suffix, tune);
            }
            candidates.push((label, score));
        }
    }

    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
    let best = candidates.first()?;
    // Within the margin, take the plainest label rather than the loudest one:
    // a triad plus one bleeding overtone should not read as a seventh.
    let floor = best.1 * (1.0 - tune.simplicity_margin);
    let (label, score) = candidates
        .iter()
        .take_while(|(_, score)| *score >= floor)
        .min_by_key(|(label, _)| simplicity(label))
        .unwrap_or(best);
    if *score < tune.confidence_threshold {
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
    detect_with_key(chroma, complexity, None)
}

/// Like [`detect_with`], with the song's key available to resolve near-ties.
pub fn detect_with_key(
    chroma: &Chroma,
    complexity: ChordComplexity,
    key: Option<&str>,
) -> Vec<ChordSegment> {
    let tune = tuning::current();
    let set = templates(complexity);
    let key = key.and_then(Key::parse);
    let raw: Vec<Option<(String, f32)>> = chroma
        .frames
        .iter()
        .enumerate()
        .map(|(index, _)| {
            classify_in_key_tuned(
                &chroma.chord_frame(index),
                chroma.bass.get(index),
                set,
                key,
                &tune,
            )
        })
        .collect();
    let labels: Vec<Option<(String, f32)>> = (0..raw.len())
        .map(|index| median_label(&raw, index))
        .collect();

    let mut segments: Vec<ChordSegment> = Vec::new();
    let mut previous: Option<String> = None;
    for (index, label) in labels.iter().enumerate() {
        let start = chroma.frame_time(index);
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
    resolve_supertonic_to_dominant(&mut merged, chroma, key);
    apply_bass_roots(&mut merged, chroma, &tune);
    merged
}

/// Value of a frame-rate novelty curve at a time, linearly interpolated.
fn novelty_at(novelty: &[f32], chroma: &Chroma, time: f32) -> f32 {
    let frame = (time - chroma.center_offset) / chroma.hop_seconds;
    let low = frame.floor().max(0.0) as usize;
    if low >= novelty.len() {
        return 0.0;
    }
    let high = (frame.ceil().max(0.0) as usize).min(novelty.len() - 1);
    let weight = (frame - frame.floor()).clamp(0.0, 1.0);
    novelty[low] * (1.0 - weight) + novelty[high] * weight
}

/// Move each chord boundary onto the harmonic change nearest its beat.
///
/// The beat grid is a straight line through the whole song; real recordings
/// breathe around it, so late in a song a change can sit an eighth of a beat
/// off the line. The chord label belongs where the harmony actually changes,
/// so snap a boundary to the strongest novelty peak within a small window of
/// its grid time. A boundary only moves when the peak is clearly stronger
/// than the grid point, so a flat passage keeps the beat-grid position.
fn snap_boundaries_to_harmony(segments: &mut [ChordSegment], chroma: &Chroma, period: f32) {
    if segments.len() < 2
        || chroma.frames.is_empty()
        || chroma.hop_seconds <= 0.0
        || !period.is_finite()
        || period <= 0.0
    {
        return;
    }
    let novelty = super::tempo::harmonic_novelty(chroma);
    if novelty.is_empty() {
        return;
    }
    let window = period * 0.2;
    // Keep every segment at least half of its shortest allowed run so a snap
    // can never make a segment collapse or cross its neighbour.
    let min_gap = period * 0.25;
    for index in 1..segments.len() {
        let grid = segments[index].start;
        let earliest = (grid - window).max(segments[index - 1].start + min_gap);
        let latest = (grid + window).min(segments[index].end - min_gap);
        if earliest >= latest {
            continue;
        }
        let grid_value = novelty_at(&novelty, chroma, grid);
        let mut best_time = grid.clamp(earliest, latest);
        let mut best_value = grid_value;
        let steps = 24;
        for step in 0..=steps {
            let time = earliest + (latest - earliest) * step as f32 / steps as f32;
            let value = novelty_at(&novelty, chroma, time);
            if value > best_value {
                best_value = value;
                best_time = time;
            }
        }
        if best_value > grid_value * 1.08 && best_value > 0.02 {
            segments[index - 1].end = best_time;
            segments[index].start = best_time;
        }
    }
}

/// In a major key, a supertonic minor bar whose dominant is just as loud is
/// the dominant bar heard through the previous chord. The V root is not a
/// chord tone of ii, so real energy there means the V is what is playing;
/// Viva la Vida's E<flat> bar rings the previous D<flat> and the melody's
/// B<flat>, which spells B<flat>m even though the bar is E<flat>.
fn resolve_supertonic_to_dominant(
    segments: &mut Vec<ChordSegment>,
    chroma: &Chroma,
    key: Option<Key>,
) {
    let Some(key) = key else {
        return;
    };
    if key.minor {
        return;
    }
    let supertonic = (key.root + 2) % 12;
    let dominant = (key.root + 7) % 12;
    let dominant_third = (dominant + 4) % 12;
    let mut changed = false;
    for segment in segments.iter_mut() {
        if suffix_of(&segment.chord) != "m" || root_of_label(&segment.chord) != Some(supertonic) {
            continue;
        }
        let Some(full) = mean_band(
            &chroma.frames,
            chroma.hop_seconds,
            chroma.center_offset,
            segment.start,
            segment.end,
        ) else {
            continue;
        };
        // The V root must be sounding, and its major third too: a song in
        // C minor read as its relative major has a loud F, but the A natural
        // that would make it F major is not there.
        if full[dominant] >= full[supertonic] * 0.8 && full[dominant_third] >= full[dominant] * 0.35
        {
            segment.chord = ROOTS[dominant].to_string();
            changed = true;
        }
    }
    if changed {
        let mut merged: Vec<ChordSegment> = Vec::with_capacity(segments.len());
        for segment in segments.drain(..) {
            if let Some(previous) = merged.last_mut()
                && previous.chord == segment.chord
            {
                previous.end = segment.end;
                previous.confidence = previous.confidence.max(segment.confidence);
                continue;
            }
            merged.push(segment);
        }
        *segments = merged;
    }
}

/// Mean of a chroma band over a time window, or `None` when the window is
/// empty or the band was not computed.
fn mean_band(
    frames: &[[f32; 12]],
    hop_seconds: f32,
    center_offset: f32,
    start: f32,
    end: f32,
) -> Option<[f32; 12]> {
    if frames.is_empty() || hop_seconds <= 0.0 {
        return None;
    }
    let first = (((start - center_offset) / hop_seconds).floor().max(0.0)) as usize;
    let last = (((end - center_offset) / hop_seconds).ceil().max(0.0) as usize).min(frames.len());
    if first >= last {
        return None;
    }
    let mut mean = [0.0f32; 12];
    for frame in &frames[first..last] {
        for (slot, value) in mean.iter_mut().zip(frame) {
            *slot += value;
        }
    }
    for value in &mut mean {
        *value /= (last - first) as f32;
    }
    Some(mean)
}

/// Mean low-band chroma over a segment, or `None` when there is no bass data or
/// the segment falls outside it.
fn mean_bass(chroma: &Chroma, start: f32, end: f32) -> Option<[f32; 12]> {
    mean_band(
        &chroma.bass,
        chroma.hop_seconds,
        chroma.center_offset,
        start,
        end,
    )
}

/// Root pitch class of a label such as `C#m`.
fn root_of_label(label: &str) -> Option<usize> {
    let suffix = suffix_of(label);
    let name = label.get(..label.len().checked_sub(suffix.len())?)?;
    ROOTS.iter().position(|root| *root == name)
}

/// Time-weighted chord roots from a keyless pass. The key detector uses this
/// only to check whether the chosen tonic is really sounding: the average
/// chroma blurs the tonic with the other scale tones, while the chord roots
/// say which triads the song rests on. Frames are classified without bass so
/// an 808 or kick on the tonic cannot inflate its mass.
pub(crate) fn root_histogram(
    chroma: &Chroma,
    complexity: ChordComplexity,
) -> ([f32; 12], [f32; 12]) {
    let tune = tuning::current();
    let set = templates(complexity);
    let mut roots = [0.0f32; 12];
    let mut minor = [0.0f32; 12];
    let mut total = 0.0f32;
    for frame in &chroma.frames {
        let Some((label, confidence)) = classify_in_key_tuned(frame, None, set, None, &tune) else {
            continue;
        };
        let Some(root) = root_of_label(&label) else {
            continue;
        };
        roots[root] += confidence;
        if suffix_of(&label) == "m" {
            minor[root] += confidence;
        }
        total += confidence;
    }
    if total > 0.0 {
        for value in &mut roots {
            *value /= total;
        }
        for value in &mut minor {
            *value /= total;
        }
    }
    (roots, minor)
}

/// Use the bass to resolve relative major/minor pairs.
///
/// The harmonic templates cannot separate B from G#m when the F# is weak or
/// buried: both share B and D#, and the singer often supplies the G#. The
/// bassist plays the chord root, so a plain minor bar whose relative major
/// dominates the low band is relabeled as that major. A genuine G#m with G# in
/// the bass keeps its label, and inversions still win on the harmonic score
/// unless the bass strongly says otherwise.
fn apply_bass_roots(segments: &mut Vec<ChordSegment>, chroma: &Chroma, tune: &Tunables) {
    if chroma.bass.is_empty() {
        return;
    }
    for segment in segments.iter_mut() {
        if suffix_of(&segment.chord) != "m" {
            continue;
        }
        let Some(root) = root_of_label(&segment.chord) else {
            continue;
        };
        let major = (root + 3) % 12;
        let Some(bass) = mean_bass(chroma, segment.start, segment.end) else {
            continue;
        };
        if bass[major] >= tune.relative_major_bass_floor
            && bass[major] > bass[root] * tune.relative_major_bass_ratio
        {
            segment.chord = ROOTS[major].to_string();
        }
    }

    // Relabeling can make neighbours identical; merge them so the timeline
    // does not show the same chord twice in a row.
    let mut merged: Vec<ChordSegment> = Vec::with_capacity(segments.len());
    for segment in segments.drain(..) {
        if let Some(previous) = merged.last_mut()
            && previous.chord == segment.chord
        {
            previous.end = segment.end;
            previous.confidence = previous.confidence.max(segment.confidence);
            continue;
        }
        merged.push(segment);
    }
    *segments = merged;
}

/// Beats per bar assumed when the caller does not pass a metre.
const BEATS_PER_BAR: i64 = 4;
/// Every chord is held for at least this many beats: half a bar in 4/4. This is
/// the harmonic-rhythm floor that keeps passing tones out of the timeline.
const MIN_CHORD_BEATS: i64 = 2;

/// Switch cost for a beat position in the given metre.
///
/// The tuned 4/4 costs put the changes on beat 1 (free) and beat 3 (cheap).
/// In 3/4 there is no half-bar beat: the bar line is free and beats 2 and 3
/// are both weak, with the last beat doubled from the 4/4 weak fourth.
fn metric_change_cost(tune: &Tunables, meter: usize, beat: i64) -> f32 {
    let position = beat.rem_euclid(meter.max(1) as i64) as usize;
    match meter {
        4 => tune.change_cost[position.min(3)],
        3 => match position {
            0 => tune.change_cost[0],
            1 => tune.change_cost[1],
            _ => tune.change_cost[3],
        },
        _ => tune.change_cost[position % tune.change_cost.len()],
    }
}

/// How strongly one beat's evidence supports `label`, as a share of all the
/// confidence collected for that beat. Beats with no evidence are neutral.
fn label_share(weights: &[(String, f32)], total: f32, label: &str) -> f32 {
    if total <= 0.0 {
        return 0.0;
    }
    weights
        .iter()
        .find(|(name, _)| name == label)
        .map_or(0.0, |(_, weight)| weight / total)
}

/// Detect chords quantised to the beat grid, with a harmonic-rhythm model.
///
/// Each beat collects the confidence of every frame label inside it, then a
/// Viterbi pass picks one chord per beat. Switching costs depend on the beat's
/// metric position, so changes land on beat 1 (free) or beat 3 (cheap) and the
/// weak beats only change when the evidence is overwhelming. Runs shorter than
/// half a bar are folded into the neighbour with more evidence, so a passing
/// chord never becomes a timeline entry.
///
/// `beat_phase` should be the first downbeat when one is known
/// ([`super::tempo::detect_downbeat`]); passing any other beat still works but
/// its metric positions are arbitrary. Audio before the first downbeat is
/// decoded as a pickup bar rather than being folded into beat one.
pub fn detect_with_grid(
    chroma: &Chroma,
    complexity: ChordComplexity,
    bpm: f32,
    beat_phase: f32,
) -> Vec<ChordSegment> {
    detect_with_grid_key(chroma, complexity, bpm, beat_phase, None)
}

/// Like [`detect_with_grid`], with the song's key available to resolve near-ties.
pub fn detect_with_grid_key(
    chroma: &Chroma,
    complexity: ChordComplexity,
    bpm: f32,
    beat_phase: f32,
    key: Option<&str>,
) -> Vec<ChordSegment> {
    detect_with_grid_key_meter(
        chroma,
        complexity,
        bpm,
        beat_phase,
        key,
        BEATS_PER_BAR as usize,
    )
}

/// Like [`detect_with_grid_key`], with the detected beats per bar.
pub fn detect_with_grid_key_meter(
    chroma: &Chroma,
    complexity: ChordComplexity,
    bpm: f32,
    beat_phase: f32,
    key: Option<&str>,
    beats_per_bar: usize,
) -> Vec<ChordSegment> {
    let beats_per_bar = beats_per_bar.max(1) as i64;
    let period = 60.0 / bpm;
    if chroma.frames.is_empty() || !period.is_finite() || period <= 0.0 {
        return Vec::new();
    }

    let tune = tuning::current();
    let set = templates(complexity);
    let key = key.and_then(Key::parse);
    let raw: Vec<Option<(String, f32)>> = chroma
        .frames
        .iter()
        .enumerate()
        .map(|(index, _)| {
            classify_in_key_tuned(
                &chroma.chord_frame(index),
                chroma.bass.get(index),
                set,
                key,
                &tune,
            )
        })
        .collect();
    let labels: Vec<Option<(String, f32)>> = (0..raw.len())
        .map(|index| median_label(&raw, index))
        .collect();

    let duration = chroma.duration();
    // Keep the phase as given: wrapping it into one beat would move the index
    // origin by a whole number of beats and with it every metric position.
    let phase = beat_phase;
    // The grid is a lattice: with a downbeat later than zero the song opens
    // with a pickup bar, which is decoded as its own beats (index < 0) instead
    // of being merged into the downbeat and smearing the first chord.
    let first_beat = ((0.0 - phase) / period).floor() as i64;
    let last_beat = ((duration - phase) / period).floor() as i64;
    let beat_count = (last_beat - first_beat + 1).max(1) as usize;
    let mut weights: Vec<Vec<(String, f32)>> = vec![Vec::new(); beat_count];
    let mut totals = vec![0.0f32; beat_count];
    for (index, label) in labels.iter().enumerate() {
        let Some((name, confidence)) = label else {
            continue;
        };
        let time = chroma.frame_time(index);
        let beat =
            (((time - phase) / period).floor() as i64 - first_beat).clamp(0, beat_count as i64 - 1);
        let entry = &mut weights[beat as usize];
        match entry.iter_mut().find(|(existing, _)| existing == name) {
            Some((_, weight)) => *weight += confidence,
            None => entry.push((name.clone(), *confidence)),
        }
        totals[beat as usize] += confidence;
    }

    let mut names: Vec<String> = weights
        .iter()
        .flatten()
        .map(|(name, _)| name.clone())
        .collect();
    names.sort();
    names.dedup();
    if names.is_empty() {
        return Vec::new();
    }

    // Viterbi over beats: emission = how little a beat supports a label,
    // transition = metric switch cost. The previous beat's chord is kept when
    // two readings are close, which removes most one-beat flicker here.
    let mut cost: Vec<f32> = names
        .iter()
        .map(|name| 1.0 - label_share(&weights[0], totals[0], name))
        .collect();
    let mut back: Vec<Vec<usize>> = vec![(0..names.len()).collect()];
    for beat in 1..weights.len() {
        let metric = metric_change_cost(
            &tune,
            beats_per_bar as usize,
            first_beat + beat as i64,
        );
        let mut next = vec![0.0f32; names.len()];
        let mut from = vec![0usize; names.len()];
        for (index, name) in names.iter().enumerate() {
            let mut best = (f32::INFINITY, 0usize);
            for (previous, previous_cost) in cost.iter().enumerate() {
                let switch = if previous == index {
                    0.0
                } else {
                    tune.switch_cost + metric
                };
                let candidate = previous_cost + switch;
                if candidate < best.0 {
                    best = (candidate, previous);
                }
            }
            next[index] = best.0 + 1.0 - label_share(&weights[beat], totals[beat], name);
            from[index] = best.1;
        }
        cost = next;
        back.push(from);
    }

    let last_beat = weights.len() - 1;
    let mut chosen = vec![0usize; weights.len()];
    chosen[last_beat] = cost
        .iter()
        .enumerate()
        .fold((0usize, f32::INFINITY), |best, (index, value)| {
            if *value < best.1 {
                (index, *value)
            } else {
                best
            }
        })
        .0;
    for beat in (1..=last_beat).rev() {
        chosen[beat - 1] = back[beat][chosen[beat]];
    }

    struct Run {
        chord: String,
        first: i64,
        last: i64,
        support: f32,
        confidence: f32,
    }

    let mut runs: Vec<Run> = Vec::new();
    for (beat, index) in chosen.iter().enumerate() {
        let chord = names[*index].clone();
        let share = label_share(&weights[beat], totals[beat], &chord);
        match runs.last_mut() {
            Some(run) if run.chord == chord => {
                run.last = beat as i64;
                run.support += share;
                run.confidence = run.confidence.max(share);
            }
            _ => runs.push(Run {
                chord,
                first: beat as i64,
                last: beat as i64,
                support: share,
                confidence: share,
            }),
        }
    }

    // Hold every chord for at least half a bar. A shorter run is absorbed by
    // the neighbour with more evidence, then adjacent duplicates are merged.
    while runs.len() > 1 {
        let Some(index) = runs
            .iter()
            .position(|run| run.last - run.first + 1 < MIN_CHORD_BEATS)
        else {
            break;
        };
        let run = runs.remove(index);
        let target = if index == 0 {
            0
        } else if index == runs.len() {
            runs.len() - 1
        } else if runs[index - 1].support >= runs[index].support {
            index - 1
        } else {
            index
        };
        let target_run = &mut runs[target];
        target_run.first = target_run.first.min(run.first);
        target_run.last = target_run.last.max(run.last);
        target_run.support += run.support;
        target_run.confidence = target_run.confidence.max(run.confidence);

        let mut cursor = 0;
        while cursor + 1 < runs.len() {
            if runs[cursor].chord == runs[cursor + 1].chord {
                let next = runs.remove(cursor + 1);
                runs[cursor].last = next.last;
                runs[cursor].support += next.support;
                runs[cursor].confidence = runs[cursor].confidence.max(next.confidence);
            } else {
                cursor += 1;
            }
        }
    }

    let mut segments = Vec::with_capacity(runs.len());
    for run in runs {
        let start = (phase + (first_beat + run.first) as f32 * period).max(0.0);
        let end = (phase + (first_beat + run.last + 1) as f32 * period).min(duration);
        if end <= start {
            continue;
        }
        segments.push(ChordSegment {
            start,
            end,
            chord: run.chord,
            confidence: run.confidence.max(tune.confidence_threshold),
        });
    }

    // The grid can begin on a partial beat before zero, so a count-in or intro
    // fill sometimes decodes as a chord of its own for under half a bar. Fold
    // that fragment into the first real chord; on the test recording it was a
    // stray F in E major at 0:00. A genuine opening chord lasts at least half
    // a bar and is untouched.
    if segments.len() > 1 && segments[0].end < period * MIN_CHORD_BEATS as f32 {
        let opening = segments.remove(0);
        segments[0].start = opening.start;
        segments[0].confidence = segments[0].confidence.max(opening.confidence);
    }
    snap_boundaries_to_harmony(&mut segments, chroma, period);
    resolve_supertonic_to_dominant(&mut segments, chroma, key);
    apply_bass_roots(&mut segments, chroma, &tune);
    segments
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::chroma::Chroma;

    fn major_frame(root: usize) -> [f32; 12] {
        triad_frame(root, [0, 4, 7])
    }

    fn minor_frame(root: usize) -> [f32; 12] {
        triad_frame(root, [0, 3, 7])
    }

    fn triad_frame(root: usize, intervals: [usize; 3]) -> [f32; 12] {
        let mut frame = [0.0f32; 12];
        for interval in intervals {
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
                side: Vec::new(),
                bass: Vec::new(),
                hop_seconds: 0.02,
                center_offset: 0.0,
            }
        };
        let label = |intervals: &[usize], complexity| {
            let frames = chroma(intervals, 1.0);
            detect_with(&frames, complexity)
                .first()
                .map(|segment| segment.chord.as_str().to_string())
        };

        // Basic is triads only: an added seventh or sixth is reported as the
        // underlying major triad, never as a compound label.
        assert_eq!(
            label(&[0, 4, 7, 11], ChordComplexity::Basic).as_deref(),
            Some("C")
        );
        assert_eq!(
            label(&[0, 4, 7, 11], ChordComplexity::Precise).as_deref(),
            Some("CM7")
        );

        // A sus2 is a sus4 from another root; precise can name it, basic
        // collapses it to the major triad whose third it displaces.
        assert_eq!(
            label(&[0, 2, 7], ChordComplexity::Precise).as_deref(),
            Some("Csus2")
        );
        assert_eq!(label(&[0, 2, 7], ChordComplexity::Basic), None);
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
    fn bass_root_separates_b_from_g_sharp_minor() {
        // B major (B D# F#) and G#m (G# B D#) share two notes: with all four
        // sounding equally, only the bass can say which chord is being played.
        let mut frame = [0.0f32; 12];
        for interval in [11, 3, 6, 8] {
            frame[interval] = 1.0;
        }
        let norm = frame.iter().map(|v| v * v).sum::<f32>().sqrt();
        let frame = frame.map(|value| value / norm);

        let mut bass = [0.0f32; 12];
        bass[11] = 1.0;
        assert_eq!(
            classify_in_key(&frame, Some(&bass), &BASIC_TEMPLATES, None).map(|(label, _)| label),
            Some("B".to_string())
        );

        let mut bass = [0.0f32; 12];
        bass[8] = 1.0;
        assert_eq!(
            classify_in_key(&frame, Some(&bass), &BASIC_TEMPLATES, None).map(|(label, _)| label),
            Some("G#m".to_string())
        );
    }

    #[test]
    fn a_rootless_tonic_is_not_named_as_the_mediant() {
        // Build My Life's G chord with a weak G, a strong B and D from the
        // guitar voicing, and an F# bleeding over from the next D chord. The
        // Bm template fits those notes, but the song is in G and the mediant
        // must not outrank the tonic it is standing in for.
        let mut frame = [0.0f32; 12];
        frame[7] = 0.30; // G
        frame[11] = 1.0; // B
        frame[2] = 1.0; // D
        frame[6] = 0.35; // F#
        let norm = frame.iter().map(|value| value * value).sum::<f32>().sqrt();
        let frame = frame.map(|value| value / norm);

        let key = Key::parse("G");
        let label = classify_in_key(&frame, None, &BASIC_TEMPLATES, key).map(|(label, _)| label);
        assert_eq!(label.as_deref(), Some("G"));
    }

    #[test]
    fn minor_key_dominant_is_named_major_not_minor() {
        // Crazy's fourth bar is a strummed Gsus4 resolving to G: G and D are
        // loud, the leading tone B is faint and the scale's B<flat> bleeds in
        // from the melody. The key says the dominant is major, so the bar is G,
        // not Gm, and the flat-seventh chord must not take it either.
        let mut frame = [0.0f32; 12];
        frame[7] = 0.52; // G
        frame[11] = 0.25; // B, the faint major third
        frame[2] = 1.0; // D
        frame[10] = 0.47; // B<flat>, bleed from the key
        frame[0] = 0.23; // C, the suspended fourth
        let norm = frame.iter().map(|value| value * value).sum::<f32>().sqrt();
        let frame = frame.map(|value| value / norm);
        let key = Key::parse("Cm");
        let label = classify_in_key(&frame, None, &BASIC_TEMPLATES, key).map(|(label, _)| label);
        assert_eq!(label.as_deref(), Some("G"));
    }

    #[test]
    fn a_supertonic_bar_with_a_loud_dominant_is_the_dominant() {
        // Viva la Vida's chorus bar is E<flat>, but the previous D<flat> and
        // the melody's B<flat> ring through it, so the chroma fits B<flat>m
        // (B<flat> D<flat> F). The E<flat> root is just as loud, and a V root
        // is not a tone of ii, so the bar has to come back as E<flat>.
        let mut frame = [0.0f32; 12];
        frame[1] = 1.0; // D<flat>
        frame[10] = 0.97; // B<flat>
        frame[3] = 0.91; // E<flat>
        frame[5] = 0.62; // F
        frame[7] = 0.42; // G, E<flat>'s major third
        frame[8] = 0.78; // A<flat>
        let norm = frame.iter().map(|value| value * value).sum::<f32>().sqrt();
        let frame = frame.map(|value| value / norm);
        let chroma = Chroma {
            frames: repeated(frame, 120),
            side: Vec::new(),
            bass: Vec::new(),
            hop_seconds: 0.02,
            center_offset: 0.0,
        };
        let segments =
            detect_with_grid_key(&chroma, ChordComplexity::Basic, 120.0, 0.0, Some("G#"));
        assert_eq!(segments[0].chord, "D#", "segments were {segments:?}");
        assert!(
            segments.iter().all(|segment| segment.chord != "A#m"),
            "segments were {segments:?}"
        );
    }

    #[test]
    fn bass_relative_major_resolves_g_sharp_minor() {
        // G# B D# with the bass on B is B major with a strong G# in the vocal;
        // the same notes with the bass on G# really are G#m.
        let frames = repeated(minor_frame(8), 100);
        let mut b_bass = [0.0f32; 12];
        b_bass[11] = 1.0;
        let chroma = Chroma {
            frames: frames.clone(),
            side: Vec::new(),
            bass: vec![b_bass; 100],
            hop_seconds: 0.02,
            center_offset: 0.0,
        };
        let segments = detect_with_grid(&chroma, ChordComplexity::Basic, 120.0, 0.0);
        assert_eq!(segments[0].chord, "B", "segments were {segments:?}");

        let mut g_bass = [0.0f32; 12];
        g_bass[8] = 1.0;
        let chroma = Chroma {
            frames,
            side: Vec::new(),
            bass: vec![g_bass; 100],
            hop_seconds: 0.02,
            center_offset: 0.0,
        };
        let segments = detect_with_grid(&chroma, ChordComplexity::Basic, 120.0, 0.0);
        assert_eq!(segments[0].chord, "G#m", "segments were {segments:?}");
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
            side: Vec::new(),
            bass: Vec::new(),
            hop_seconds: 0.02,
            center_offset: 0.0,
        };
        let segments = detect(&chroma);
        assert!(
            segments.iter().all(|segment| segment.chord == "C"),
            "segments were {:?}",
            segments
        );
    }

    fn chroma_of(frames: Vec<[f32; 12]>, hop_seconds: f32) -> Chroma {
        Chroma {
            frames,
            side: Vec::new(),
            bass: Vec::new(),
            hop_seconds,
            center_offset: 0.0,
        }
    }

    fn repeated(frame: [f32; 12], count: usize) -> Vec<[f32; 12]> {
        vec![frame; count]
    }

    #[test]
    fn one_beat_chord_is_folded_into_its_neighbour() {
        // 120 BPM at a 20 ms hop: 25 frames per beat. C for two beats, a
        // one-beat G passing chord, then C again. The G must not survive:
        // a chord that short is not something a player can change to.
        let mut frames = repeated(major_frame(0), 50);
        frames.extend(repeated(major_frame(7), 25));
        frames.extend(repeated(major_frame(0), 50));
        let segments = detect_with_grid(
            &chroma_of(frames, 0.02),
            ChordComplexity::Precise,
            120.0,
            0.0,
        );
        assert!(
            segments.iter().all(|segment| segment.chord == "C"),
            "segments were {:?}",
            segments
        );
    }

    #[test]
    fn half_bar_chord_changes_are_kept_on_the_grid() {
        // Two bars: C for four beats, G for four beats. The change belongs on
        // a downbeat, so it survives and both segments start on beat boundaries.
        let mut frames = repeated(major_frame(0), 100);
        frames.extend(repeated(major_frame(7), 100));
        let segments = detect_with_grid(
            &chroma_of(frames, 0.02),
            ChordComplexity::Precise,
            120.0,
            0.0,
        );
        let chords: Vec<&str> = segments
            .iter()
            .map(|segment| segment.chord.as_str())
            .collect();
        assert_eq!(chords, ["C", "G"]);
        assert!((segments[0].start - 0.0).abs() < 1e-4);
        assert!((segments[1].start - 2.0).abs() < 1e-4);
    }

    #[test]
    fn half_bar_alternation_survives_on_the_downbeat_grid() {
        // A ii-V per bar, two beats each, on a grid anchored to the downbeat.
        // A change on beat 3 is real harmony and must survive, unlike a
        // one-beat passing tone.
        let mut frames = repeated(minor_frame(2), 60); // Dm for two beats
        frames.extend(repeated(major_frame(7), 60)); // G for two beats
        frames.extend(repeated(minor_frame(2), 60));
        frames.extend(repeated(major_frame(7), 60));
        frames.extend(repeated(major_frame(0), 60));
        let segments = detect_with_grid(
            &chroma_of(frames, 0.02),
            ChordComplexity::Precise,
            100.0,
            0.0,
        );
        let chords: Vec<&str> = segments
            .iter()
            .map(|segment| segment.chord.as_str())
            .collect();
        assert!(
            segments.len() >= 4,
            "half-bar harmony collapsed: {chords:?}"
        );
        assert!(chords.contains(&"Dm"), "chords were {chords:?}");
        assert!(chords.contains(&"G"), "chords were {chords:?}");
        // Every change is on the downbeat or on beat 3.
        for segment in segments.iter().skip(1) {
            let beat = segment.start / 0.6;
            assert!(
                (beat - beat.round()).abs() < 1e-3 && beat.round() as i64 % 2 == 0,
                "change at beat {beat} is not on the bar or half-bar"
            );
        }
    }

    #[test]
    fn chord_changes_snap_to_the_beat_phase() {
        // A beat phase of 0.25 s at 120 BPM puts the downbeat on 0.25, 0.75,
        // 1.25 s… and the emitted change on a beat, not on a frame boundary.
        let mut frames = repeated(major_frame(0), 100);
        frames.extend(repeated(major_frame(7), 100));
        let segments = detect_with_grid(
            &chroma_of(frames, 0.02),
            ChordComplexity::Precise,
            120.0,
            0.25,
        );
        assert!(segments.len() >= 2, "segments were {:?}", segments);
        let change = segments[1].start;
        let beats = (change - 0.25) / 0.5;
        assert!(
            (beats - beats.round()).abs() < 1e-3,
            "change at {change}s is not on a beat"
        );
    }

    #[test]
    fn a_bleeding_overtone_does_not_turn_a_triad_into_a_seventh() {
        // C E G plus a weak B: the seventh scores almost as well as the triad,
        // so the plainer reading has to win.
        let mut frame = [0.0f32; 12];
        for interval in [0, 4, 7] {
            frame[interval] = 1.0;
        }
        frame[11] = 0.35;
        let norm = frame.iter().map(|v| v * v).sum::<f32>().sqrt();
        let frame = frame.map(|value| value / norm);
        assert_eq!(
            classify_with(&frame, &PRECISE_TEMPLATES).map(|(label, _)| label),
            Some("C".to_string())
        );
    }

    #[test]
    fn a_real_seventh_still_wins() {
        // All four tones present and equal: a conflation this strong is
        // harmony, not bleed, so the seventh survives the simplicity rule.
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
