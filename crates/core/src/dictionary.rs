use std::sync::OnceLock;

use crate::theory::{Chord, KeyInfo, Tuning};

/// Frets per string, `None` for a muted string. Index 0 is the lowest-pitched string.
#[derive(Debug, Clone)]
pub struct Fingering {
    pub frets: Vec<Option<u8>>,
}

pub fn chords() -> &'static [Chord] {
    static CHORDS: OnceLock<Vec<Chord>> = OnceLock::new();
    CHORDS.get_or_init(|| {
        serde_json::from_str(include_str!("../data/chords_list.json"))
            .expect("bundled chords_list.json must parse")
    })
}

pub fn keys() -> &'static [KeyInfo] {
    static KEYS: OnceLock<Vec<KeyInfo>> = OnceLock::new();
    KEYS.get_or_init(|| {
        serde_json::from_str(include_str!("../data/keys_list.json"))
            .expect("bundled keys_list.json must parse")
    })
}

pub fn tunings() -> &'static [Tuning] {
    static TUNINGS: OnceLock<Vec<Tuning>> = OnceLock::new();
    TUNINGS.get_or_init(|| {
        serde_json::from_str(include_str!("../data/tunings_list.json"))
            .expect("bundled tunings_list.json must parse")
    })
}

fn pitch_class(note: &str) -> Option<u8> {
    let mut chars = note.trim().chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let base = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let mut pc: i32 = i32::from(base);
    for c in chars {
        match c {
            '#' => pc += 1,
            'b' => pc -= 1,
            '0'..='9' => break,
            _ => return None,
        }
    }
    Some(pc.rem_euclid(12) as u8)
}

/// Generate a simple fingering by picking the lowest fret on each string whose note
/// belongs to the chord. Returns `None` if the chord or instrument is unknown, or if
/// fewer than three strings can be fretted within the first twelve frets.
pub fn fingering(chord_name: &str, instrument: &str) -> Option<Fingering> {
    let chord = chords().iter().find(|c| c.name == chord_name)?;
    let wanted: Vec<u8> = chord
        .notes
        .iter()
        .filter_map(|n| pitch_class(n))
        .collect();
    if wanted.is_empty() {
        return None;
    }

    let tuning = tunings()
        .iter()
        .find(|t| t.instrument.eq_ignore_ascii_case(instrument))?;
    let open_pcs: Vec<Option<u8>> = tuning
        .tuning
        .split(',')
        .map(|note| pitch_class(note.trim()))
        .collect();
    if open_pcs.iter().any(Option::is_none) {
        return None;
    }

    let frets: Vec<Option<u8>> = open_pcs
        .iter()
        .map(|open| {
            (0..=12u8).find(|fret| wanted.contains(&((open.unwrap() + fret) % 12)))
        })
        .collect();
    if frets.iter().flatten().count() < 3 {
        return None;
    }
    Some(Fingering { frets })
}
