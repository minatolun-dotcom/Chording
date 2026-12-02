use chordai_core::analysis::{ChordComplexity, analyze, analyze_with, chroma, key, tempo};
use chordai_core::audio::{Audio, from_pcm};

const RATE: u32 = 44_100;

fn sine_mix(frequencies: &[f32], seconds: f32) -> Audio {
    let count = (RATE as f32 * seconds) as usize;
    let samples = (0..count)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            frequencies
                .iter()
                .map(|f| (t * 2.0 * std::f32::consts::PI * f).sin())
                .sum::<f32>()
                / frequencies.len() as f32
        })
        .collect();
    from_pcm(samples, RATE)
}

#[test]
fn synthetic_major_chord_is_detected() {
    let audio = sine_mix(&[261.63, 329.63, 392.00], 3.0);
    let analysis = analyze(&audio);
    assert!(!analysis.segments.is_empty());
    assert!(
        analysis.segments.iter().any(|s| s.chord == "C"),
        "segments were {:?}",
        analysis.segments
    );
}

#[test]
fn silent_audio_is_empty() {
    let analysis = analyze(&from_pcm(vec![0.0; RATE as usize], RATE));
    assert!(analysis.segments.is_empty());
    assert!(analysis.key.is_none());
    assert!(analysis.bpm.is_none());
}

#[test]
fn short_audio_is_handled() {
    let analysis = analyze(&from_pcm(vec![0.0; 100], RATE));
    assert!(analysis.segments.is_empty());
    assert!(analysis.key.is_none());
    assert!(analysis.bpm.is_none());
}

#[test]
fn major_key_inference() {
    // A C-major arpeggio: C4, E4, G4, C5 in sequence.
    let notes = [261.63f32, 329.63, 392.00, 523.25];
    let mut samples = Vec::new();
    for note in notes.iter().cycle().take(8) {
        let len = RATE as usize / 2;
        samples.extend(
            (0..len)
                .map(|i| {
                    let t = i as f32 / RATE as f32;
                    (t * 2.0 * std::f32::consts::PI * note).sin()
                })
                .collect::<Vec<_>>(),
        );
    }
    let audio = from_pcm(samples, RATE);
    let detected = key::detect(&chroma::compute(&audio));
    assert_eq!(detected.as_deref(), Some("C"));
}

fn click_track() -> Audio {
    // Short clicks every 0.5 s over 8 s, starting at time zero.
    let mut samples = vec![0.0f32; RATE as usize * 8];
    for beat in 0..16 {
        let start = (beat as f32 * 0.5 * RATE as f32) as usize;
        for offset in 0..200 {
            if let Some(sample) = samples.get_mut(start + offset) {
                *sample = 1.0 - offset as f32 / 200.0;
            }
        }
    }
    from_pcm(samples, RATE)
}

/// A slow song with busy eighth-note subdivisions: the beat is 70, but the
/// strongest pulse in the onset envelope is twice that.
#[test]
fn subdivided_slow_song_is_not_read_at_double_time() {
    let mut samples = vec![0.0f32; RATE as usize * 20];
    let beat = 60.0 / 70.0;
    for index in 0..((20.0 / (beat / 2.0)) as usize) {
        let time = index as f32 * beat / 2.0;
        let start = (time * RATE as f32) as usize;
        let loud = index % 2 == 0;
        let length = if loud { 400 } else { 90 };
        let height = if loud { 1.0 } else { 0.25 };
        for offset in 0..length {
            if let Some(sample) = samples.get_mut(start + offset) {
                *sample = height * (1.0 - offset as f32 / length as f32);
            }
        }
    }
    let bpm = tempo::detect_bpm(&from_pcm(samples, RATE)).expect("tempo should be detected");
    assert!((65.0..=75.0).contains(&bpm), "bpm was {bpm}");
}

/// A slow pulse with a triplet subdivision: 63 BPM is the beat a listener
/// taps, while a 4:3 dotted reading near 83 BPM can score better because the
/// tempo prior favours faster songs. Raw periodicity must win here.
#[test]
fn triplet_subdivision_does_not_replace_the_slow_pulse() {
    let seconds = 30.0f32;
    let mut samples = vec![0.0f32; (RATE as f32 * seconds) as usize];
    let mut add_clicks = |bpm: f32, amp: f32, length: usize| {
        let mut time = 0.0f32;
        while time < seconds {
            let start = (time * RATE as f32) as usize;
            for offset in 0..length {
                if let Some(sample) = samples.get_mut(start + offset) {
                    *sample += amp * (1.0 - offset as f32 / length as f32);
                }
            }
            time += 60.0 / bpm;
        }
    };
    add_clicks(63.0, 1.0, 500);
    add_clicks(83.35, 0.95, 300);
    for sample in &mut samples {
        *sample = sample.clamp(-1.0, 1.0);
    }
    let bpm = tempo::detect_bpm(&from_pcm(samples, RATE)).expect("tempo should be detected");
    assert!((60.0..=66.0).contains(&bpm), "bpm was {bpm}");
}

/// A 6/8 song at 78 BPM whose sixteenth-note cross-rhythm is louder than the
/// beat: four accents per three beats put the strongest period at 104 BPM
/// (78 x 4/3). Brandon Lake's "Gratitude" measures exactly this way, but the
/// beat a listener taps is the 78.
#[test]
fn dotted_cross_rhythm_does_not_replace_the_6_8_pulse() {
    let seconds = 40.0f32;
    let mut samples = vec![0.0f32; (RATE as f32 * seconds) as usize];
    let mut add_clicks = |bpm: f32, amp: f32, length: usize| {
        let mut time = 0.0f32;
        while time < seconds {
            let start = (time * RATE as f32) as usize;
            for offset in 0..length {
                if let Some(sample) = samples.get_mut(start + offset) {
                    *sample += amp * (1.0 - offset as f32 / length as f32);
                }
            }
            time += 60.0 / bpm;
        }
    };
    add_clicks(78.0, 0.65, 500);
    add_clicks(78.0 * 3.0, 0.18, 160);
    add_clicks(78.0 * 4.0 / 3.0, 1.0, 300);
    for sample in &mut samples {
        *sample = sample.clamp(-1.0, 1.0);
    }
    let bpm = tempo::detect_bpm(&from_pcm(samples, RATE)).expect("tempo should be detected");
    assert!((74.0..=82.0).contains(&bpm), "bpm was {bpm}");
}

#[test]
fn tempo_at_120_bpm() {
    let bpm = tempo::detect_bpm(&click_track()).expect("tempo should be detected");
    assert!((115.0..=125.0).contains(&bpm), "bpm was {bpm}");
}

#[test]
fn beat_phase_aligns_with_clicks() {
    let audio = click_track();
    let bpm = tempo::detect_bpm(&audio).expect("tempo");
    let phase = tempo::detect_beat_phase(&audio, bpm).expect("beat phase");
    let period = 60.0 / bpm;
    let remainder = phase.rem_euclid(period);
    let distance = remainder.min(period - remainder);
    assert!(distance < 0.08, "phase {phase}s, period {period}s");
}

#[test]
fn silent_audio_has_no_beat_phase() {
    let audio = from_pcm(vec![0.0; RATE as usize * 4], RATE);
    assert!(tempo::detect_beat_phase(&audio, 120.0).is_none());
}

#[test]
fn complexity_changes_chord_labels() {
    // C6 has a sixth: the reference app's basic vocabulary keeps the major
    // triad, while the precise vocabulary names the sixth.
    let audio = sine_mix(&[261.63, 329.63, 392.00, 440.00], 3.0);
    let basic = analyze_with(&audio, ChordComplexity::Basic);
    let precise = analyze_with(&audio, ChordComplexity::Precise);
    assert!(!basic.segments.is_empty());
    assert_eq!(basic.complexity, ChordComplexity::Basic);
    assert_eq!(precise.complexity, ChordComplexity::Precise);
    assert!(
        basic
            .segments
            .iter()
            .all(|segment| !segment.chord.contains('6'))
    );
    assert!(precise.segments.iter().any(|segment| segment.chord == "C6"));
}
