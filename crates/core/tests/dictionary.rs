use chordai_core::dictionary;

#[test]
fn apk_data_parses() {
    assert!(dictionary::chords().len() > 100);
    assert!(dictionary::keys().len() >= 12);
    assert!(
        dictionary::tunings()
            .iter()
            .any(|t| t.instrument == "guitar")
    );
}

#[test]
fn generated_fingering_is_valid() {
    let f = dictionary::fingering("C", "guitar").unwrap();
    assert_eq!(f.frets.len(), 6);
    assert!(f.frets.iter().flatten().all(|fret| *fret <= 12));
    assert!(f.frets.iter().flatten().count() >= 3);
}

#[test]
fn unknown_chord_has_no_fingering() {
    assert!(dictionary::fingering("NotAChord", "guitar").is_none());
}

#[test]
fn sharp_key_label_parses() {
    assert!(dictionary::keys().iter().any(|k| k.key == "F#"));
}
