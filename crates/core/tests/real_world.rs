//! Regression benchmark on real worship recordings.
//!
//! The audio is not checked in (it is copyrighted and large). Fetch it with
//! `scripts/fetch-real-recordings.sh`, then run:
//!
//! ```text
//! cargo test -p chordai-core --test real_world -- --ignored --nocapture
//! ```
//!
//! `CHORDAI_REAL_DIR` overrides the fixture directory. Tempo is accepted at
//! half or double time because a live arrangement can honestly read either
//! way; key must match exactly.

use std::path::PathBuf;

use chordai_core::analysis::{ChordComplexity, analyze_with};
use chordai_core::audio::decode;

struct Song {
    file: &'static str,
    title: &'static str,
    key: &'static str,
    bpm: Option<f32>,
    genre: &'static str,
    /// Chords that actually appear in the recording. Slash basses are ignored:
    /// only the triad's root and quality are scored.
    chords: &'static [&'static str],
}

/// Published or independently checked key and tempo for each recording.
/// Tempos from the recordings themselves are used where the published value
/// differs from the arrangement that was downloaded.
const SONGS: [Song; 10] = [
    Song {
        file: "01-10000-reasons.m4a",
        title: "10,000 Reasons (Matt Redman)",
        key: "G",
        bpm: Some(72.8),
        genre: "Worship",
        chords: &["G", "C", "D", "Em", "Am"],
    },
    Song {
        file: "02-holy-forever.m4a",
        title: "Holy Forever (Chris Tomlin, album)",
        key: "C#",
        bpm: Some(71.8),
        genre: "Worship",
        chords: &["C#", "G#", "A#m", "F#"],
    },
    Song {
        file: "03-goodness-of-god.m4a",
        title: "Goodness of God (Bethel)",
        key: "G#",
        bpm: Some(63.0),
        genre: "Worship",
        chords: &["G#", "C#", "D#", "Fm", "A#m"],
    },
    Song {
        file: "04-gratitude.m4a",
        title: "Gratitude (Brandon Lake, Chosen)",
        key: "B",
        // The chosen arrangement measures 75.3; the radio edit is faster.
        bpm: Some(75.3),
        genre: "Worship",
        chords: &["B", "F#", "G#m", "E"],
    },
    Song {
        file: "05-great-are-you-lord.m4a",
        title: "Great Are You Lord (All Sons & Daughters)",
        key: "A",
        bpm: Some(71.8),
        genre: "Worship",
        chords: &["A", "D", "E", "F#m"],
    },
    Song {
        file: "06-worthy-of-it-all.m4a",
        title: "Worthy of It All (CeCe Winans)",
        key: "D",
        bpm: Some(70.8),
        genre: "Worship",
        chords: &["D", "A", "Bm", "G"],
    },
    Song {
        file: "07-build-my-life.m4a",
        title: "Build My Life (Housefires)",
        key: "G",
        bpm: Some(69.8),
        genre: "Worship",
        chords: &["G", "C", "D", "Em", "Am"],
    },
    Song {
        file: "08-what-a-beautiful-name.m4a",
        title: "What a Beautiful Name (Hillsong)",
        key: "D",
        bpm: Some(68.0),
        genre: "Worship",
        chords: &["D", "A", "Bm", "G"],
    },
    Song {
        file: "09-king-of-kings.m4a",
        title: "King of Kings (Hillsong)",
        key: "D",
        bpm: Some(68.0),
        genre: "Worship",
        chords: &["D", "G", "A", "Bm"],
    },
    Song {
        file: "10-way-maker.m4a",
        title: "Way Maker (Sinach, live)",
        key: "B",
        bpm: Some(60.1),
        genre: "Worship",
        chords: &["B", "E", "F#", "G#m"],
    },
];

fn fixture_dir() -> PathBuf {
    std::env::var_os("CHORDAI_REAL_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/real"))
}

/// True when `detected` is the reference tempo, or its half/double reading.
fn tempo_matches(detected: f32, reference: f32) -> bool {
    let ratio = detected / reference;
    [1.0, 2.0, 0.5]
        .iter()
        .any(|target| (ratio / target - 1.0).abs() <= 0.035)
}

#[test]
#[ignore = "needs the real recordings; fetch them with scripts/fetch-real-recordings.sh"]
fn real_recordings_regression() {
    let dir = fixture_dir();
    let mut rows = Vec::new();
    let mut failures = Vec::new();
    let mut key_hits = 0;
    let mut tempo_hits = 0;
    let mut chord_total = 0.0;

    for song in &SONGS {
        let path = dir.join(song.file);
        if !path.exists() {
            panic!(
                "missing {}. Run scripts/fetch-real-recordings.sh or set CHORDAI_REAL_DIR.",
                path.display()
            );
        }
        let audio = decode(&path).unwrap_or_else(|err| {
            panic!("could not decode {}: {err}", path.display());
        });
        // The app ships the Basic vocabulary, so the benchmark must exercise
        // exactly that pipeline for chords, key and tempo.
        let analysis = analyze_with(&audio, ChordComplexity::Basic);
        let key = analysis.key.clone().unwrap_or_else(|| "—".to_string());
        let bpm = analysis.bpm.unwrap_or(0.0);
        let key_ok = key == song.key;
        let bpm_ok = song
            .bpm
            .is_none_or(|reference| tempo_matches(bpm, reference));
        let checked_tempo = song.bpm.is_some();
        key_hits += usize::from(key_ok);
        if checked_tempo {
            tempo_hits += usize::from(bpm_ok);
        }
        let want_bpm = song
            .bpm
            .map_or_else(|| "—".to_string(), |value| format!("{value:.1}"));
        rows.push(format!(
            "{:<42} {:>3}  {:>6.1} BPM  {:>10}  (want {} / {}){}",
            song.title,
            key,
            bpm,
            song.genre,
            song.key,
            want_bpm,
            if key_ok && bpm_ok { "" } else { "  <-- check" }
        ));
        let (covered, total, unexpected) = chord_accuracy(&analysis.segments, song.chords);
        let share = if total > 0.0 { covered / total } else { 0.0 };
        chord_total += share;
        rows.push(format!(
            "    chords {:>5.1}%  basic: {}\n    unexpected: {}",
            share * 100.0,
            chord_summary(&analysis.segments),
            if unexpected.is_empty() {
                "none".to_string()
            } else {
                unexpected.join(", ")
            }
        ));
        if !key_ok {
            failures.push(format!(
                "{}: key {key}, expected {}. Chords: {}",
                song.title,
                song.key,
                chord_summary(&analysis.segments)
            ));
        }
        if !bpm_ok {
            failures.push(format!(
                "{}: tempo {bpm:.1}, expected {:?} (half/double accepted)",
                song.title, song.bpm
            ));
        }
        // A song's own chords should cover nearly all of its timeline. The
        // floor is deliberately loose: the palette names the chords the song
        // uses, not every passing tone in a live arrangement.
        if share < 0.85 {
            failures.push(format!(
                "{}: only {:.1}% of the chord timeline is in the song's palette; {}",
                song.title,
                share * 100.0,
                if unexpected.is_empty() {
                    "no foreign chords reported".to_string()
                } else {
                    unexpected.join(", ")
                }
            ));
        }
    }

    println!("\nReal-recording benchmark");
    for row in &rows {
        println!("  {row}");
    }
    let tempo_checked = SONGS.iter().filter(|song| song.bpm.is_some()).count();
    println!(
        "\n  keys {key_hits}/{}, tempos {tempo_hits}/{}, chord coverage {:.1}%\n",
        SONGS.len(),
        tempo_checked,
        chord_total / SONGS.len() as f32 * 100.0
    );
    assert!(
        chord_total / SONGS.len() as f32 >= 0.94,
        "chord coverage fell below 94%"
    );

    assert!(
        failures.is_empty(),
        "{} regression(s):\n{}\n",
        failures.len(),
        failures.join("\n")
    );
}

/// Share of the chord timeline that lands on a chord the song really plays,
/// plus the foreign labels that took the most time.
fn chord_accuracy(
    segments: &[chordai_core::theory::ChordSegment],
    palette: &[&str],
) -> (f32, f32, Vec<String>) {
    let mut covered = 0.0;
    let mut total = 0.0;
    let mut foreign: Vec<(String, f32)> = Vec::new();
    for segment in segments {
        // Silence intro/outro is labelled "N" and is not a foreign chord.
        if segment.chord == "N" {
            continue;
        }
        let seconds = (segment.end - segment.start).max(0.0);
        total += seconds;
        if palette.contains(&segment.chord.as_str()) {
            covered += seconds;
        } else if let Some((_, sum)) = foreign.iter_mut().find(|(name, _)| *name == segment.chord) {
            *sum += seconds;
        } else {
            foreign.push((segment.chord.clone(), seconds));
        }
    }
    foreign.sort_by(|a, b| b.1.total_cmp(&a.1));
    let unexpected = foreign
        .into_iter()
        .filter(|(_, seconds)| *seconds >= 2.0)
        .take(5)
        .map(|(name, seconds)| format!("{name} {seconds:.0}s"))
        .collect();
    (covered, total, unexpected)
}

fn chord_summary(segments: &[chordai_core::theory::ChordSegment]) -> String {
    let mut totals: Vec<(String, f32)> = Vec::new();
    for segment in segments {
        let seconds = (segment.end - segment.start).max(0.0);
        if let Some((_, total)) = totals.iter_mut().find(|(name, _)| *name == segment.chord) {
            *total += seconds;
        } else {
            totals.push((segment.chord.clone(), seconds));
        }
    }
    totals.sort_by(|a, b| b.1.total_cmp(&a.1));
    totals
        .into_iter()
        .take(8)
        .map(|(name, seconds)| format!("{name} {seconds:.0}s"))
        .collect::<Vec<_>>()
        .join(", ")
}
