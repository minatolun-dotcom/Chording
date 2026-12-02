//! Beat-grid chord decoding against band-like mixes and real recordings.
//!
//! The regression tests below pin the harmonic rhythm on a synthetic mix with
//! strummed chords, bass and drums. `tune_chord_rhythm` is the measurement
//! harness used to choose the switch costs; it is `#[ignore]`d because it only
//! prints. Point it at any decoded recording:
//!
//! ```text
//! CHORDAI_TUNE_AUDIO=/tmp/song.wav cargo test -p chordai-core --test tune -- --ignored --nocapture
//! ```

use chordai_core::analysis::{ChordComplexity, analyze, analyze_with, chords, chroma};
use chordai_core::audio::{Audio, decode, from_pcm};

const RATE: u32 = 44_100;

/// Deterministic white noise, so repeated runs measure the same mix.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// MIDI note number for a chord/root name such as `C4`, `F#`, `Bb3`.
fn midi(name: &str) -> f32 {
    let mut chars = name.chars();
    let letter = chars.next().expect("note name");
    let mut semitone = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        other => panic!("unknown note {other}"),
    };
    let mut octave = 4;
    for ch in chars {
        match ch {
            '#' | 's' => semitone += 1,
            'b' | 'f' => semitone -= 1,
            digit => octave = digit.to_digit(10).expect("octave"),
        }
    }
    (octave * 12 + semitone) as f32
}

fn frequency(note: f32) -> f32 {
    440.0 * 2f32.powf((note - 69.0) / 12.0)
}

/// Semitone offsets above the root for the triads used by the mixes.
fn quality(chord: &str) -> [u32; 3] {
    let mut chars = chord.chars().skip(1);
    let mut minor = false;
    if matches!(chars.clone().next(), Some('#' | 'b')) {
        chars.next();
    }
    if chars.next() == Some('m') && !chord.ends_with("dim") {
        minor = true;
    }
    if minor { [0, 3, 7] } else { [0, 4, 7] }
}

fn root_of(chord: &str) -> f32 {
    let mut cut = chord.chars().next().map_or(0, |ch| ch.len_utf8());
    if matches!(chord.chars().nth(1), Some('#' | 'b')) {
        cut += 1;
    }
    midi(&chord[..cut])
}

/// Render a band-like mix: strummed chords, a bass line and a drum kit.
///
/// `progression` is a list of `(chord, beats)` so a test can put a change on a
/// weak beat on purpose.
fn mix(progression: &[(&str, u32)], bpm: f32) -> Audio {
    let beat = 60.0 / bpm;
    let total_beats: u32 = progression.iter().map(|(_, beats)| beats).sum();
    let seconds = total_beats as f32 * beat + 1.0;
    let count = (RATE as f32 * seconds) as usize;
    let mut samples = vec![0.0f32; count];
    let mut noise = Noise(0x1234_5678);

    // Expand the progression into one chord per beat.
    let mut beats: Vec<&str> = Vec::new();
    for (chord, length) in progression {
        beats.extend(std::iter::repeat_n(*chord, *length as usize));
    }

    for (index, sample) in samples.iter_mut().enumerate() {
        let time = index as f32 / RATE as f32;
        let beat_index = (time / beat) as usize;
        let Some(&chord) = beats.get(beat_index) else {
            continue;
        };
        let in_beat = time - beat_index as f32 * beat;
        let bar_beat = beat_index % 4;
        let root = root_of(chord);
        let mut value = 0.0;

        // Strummed chord: a fresh attack on every beat, decaying over it.
        for (offset_index, offset) in quality(chord).iter().enumerate() {
            let start = offset_index as f32 * 0.012;
            let local = (in_beat - start).max(0.0);
            let envelope = (0.35 * (-5.0 * local).exp()).max(0.0);
            value += envelope
                * (time * 2.0 * std::f32::consts::PI * frequency(root + 12.0 + *offset as f32))
                    .sin();
        }
        // Bass root, one octave down, with its own pluck.
        value += 0.45
            * (-4.0 * in_beat).exp()
            * (time * 2.0 * std::f32::consts::PI * frequency(root - 12.0)).sin();

        // Kick on 1 and 3, snare on 2 and 4, hats on eighths.
        if bar_beat == 0 || bar_beat == 2 {
            let envelope = (-18.0 * in_beat).exp();
            value += 0.6 * envelope * (2.0 * std::f32::consts::PI * 55.0 * in_beat).sin();
        }
        if bar_beat == 1 || bar_beat == 3 {
            let local = in_beat.min(0.12);
            value += 0.35 * (-40.0 * local).exp() * noise.next();
        }
        let eighth = (in_beat / (beat / 2.0)) as usize;
        let hat_start = eighth as f32 * beat / 2.0;
        let hat_local = (in_beat - hat_start).max(0.0);
        value += 0.12 * (-90.0 * hat_local).exp() * noise.next();

        *sample = value.clamp(-1.0, 1.0);
    }
    from_pcm(samples, RATE)
}

fn report(name: &str, audio: &Audio, expected: Option<&[(&str, u32)]>) {
    let complexity = match std::env::var("CHORDAI_TUNE_COMPLEXITY").as_deref() {
        Ok("basic") => ChordComplexity::Basic,
        _ => ChordComplexity::Precise,
    };
    let analysis = analyze_with(audio, complexity);
    let bpm = analysis.bpm.unwrap_or(0.0);
    let beat = 60.0 / bpm;
    let grid = match (analysis.bpm, analysis.beat_phase) {
        (Some(bpm), phase) => chords::detect_with_grid(
            &chroma::compute(audio),
            complexity,
            bpm,
            phase.unwrap_or(0.0),
        ),
        _ => Vec::new(),
    };
    let raw_frames = chords::detect_with(&chroma::compute(audio), complexity);
    let frame_based = raw_frames.len();
    println!("\n=== {name} ===");
    println!(
        "duration {:.1}s  bpm {:.1}  key {:?}  segments {} (frame-based {}, grid {})",
        analysis.duration,
        bpm,
        analysis.key,
        analysis.segments.len(),
        frame_based,
        grid.len()
    );
    for segment in &analysis.segments {
        println!(
            "  [{:6.2} - {:6.2}] {:<6} conf {:.2}  beat {:.2}",
            segment.start,
            segment.end,
            segment.chord,
            segment.confidence,
            (segment.start - analysis.beat_phase.unwrap_or(0.0)) / beat
        );
    }
    if std::env::var("CHORDAI_TUNE_RAW").is_ok() {
        println!(
            "  raw: {}",
            raw_frames
                .iter()
                .map(|segment| format!("{:.1}-{:.1}:{}", segment.start, segment.end, segment.chord))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    if let Some(expected) = expected {
        // The mix starts on beat zero, so the true chord is a function of
        // time alone. Compare each detected segment against the chord that
        // actually sounds across most of it: that is immune to a beat-phase
        // error, which only moves boundaries.
        let mut truth: Vec<&str> = Vec::new();
        for (chord, length) in expected {
            truth.extend(std::iter::repeat_n(*chord, *length as usize));
        }
        let want_at = |time: f32| truth.get((time / beat) as usize).copied().unwrap_or("-");
        let mut matches = 0;
        for segment in &analysis.segments {
            let mut counts: Vec<(&str, usize)> = Vec::new();
            let steps = 20;
            for step in 0..steps {
                let time = segment.start
                    + (segment.end - segment.start) * (step as f32 + 0.5) / steps as f32;
                let want = want_at(time);
                match counts.iter_mut().find(|(name, _)| *name == want) {
                    Some((_, count)) => *count += 1,
                    None => counts.push((want, 1)),
                }
            }
            let majority = counts
                .into_iter()
                .max_by_key(|(_, count)| *count)
                .map(|(name, _)| name)
                .unwrap_or("-");
            if majority == segment.chord {
                matches += 1;
            } else {
                println!(
                    "  [{:.2}-{:.2}] want {majority}, got {}",
                    segment.start, segment.end, segment.chord
                );
            }
        }
        let true_changes = truth.windows(2).filter(|pair| pair[0] != pair[1]).count() + 1;
        let bar = beat * 4.0;
        println!(
            "segments {}/{} true  label accuracy {matches}/{}  changes/bar {:.2}",
            analysis.segments.len(),
            true_changes,
            analysis.segments.len(),
            analysis.segments.len() as f32 / (analysis.duration / bar).max(1.0)
        );
    } else {
        let bar = beat * 4.0;
        println!(
            "changes/bar {:.2}  min length {:.2}s",
            analysis.segments.len() as f32 / (analysis.duration / bar).max(1.0),
            analysis
                .segments
                .iter()
                .map(|segment| segment.end - segment.start)
                .fold(f32::INFINITY, f32::min)
        );
    }
}

/// One chord per bar is the shape almost every song has: the decoder must not
/// split a bar into a chord change.
#[test]
fn one_chord_per_bar_survives_the_mix() {
    let folk = [
        ("C", 4),
        ("G", 4),
        ("Am", 4),
        ("F", 4),
        ("C", 4),
        ("G", 4),
        ("F", 4),
        ("C", 4),
    ];
    let analysis = analyze(&mix(&folk, 100.0));
    let chords: Vec<&str> = analysis
        .segments
        .iter()
        .map(|segment| segment.chord.as_str())
        .collect();
    assert_eq!(chords, ["C", "G", "Am", "F", "C", "G", "F", "C"]);
    assert_eq!(analysis.key.as_deref(), Some("C"));
}

/// The downbeat is found from harmony, so changes land on bar lines even when
/// the onset phase sits a beat away from the true bar.
#[test]
fn chord_changes_land_on_detected_downbeats() {
    let folk = [
        ("C", 4),
        ("G", 4),
        ("Am", 4),
        ("F", 4),
        ("C", 4),
        ("G", 4),
        ("F", 4),
        ("C", 4),
    ];
    let analysis = analyze(&mix(&folk, 100.0));
    let beat = 60.0 / analysis.bpm.expect("tempo");
    let bar = beat * 4.0;
    let phase = analysis.beat_phase.expect("downbeat");

    // The mix starts on a downbeat, so the chosen phase must sit on its bar
    // grid (any bar is a valid representative).
    let offset = phase.rem_euclid(bar);
    let distance = offset.min(bar - offset);
    assert!(distance < 0.12, "downbeat {phase}s is off the bar grid");

    for segment in analysis.segments.iter().skip(1) {
        let position = (segment.start - phase) / beat;
        assert!(
            (position / 4.0 - (position / 4.0).round()).abs() < 0.01,
            "chord change at beat {position} is not a downbeat"
        );
    }
}

/// Half-bar harmony has to stay: a change on beat 3 is something a player can
/// follow, unlike the one-beat flicker the decoder used to emit.
#[test]
fn half_bar_changes_survive_the_mix() {
    let progression = [("C", 4), ("G", 2), ("D", 2), ("Am", 4)];
    let analysis = analyze(&mix(&progression, 100.0));
    let chords: Vec<&str> = analysis
        .segments
        .iter()
        .map(|segment| segment.chord.as_str())
        .collect();
    assert_eq!(
        chords.len(),
        4,
        "expected one segment per chord, got {chords:?}"
    );
    assert_eq!(chords[0], "C");
    assert_eq!(chords[3], "Am");
    assert!(chords.iter().any(|chord| chord.starts_with('D')));
    // Nothing may be shorter than the half-bar floor.
    let beat = 60.0 / analysis.bpm.expect("tempo");
    for segment in &analysis.segments {
        assert!(
            segment.end - segment.start >= beat * 1.5,
            "{:?} is shorter than half a bar",
            segment
        );
    }
}

/// A D-major worship loop must not grow a Dm. The parallel minor is what a
/// blurred third used to produce: the tonic's major third was read as a minor
/// one, so the key's own tonic came back as a chord the song never plays.
#[test]
fn major_song_does_not_grow_a_minor_tonic() {
    let worship = [
        ("D", 4),
        ("A", 4),
        ("Bm", 4),
        ("G", 4),
        ("D", 4),
        ("A", 4),
        ("Bm", 4),
        ("G", 4),
    ];
    let analysis = analyze(&mix(&worship, 96.0));
    assert_eq!(analysis.key.as_deref(), Some("D"));
    let chords: Vec<&str> = analysis
        .segments
        .iter()
        .map(|segment| segment.chord.as_str())
        .collect();
    assert!(!chords.contains(&"Dm"), "chords were {chords:?}");
    assert!(chords.contains(&"Bm"), "chords were {chords:?}");
}

/// A B-major loop with the same shape: the key profile must not slide a fifth
/// to F# major, which shares most of the notes and used to happen on real
/// recordings transposed into B.
#[test]
fn key_does_not_slide_to_the_dominant() {
    let worship = [
        ("B", 4),
        ("F#", 4),
        ("G#m", 4),
        ("E", 4),
        ("B", 4),
        ("F#", 4),
        ("G#m", 4),
        ("E", 4),
    ];
    let analysis = analyze(&mix(&worship, 96.0));
    assert_eq!(analysis.key.as_deref(), Some("B"));
}

#[test]
#[ignore = "measurement harness, run with --ignored --nocapture"]
fn tune_chord_rhythm() {
    // A plain folk loop, one chord per bar: the shape almost every song has.
    let folk = [
        ("C", 4),
        ("G", 4),
        ("Am", 4),
        ("F", 4),
        ("C", 4),
        ("G", 4),
        ("F", 4),
        ("C", 4),
    ];
    // The same loop with a half-bar change on the second bar, the way a
    // chorus lifts: C | G D | Am | F.
    let lifted = [
        ("C", 4),
        ("G", 2),
        ("D", 2),
        ("Am", 4),
        ("F", 4),
        ("C", 4),
        ("G", 2),
        ("D", 2),
        ("Am", 4),
        ("F", 4),
    ];

    // Two chords per bar: a ii-V loop. This must survive, it is a real
    // harmonic rhythm, not noise.
    let jazzy = [("Dm", 2), ("G", 2), ("Dm", 2), ("G", 2), ("C", 4)];

    for bpm in [88.0f32, 100.0, 124.0] {
        report(
            &format!("synth folk {bpm} bpm"),
            &mix(&folk, bpm),
            Some(&folk),
        );
    }
    report("synth lifted 100 bpm", &mix(&lifted, 100.0), Some(&lifted));
    report("synth ii-V 100 bpm", &mix(&jazzy, 100.0), Some(&jazzy));

    if let Ok(path) = std::env::var("CHORDAI_TUNE_AUDIO") {
        match decode(std::path::Path::new(&path)) {
            Ok(audio) => report(&format!("real: {path}"), &audio, None),
            Err(err) => println!("could not decode {path}: {err}"),
        }
    }
}
