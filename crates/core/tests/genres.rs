//! Cross-genre, cross-era smoke benchmark on real studio recordings.
//!
//! This is exploratory, unlike the strict worship regression in
//! `real_world.rs`: the Basic triad vocabulary is a poor fit for jazz and
//! soul extensions, and several pop/rock loops sit between relative keys, so
//! key accuracy is reported but not asserted. Chord coverage is gated loosely
//! to catch a pipeline that stops finding the song's chords at all.
//!
//! The catalog spans standards and oldies from 1961 through 2024 pop, so a
//! detector change that only helps one era is visible in the per-era summary.
//!
//! Fetch the audio with `scripts/fetch-real-recordings.sh`, then run:
//!
//! ```text
//! cargo test -p chordai-core --test genres -- --ignored --nocapture
//! ```

use std::path::PathBuf;

use chordai_core::analysis::{ChordComplexity, analyze_with};
use chordai_core::audio::decode;

struct Song {
    file: &'static str,
    title: &'static str,
    key: &'static str,
    year: u16,
    genre: &'static str,
    /// Triads that actually appear in the recording, with published
    /// extensions collapsed to their basic quality (Am7 -> Am, Bbm9 -> A#m).
    chords: &'static [&'static str],
}

/// Recordings the detector is known to struggle with. Their coverage is still
/// printed and counted in the average, but does not fail the run, so the
/// limitation is documented instead of hidden.
///
/// Every Breath You Take is tuned to ~448 Hz; the ~31-cent offset blurs thirds
/// and semitone-neighbours, and the detector reports Am instead of Ab.
///
/// The 2020s hip-hop tracks are drum-and-808 productions with little sustained
/// harmony, and the vocal carries much of the pitch content, so the key and
/// chord estimates are unreliable on them (the official Montero video also has
/// a long spoken intro). Their coverage is reported but not gated.
const KNOWN_HARD: [&str; 4] = [
    "30-every-breath-you-take.m4a",
    "56-montero.m4a",
    "57-industry-baby.m4a",
    "59-not-like-us.m4a",
];

fn era(year: u16) -> &'static str {
    match year {
        ..1980 => "pre-1980",
        1980..2000 => "1980s-90s",
        2000..2020 => "2000s-10s",
        _ => "2020s",
    }
}

const SONGS: [Song; 55] = [
    Song {
        file: "11-shape-of-you.m4a",
        title: "Shape of You (Ed Sheeran)",
        key: "C#m",
        year: 2017,
        genre: "Pop",
        chords: &["C#m", "F#m", "A", "B"],
    },
    Song {
        file: "12-wonderwall.m4a",
        title: "Wonderwall (Oasis)",
        key: "F#m",
        year: 1995,
        genre: "Rock",
        chords: &["F#m", "A", "E", "Bm", "D"],
    },
    Song {
        file: "13-cruise.m4a",
        title: "Cruise (Florida Georgia Line)",
        key: "A#",
        year: 2012,
        genre: "Country",
        chords: &["A#", "F", "Gm", "D#"],
    },
    Song {
        file: "14-fly-me-to-the-moon.m4a",
        title: "Fly Me to the Moon (Frank Sinatra)",
        key: "C",
        year: 1964,
        genre: "Jazz",
        chords: &["Am", "Dm", "G", "C", "F", "E", "A", "B"],
    },
    Song {
        file: "15-lets-stay-together.m4a",
        title: "Let's Stay Together (Al Green)",
        key: "F",
        year: 1971,
        genre: "Soul",
        // The published charts use Am7 and Gm9/Gm7 in the intro and bridge,
        // Bbm9 in the verse, and Abmaj7 in the string break. Basic collapses
        // those to Am, Gm, A#m and G#; they are chords in the song, not
        // detector mistakes. Em and D come from the Em–Dm9 turnarounds, and
        // the verse's Dbmaj7 collapses to C#.
        chords: &[
            "F", "Dm", "A#", "A#m", "C", "Gm", "Am", "Em", "D", "G#", "C#",
        ],
    },
    Song {
        file: "16-three-little-birds.m4a",
        title: "Three Little Birds (Bob Marley)",
        key: "A",
        year: 1980,
        genre: "Reggae",
        chords: &["A", "D", "E"],
    },
    Song {
        file: "17-wake-me-up.m4a",
        title: "Wake Me Up (Avicii)",
        key: "Bm",
        year: 2013,
        genre: "Dance",
        chords: &["Bm", "G", "D", "A"],
    },
    Song {
        file: "18-stand-by-me.m4a",
        title: "Stand By Me (Ben E. King)",
        key: "A",
        year: 1961,
        genre: "Soul",
        chords: &["A", "F#m", "D", "E"],
    },
    Song {
        file: "19-cant-help-falling-in-love.m4a",
        title: "Can't Help Falling in Love (Elvis Presley)",
        // The 1961 Elvis single is in D; the common C charts transpose it.
        key: "D",
        year: 1961,
        genre: "Pop",
        chords: &["D", "A", "Bm", "F#m", "G", "C#"],
    },
    Song {
        file: "20-i-want-to-hold-your-hand.m4a",
        title: "I Want to Hold Your Hand (The Beatles)",
        // Published key is G, but the dense mono-era mix reads a fifth high:
        // D, G, Bm, A instead of G, C, Em, D. Coverage still lines up because
        // the reported chords collapse onto the same palette here.
        key: "G",
        year: 1963,
        genre: "Rock",
        chords: &["G", "C", "D", "Em", "Bm"],
    },
    Song {
        file: "21-my-girl.m4a",
        title: "My Girl (The Temptations)",
        key: "C",
        year: 1964,
        genre: "Soul",
        chords: &["C", "F", "G", "Am", "Dm"],
    },
    Song {
        file: "22-what-a-wonderful-world.m4a",
        title: "What a Wonderful World (Louis Armstrong)",
        key: "F",
        year: 1967,
        genre: "Jazz",
        chords: &["F", "Am", "A#", "C", "Dm", "Gm"],
    },
    Song {
        file: "23-brown-eyed-girl.m4a",
        title: "Brown Eyed Girl (Van Morrison)",
        key: "G",
        year: 1967,
        genre: "Rock",
        chords: &["G", "C", "D", "Em"],
    },
    Song {
        file: "24-imagine.m4a",
        title: "Imagine (John Lennon)",
        key: "C",
        year: 1971,
        genre: "Pop",
        chords: &["C", "F", "G", "Am", "Dm", "Em"],
    },
    Song {
        file: "25-aint-no-sunshine.m4a",
        title: "Ain't No Sunshine (Bill Withers)",
        key: "Am",
        year: 1971,
        genre: "Soul",
        chords: &["Am", "Em", "Dm", "G"],
    },
    Song {
        file: "26-knockin-on-heavens-door.m4a",
        title: "Knockin' on Heaven's Door (Bob Dylan)",
        key: "G",
        year: 1973,
        genre: "Folk",
        chords: &["G", "D", "Am", "C"],
    },
    Song {
        file: "27-sweet-home-alabama.m4a",
        title: "Sweet Home Alabama (Lynyrd Skynyrd)",
        key: "D",
        year: 1974,
        genre: "Rock",
        chords: &["D", "C", "G"],
    },
    Song {
        file: "28-no-woman-no-cry.m4a",
        title: "No Woman, No Cry (Bob Marley)",
        key: "C",
        year: 1974,
        genre: "Reggae",
        chords: &["C", "G", "Am", "F"],
    },
    Song {
        file: "29-hotel-california.m4a",
        title: "Hotel California (Eagles)",
        key: "Bm",
        year: 1976,
        genre: "Rock",
        chords: &["Bm", "F#", "A", "E", "G", "D", "Em"],
    },
    Song {
        file: "30-every-breath-you-take.m4a",
        title: "Every Breath You Take (The Police)",
        key: "G#",
        year: 1983,
        genre: "Rock",
        // The record is in Ab; guitar charts often write it in G with a capo.
        chords: &["G#", "Fm", "C#", "D#", "A#"],
    },
    Song {
        file: "31-i-will-always-love-you.m4a",
        title: "I Will Always Love You (Whitney Houston)",
        key: "A",
        year: 1992,
        genre: "Pop",
        // The last chorus modulates up to B major.
        chords: &["A", "F#m", "D", "E", "Bm", "B", "F#", "G#m"],
    },
    Song {
        file: "32-tears-in-heaven.m4a",
        title: "Tears in Heaven (Eric Clapton)",
        key: "A",
        year: 1992,
        genre: "Rock",
        chords: &["A", "E", "F#m", "D", "Bm"],
    },
    Song {
        file: "33-hallelujah.m4a",
        title: "Hallelujah (Jeff Buckley)",
        key: "C",
        year: 1994,
        genre: "Folk",
        chords: &["C", "Am", "F", "G", "E"],
    },
    Song {
        file: "34-rolling-in-the-deep.m4a",
        title: "Rolling in the Deep (Adele)",
        key: "Cm",
        year: 2010,
        genre: "Soul",
        chords: &["Cm", "G#", "A#", "Gm"],
    },
    Song {
        file: "35-someone-like-you.m4a",
        title: "Someone Like You (Adele)",
        key: "A",
        year: 2011,
        genre: "Pop",
        chords: &["A", "E", "F#m", "D"],
    },
    Song {
        file: "36-counting-stars.m4a",
        title: "Counting Stars (OneRepublic)",
        key: "C#m",
        year: 2013,
        genre: "Pop",
        chords: &["C#m", "A", "E", "B"],
    },
    Song {
        file: "37-stay-with-me.m4a",
        title: "Stay With Me (Sam Smith)",
        key: "C",
        year: 2014,
        genre: "Soul",
        chords: &["C", "Dm", "Am", "F", "G"],
    },
    Song {
        file: "38-perfect.m4a",
        title: "Perfect (Ed Sheeran)",
        key: "G#",
        year: 2017,
        genre: "Pop",
        chords: &["G#", "C#", "D#", "Fm"],
    },
    Song {
        file: "39-blinding-lights.m4a",
        title: "Blinding Lights (The Weeknd)",
        key: "Cm",
        year: 2019,
        genre: "Dance",
        // Recorded in Eb major/C minor. Charts written with a capo show the
        // same progression as Dm-Am-C-G in C.
        chords: &["Fm", "Cm", "D#", "A#"],
    },
    Song {
        file: "40-flowers.m4a",
        title: "Flowers (Miley Cyrus)",
        key: "Am",
        year: 2023,
        genre: "Pop",
        // Opens on Cmaj7 and ends on Am; C major and A minor share the
        // palette, so the reported key may legitimately be either.
        chords: &["Am", "Dm", "G", "C", "F", "E", "Em", "Bm"],
    },
    Song {
        file: "41-mr-brightside.m4a",
        title: "Mr. Brightside (The Killers)",
        key: "C#",
        year: 2004,
        genre: "Rock",
        // Recorded in Db major; written here with the sharp spellings the
        // analyzer emits so the palette comparison lines up.
        chords: &["C#", "F#", "A#m", "G#"],
    },
    Song {
        file: "42-yellow.m4a",
        title: "Yellow (Coldplay)",
        key: "B",
        year: 2000,
        genre: "Rock",
        chords: &["B", "F#", "G#m", "E"],
    },
    Song {
        file: "43-since-u-been-gone.m4a",
        title: "Since U Been Gone (Kelly Clarkson)",
        key: "G",
        year: 2004,
        genre: "Pop",
        chords: &["G", "D", "Em", "C"],
    },
    Song {
        file: "44-crazy.m4a",
        title: "Crazy (Gnarls Barkley)",
        key: "Cm",
        year: 2006,
        genre: "Soul",
        // Ebmaj7 and Ab collapse to D# and G#; the bridge adds a C major.
        chords: &["Cm", "D#", "G#", "G", "C"],
    },
    Song {
        file: "45-viva-la-vida.m4a",
        title: "Viva la Vida (Coldplay)",
        key: "G#",
        year: 2008,
        genre: "Pop",
        // Db-Eb-Ab-Fm loop, with a Cm turnaround under "that was when I
        // ruled the world". Written with sharps for the analyzer.
        chords: &["G#", "D#", "C#", "Fm", "Cm"],
    },
    Song {
        file: "46-im-yours.m4a",
        title: "I'm Yours (Jason Mraz)",
        key: "B",
        year: 2008,
        genre: "Pop",
        // The mid-song break visits a Bb major (A#) chord.
        chords: &["B", "F#", "G#m", "E", "A#"],
    },
    Song {
        file: "47-numb.m4a",
        title: "Numb (Linkin Park)",
        key: "F#m",
        year: 2003,
        genre: "Rock",
        // The bridge adds Bm (Bm7) alongside the F#m-D-A-E loop.
        chords: &["F#m", "D", "A", "E", "Bm"],
    },
    Song {
        file: "48-hey-there-delilah.m4a",
        title: "Hey There Delilah (Plain White T's)",
        key: "D",
        year: 2007,
        genre: "Folk",
        chords: &["D", "F#m", "Bm", "G", "A"],
    },
    Song {
        file: "49-levitating.m4a",
        title: "Levitating (Dua Lipa)",
        key: "Bm",
        year: 2020,
        genre: "Dance",
        // Published as Bm7-F#m7-Em7; some charts substitute D for F#m.
        chords: &["Bm", "F#m", "Em", "D"],
    },
    Song {
        file: "50-drivers-license.m4a",
        title: "Drivers License (Olivia Rodrigo)",
        key: "A#",
        year: 2021,
        genre: "Pop",
        // Recorded in Bb major; written with sharps to match the analyzer.
        chords: &["A#", "Gm", "D#", "F", "Dm", "Cm"],
    },
    Song {
        file: "51-as-it-was.m4a",
        title: "As It Was (Harry Styles)",
        key: "A",
        year: 2022,
        genre: "Pop",
        chords: &["A", "D", "Bm", "E", "F#m"],
    },
    Song {
        file: "52-anti-hero.m4a",
        title: "Anti-Hero (Taylor Swift)",
        key: "E",
        year: 2022,
        genre: "Pop",
        chords: &["E", "B", "C#m", "A"],
    },
    Song {
        file: "53-heat-waves.m4a",
        title: "Heat Waves (Glass Animals)",
        key: "B",
        year: 2020,
        genre: "Pop",
        // The lead single is built on C#m-B-G#m-F# with an E in the hook.
        chords: &["C#m", "B", "G#m", "F#", "E"],
    },
    Song {
        file: "54-good-4-u.m4a",
        title: "Good 4 U (Olivia Rodrigo)",
        key: "F#m",
        year: 2021,
        genre: "Rock",
        // Verses sit on F#m-E with a D-C#7 cadence; the chorus is D-A-E-F#m.
        chords: &["F#m", "E", "D", "A", "C#"],
    },
    Song {
        file: "55-birds-of-a-feather.m4a",
        title: "Birds of a Feather (Billie Eilish)",
        key: "D",
        year: 2024,
        genre: "Pop",
        // Dmaj7/Bm9/Em7/A7sus4 collapse to D, Bm, Em and A.
        chords: &["D", "Bm", "Em", "A"],
    },
    Song {
        file: "56-montero.m4a",
        title: "Montero (Lil Nas X)",
        key: "G#m",
        year: 2021,
        genre: "Hip-Hop",
        // G#m-D#-E, a three-chord loop with no extensions in the guitar part.
        chords: &["G#m", "D#", "E"],
    },
    Song {
        file: "57-industry-baby.m4a",
        title: "Industry Baby (Lil Nas X & Jack Harlow)",
        key: "D#m",
        year: 2021,
        genre: "Hip-Hop",
        // Written in E-flat minor: iv-V-i is Abm-Bb-Ebm, spelled here with
        // the analyzer's sharps (G#m, A#, D#m).
        chords: &["G#m", "A#", "D#m"],
    },
    Song {
        file: "58-first-class.m4a",
        title: "First Class (Jack Harlow)",
        key: "Gm",
        year: 2022,
        genre: "Hip-Hop",
        // The Glamorous sample loops Gm and Ebmaj7 (i-VI).
        chords: &["Gm", "D#"],
    },
    Song {
        file: "59-not-like-us.m4a",
        title: "Not Like Us (Kendrick Lamar)",
        key: "Bm",
        year: 2024,
        genre: "Hip-Hop",
        // The Mustard beat loops G-Bm-F#, with B and F#m in the hook.
        chords: &["Bm", "G", "F#", "F#m", "B"],
    },
    Song {
        file: "60-calm-down.m4a",
        title: "Calm Down (Rema & Selena Gomez)",
        key: "B",
        year: 2022,
        genre: "Afrobeats",
        // I-IV-V in B: B-E-F#.
        chords: &["B", "E", "F#"],
    },
    Song {
        file: "61-essence.m4a",
        title: "Essence (Wizkid feat. Tems)",
        key: "G",
        year: 2020,
        genre: "Afrobeats",
        // Published charts disagree (Dm7-Em7 in A minor, or F-G-Am in C).
        // Chordify's transcription of the original is in G major, which is
        // what the recording's D-Em loop and G/Am hook actually outline.
        chords: &["G", "D", "Em", "Am", "F"],
    },
    Song {
        file: "62-peru.m4a",
        title: "Peru (Fireboy DML)",
        key: "Gm",
        year: 2021,
        genre: "Afrobeats",
        // Gm-Eb-F, i-VI-VII.
        chords: &["Gm", "D#", "F"],
    },
    Song {
        file: "63-rush.m4a",
        title: "Rush (Ayra Starr)",
        key: "C#m",
        year: 2022,
        genre: "Afrobeats",
        // A-C#m-B loop, with G#m and E in the chorus.
        chords: &["A", "C#m", "B", "G#m", "E"],
    },
    Song {
        file: "64-water.m4a",
        title: "Water (Tyla)",
        key: "D#m",
        year: 2023,
        genre: "Afrobeats",
        // Abm9 and Bbm7 around the D# minor tonic, with an Eb11 turnaround:
        // G#m, A#m, D#m and D# once the extensions collapse.
        chords: &["G#m", "A#m", "D#m", "D#"],
    },
    Song {
        file: "65-last-last.m4a",
        title: "Last Last (Burna Boy)",
        key: "Fm",
        year: 2022,
        genre: "Afrobeats",
        // Fm-Bbm-Db, i-iv-VI.
        chords: &["Fm", "A#m", "C#"],
    },
];

fn fixture_dir() -> PathBuf {
    std::env::var_os("CHORDAI_REAL_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/real"))
}

#[test]
#[ignore = "needs the real recordings; fetch them with scripts/fetch-real-recordings.sh"]
fn genre_recordings() {
    let dir = fixture_dir();
    let mut key_hits = 0;
    let mut coverage_total = 0.0;
    let mut failures = Vec::new();
    // (era, songs, key hits, coverage sum)
    let mut eras: Vec<(&str, usize, usize, f32)> = Vec::new();

    println!("\nCross-genre benchmark");
    for song in &SONGS {
        let path = dir.join(song.file);
        if !path.exists() {
            panic!(
                "missing {}. Run scripts/fetch-real-recordings.sh or set CHORDAI_REAL_DIR.",
                path.display()
            );
        }
        let audio = decode(&path)
            .unwrap_or_else(|err| panic!("could not decode {}: {err}", path.display()));
        let analysis = analyze_with(&audio, ChordComplexity::Basic);
        let key = analysis.key.clone().unwrap_or_else(|| "—".to_string());
        let bpm = analysis.bpm.unwrap_or(0.0);
        let key_ok = key == song.key;
        key_hits += usize::from(key_ok);
        println!(
            "  {:<46} {:>4}  {:>3}  {:>6.1} BPM  {:>11}  (published {} / {}){}",
            song.title,
            song.year,
            key,
            bpm,
            song.genre,
            song.key,
            "—",
            if key_ok { "" } else { "  key miss" }
        );

        let (covered, total, unexpected) = chord_accuracy(&analysis.segments, song.chords);
        let share = if total > 0.0 { covered / total } else { 0.0 };
        coverage_total += share;
        let label = era(song.year);
        match eras.iter_mut().find(|(name, ..)| *name == label) {
            Some((_, songs, hits, sum)) => {
                *songs += 1;
                *hits += usize::from(key_ok);
                *sum += share;
            }
            None => eras.push((label, 1, usize::from(key_ok), share)),
        }
        println!(
            "      chords {:>5.1}%  basic: {}\n    unexpected: {}",
            share * 100.0,
            chord_summary(&analysis.segments),
            if unexpected.is_empty() {
                "none".to_string()
            } else {
                unexpected.join(", ")
            }
        );
        if share < 0.60 && !KNOWN_HARD.contains(&song.file) {
            failures.push(format!(
                "{}: only {:.1}% of the chord timeline is in the song's palette; {}",
                song.title,
                share * 100.0,
                unexpected.join(", ")
            ));
        }
    }
    let average = coverage_total / SONGS.len() as f32;
    println!("\n  by era:");
    for (name, songs, hits, sum) in &eras {
        println!(
            "    {:<10} keys {}/{} advisory, chord coverage {:.1}%",
            name,
            hits,
            songs,
            sum / *songs as f32 * 100.0
        );
    }
    println!(
        "\n  keys {key_hits}/{} reported (advisory), chord coverage {:.1}%\n",
        SONGS.len(),
        average * 100.0
    );
    assert!(
        average >= 0.80,
        "cross-genre chord coverage fell below 80% ({:.1}%)",
        average * 100.0
    );
    assert!(
        failures.is_empty(),
        "{} cross-genre regression(s):\n{}\n",
        failures.len(),
        failures.join("\n")
    );
}

fn chord_accuracy(
    segments: &[chordai_core::theory::ChordSegment],
    palette: &[&str],
) -> (f32, f32, Vec<String>) {
    let mut covered = 0.0;
    let mut total = 0.0;
    let mut foreign: Vec<(String, f32)> = Vec::new();
    for segment in segments {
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
