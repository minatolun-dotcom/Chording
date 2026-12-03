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

use chordai_core::analysis::analyze;
use chordai_core::audio::decode;

struct Song {
    file: &'static str,
    title: &'static str,
    key: &'static str,
    bpm: f32,
}

/// Published or independently checked key and tempo for each recording.
/// Tempos from the recordings themselves are used where the published value
/// differs from the arrangement that was downloaded.
const SONGS: [Song; 10] = [
    Song {
        file: "01-10000-reasons.m4a",
        title: "10,000 Reasons (Matt Redman)",
        key: "G",
        bpm: 72.8,
    },
    Song {
        file: "02-holy-forever.m4a",
        title: "Holy Forever (Chris Tomlin, album)",
        key: "C#",
        bpm: 71.8,
    },
    Song {
        file: "03-goodness-of-god.m4a",
        title: "Goodness of God (Bethel)",
        key: "G#",
        bpm: 63.0,
    },
    Song {
        file: "04-gratitude.m4a",
        title: "Gratitude (Brandon Lake, Chosen)",
        key: "B",
        // The chosen arrangement measures 75.3; the radio edit is faster.
        bpm: 75.3,
    },
    Song {
        file: "05-great-are-you-lord.m4a",
        title: "Great Are You Lord (All Sons & Daughters)",
        key: "A",
        bpm: 71.8,
    },
    Song {
        file: "06-worthy-of-it-all.m4a",
        title: "Worthy of It All (CeCe Winans)",
        key: "D",
        bpm: 70.8,
    },
    Song {
        file: "07-build-my-life.m4a",
        title: "Build My Life (Housefires)",
        key: "G",
        bpm: 69.8,
    },
    Song {
        file: "08-what-a-beautiful-name.m4a",
        title: "What a Beautiful Name (Hillsong)",
        key: "D",
        bpm: 68.0,
    },
    Song {
        file: "09-king-of-kings.m4a",
        title: "King of Kings (Hillsong)",
        key: "D",
        bpm: 68.0,
    },
    Song {
        file: "10-way-maker.m4a",
        title: "Way Maker (Sinach, live)",
        key: "B",
        bpm: 60.1,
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
        let analysis = analyze(&audio);
        let key = analysis.key.clone().unwrap_or_else(|| "—".to_string());
        let bpm = analysis.bpm.unwrap_or(0.0);
        let key_ok = key == song.key;
        let bpm_ok = tempo_matches(bpm, song.bpm);
        key_hits += usize::from(key_ok);
        tempo_hits += usize::from(bpm_ok);
        rows.push(format!(
            "{:<42} {:>3}  {:>6.1} BPM  (want {} / {:.1}){}",
            song.title,
            key,
            bpm,
            song.key,
            song.bpm,
            if key_ok && bpm_ok { "" } else { "  <-- check" }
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
                "{}: tempo {bpm:.1}, expected {:.1} (half/double accepted)",
                song.title, song.bpm
            ));
        }
    }

    println!("\nReal-recording benchmark");
    for row in &rows {
        println!("  {row}");
    }
    println!(
        "\n  keys {key_hits}/{}, tempos {tempo_hits}/{}\n",
        SONGS.len(),
        SONGS.len()
    );

    assert!(
        failures.is_empty(),
        "{} regression(s):\n{}\n",
        failures.len(),
        failures.join("\n")
    );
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
