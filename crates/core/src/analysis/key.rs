//! Key inference by correlating the chroma with a I–IV–V key profile.

use crate::analysis::chords::{self, Key};
use crate::analysis::chroma::Chroma;
use crate::analysis::tuning;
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
    let tune = tuning::current();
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
    // The key is a property of the whole mix, not of the wide instruments, so
    // the side-channel vocal discount is left out of this pass.
    let mono_only = Chroma {
        side: Vec::new(),
        ..chroma.clone()
    };
    let segments =
        chords::detect_with_grid_key(&mono_only, complexity, bpm, bar_phase.unwrap_or(0.0), None);
    let opening_key = segments
        .iter()
        .find(|segment| segment.end - segment.start >= 5.0 && segment.start < duration * 0.25)
        .and_then(|segment| {
            Key::parse(&segment.chord).map(|chord| (chord, segment.end - segment.start))
        });
    let mut root = base.root;
    // A very strong chroma correlation is stronger evidence than a long intro:
    // "What a Beautiful Name" opens on a sustained A but is unmistakably D
    // major (0.96) because of its G naturals. Only let the opening chord
    // overturn a key the chroma is unsure about.
    let chroma_is_sure = confidence >= tune.chroma_sure_confidence;

    // A song can open on a long chord that is not its tonic (an intro on the
    // dominant or subdominant) and then settle elsewhere. The chroma and the
    // opening chord both point at that first chord, so the key stays wrong for
    // the whole song. The chord the song ends on is the strongest remaining
    // cue: arrangements almost always resolve home. Only accept it when it is
    // sustained, materially present, and more of the song than the current
    // tonic; a tie or a short outro chord leaves the key alone.
    const ENDING_MIN_SECONDS: f32 = 4.0;
    // A narrow margin let a misdetected final chord flip the key
    // (Let's Stay Together is F major but ends on a noisy Gm reading).
    let mut root_seconds = [0.0f32; 12];
    let mut chorded_seconds = 0.0f32;
    for segment in &segments {
        let seconds = (segment.end - segment.start).max(0.0);
        if let Some(chord) = Key::parse(&segment.chord) {
            root_seconds[chord.root] += seconds;
            chorded_seconds += seconds;
        }
    }
    // An unsure chroma read can settle on the relative major of a minor-key
    // loop even though the song opens on its minor tonic (Shape of You starts
    // on C#m but correlates best with A). When the very first chord is minor
    // and occupies a real share of the song, trust it over a borderline
    // correlation. A minor chord that only appears later is left alone.
    let mut minor_tonic_from_opening = false;
    let mut opening_minor_root = None;
    if confidence < tune.opening_minor_confidence
        && root == base.root
        && let Some(first) = segments.first()
        && first.start < 2.0
        && first.end - first.start >= 1.5
        && let Some(chord) = Key::parse(&first.chord)
        && chord.minor
        && chord.root != base.root
        && root_seconds[chord.root] >= chorded_seconds * tune.opening_minor_share
    {
        root = chord.root;
        opening_minor_root = Some(chord.root);
        minor_tonic_from_opening = true;
    }

    // Only after the chord evidence has had its say: a long opening chord on
    // another root can still correct a key the chroma is unsure about.
    if !chroma_is_sure
        && !minor_tonic_from_opening
        && let Some((chord, opening_seconds)) = opening_key
        && chord.root != base.root
        && roots[chord.root] > 0.15
        && (roots[base.root] < 0.12 || opening_seconds >= 10.0)
    {
        // Either the chosen tonic is barely played, or the song opens with a
        // long chord on another root. That root is the key the song rests on.
        root = chord.root;
    }

    let mut relative_minor_ending = false;
    if chorded_seconds > 0.0
        && let Some(ending) = segments.iter().rev().find(|segment| {
            // An ending chord has to be near the end. Without this a song
            // whose second half is decoded in short pieces can donate a long
            // mid-song chord as its "ending" (Shape of You's intro), and that
            // chord then overrides the key.
            segment.end - segment.start >= ENDING_MIN_SECONDS && segment.start >= duration * 0.80
        })
        && let Some(ending_key) = Key::parse(&ending.chord)
    {
        let share = root_seconds[ending_key.root] / chorded_seconds;
        // Overriding a confident chroma key needs overwhelming chord evidence,
        // not a narrow margin: "What a Beautiful Name" ends on a long G but is
        // D major throughout. A genuinely wrong key usually has the ending
        // chord dominating the whole song, far beyond this margin.
        let margin = if chroma_is_sure {
            tune.ending_margin * 2.0
        } else {
            tune.ending_margin
        };
        if ending_key.root != root
            && share >= tune.ending_min_share
            && root_seconds[ending_key.root] >= root_seconds[root] * margin
        {
            root = ending_key.root;
        }
        // Pop and rock songs in a minor key often spend most of their time on
        // the relative major (Wake Me Up sits on D but is B minor). A final
        // chord on the relative minor is the arrangement resolving home.
        if !base.minor
            && ending_key.minor
            && ending_key.root == (base.root + 9) % 12
            && share >= tune.ending_min_share
        {
            root = ending_key.root;
            relative_minor_ending = true;
        }
    }

    // A pop or rock loop can sit equally well on a major key and its relative
    // minor: the two share every scale note, and the relative major often gets
    // more airtime (Wonderwall spends most of its bars on A but resolves to
    // F# minor). The outro breaks the tie: if the last bars settle on the
    // relative-minor root clearly more than on the major tonic, the song is
    // minor. Requiring a real share of the outro keeps a single stray chord
    // from flipping an otherwise major song.
    let mut relative_minor_tonic = false;
    if !chroma_is_sure && !base.minor && chorded_seconds > 0.0 {
        let tail_start = duration * 0.90;
        let mut tail_seconds = [0.0f32; 12];
        let mut tail_total = 0.0f32;
        for segment in &segments {
            let seconds = (segment.end - segment.start.max(tail_start)).max(0.0);
            if seconds > 0.0
                && let Some(chord) = Key::parse(&segment.chord)
            {
                tail_seconds[chord.root] += seconds;
                tail_total += seconds;
            }
        }
        let relative = (base.root + 9) % 12;
        // The relative minor has to own the outro, not merely appear in it.
        // A tie (Let's Stay Together's final D and A) is not a resolution.
        let tied = tail_seconds
            .iter()
            .enumerate()
            .any(|(index, seconds)| index != relative && *seconds >= tail_seconds[relative] - 1.0);
        if tail_total > 0.0
            && !tied
            && root_seconds[relative] >= chorded_seconds * tune.relative_minor_share
            && tail_seconds[relative] >= tail_total * tune.relative_minor_tail_share
            && tail_seconds[relative] >= tail_seconds[base.root] * 1.5
        {
            root = relative;
            relative_minor_tonic = true;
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
    let opening_chord = opening_key.map(|(chord, _)| chord);
    // A bass line can be nearly silent in a sparse arrangement; two equally
    // tiny low-band values are noise, not a minor third. Only read the bass
    // when it carries real energy, and otherwise trust the full chroma.
    let low_is_clear = low_minor.max(low_major) >= 0.02;
    // A sparse loop can keep its tonic chord quiet enough that both the bass
    // and the averaged chroma prefer the parallel major (an Fm i-iv-VI vamp
    // reads F major). The chords still spell the mode: a minor key builds
    // chords on its minor third and its minor sixth (the iv and VI of
    // i-iv-VI), while the major third is no louder than the minor third.
    // Requiring both degrees to carry real time keeps a borrowed bIII in a
    // genuinely major song from flipping it.
    let minor_from_chord_degrees = !base.minor
        && confidence < tune.minor_degrees_confidence
        && minor_share >= tune.minor_degrees_chord_share
        && minor_chord_degrees(
            root_seconds[(root + 3) % 12] / chorded_seconds.max(f32::EPSILON),
            root_seconds[(root + 8) % 12] / chorded_seconds.max(f32::EPSILON),
            full_minor,
            full_major,
        );
    let minor = if relative_minor_ending
        || relative_minor_tonic
        || (minor_tonic_from_opening && opening_minor_root == Some(root))
        || minor_from_chord_degrees
    {
        true
    } else if root == base.root
        && let Some(chord) = opening_chord
        && chord.root == base.root
        && full_major <= full_minor * tune.opening_quality_max_ratio
    {
        // The song opens on its tonic: the sustained opening chord is the
        // cleanest statement of its quality. Do not let a mislabelled minor
        // opening chord overrule a chroma that clearly hears the major third.
        chord.minor
    } else if low_is_clear
        && (low_minor > low_major * tune.low_band_minor_ratio
            || minor_share > tune.minor_share_high)
        && full_major <= full_minor * tune.low_band_quality_max_ratio
    {
        true
    } else if low_is_clear
        && (low_major > low_minor * tune.low_band_minor_ratio || minor_share < tune.minor_share_low)
    {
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

/// Whether a song's chords spell a minor tonic that the chroma read as major.
///
/// Both minor-key degrees (b3 and b6) have to be real chords, not one passing
/// borrowed chord, and the major third can be at most half again as loud as
/// the minor third in the average chroma. Together they describe a i-iv-VI
/// loop whose tonic triad is too quiet to win the scale correlation on its own.
fn minor_chord_degrees(
    minor_third_share: f32,
    minor_sixth_share: f32,
    full_minor: f32,
    full_major: f32,
) -> bool {
    const MIN_DEGREE_SHARE: f32 = 0.025;
    const MAX_MAJOR_THIRD_ADVANTAGE: f32 = 1.5;
    minor_third_share >= MIN_DEGREE_SHARE
        && minor_sixth_share >= MIN_DEGREE_SHARE
        && full_major < full_minor * MAX_MAJOR_THIRD_ADVANTAGE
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

#[cfg(test)]
mod tests {
    use super::minor_chord_degrees;

    #[test]
    fn a_minor_loop_with_both_minor_degrees_is_minor() {
        // F as the tonic, with Ab (b3) and Db (b6) chords and a weak major
        // third: an Fm i-iv-VI vamp.
        assert!(minor_chord_degrees(0.04, 0.04, 0.15, 0.20));
    }

    #[test]
    fn one_borrowed_minor_degree_does_not_flip_a_major_song() {
        assert!(!minor_chord_degrees(0.01, 0.09, 0.10, 0.30));
    }

    #[test]
    fn a_loud_major_third_keeps_the_major_reading() {
        assert!(!minor_chord_degrees(0.04, 0.04, 0.10, 0.35));
    }
}
