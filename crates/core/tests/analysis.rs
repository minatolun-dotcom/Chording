use chordai_core::analysis::{analyze, chroma, key, tempo};
use chordai_core::audio::{from_pcm, Audio};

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

#[test]
fn tempo_at_120_bpm() {
    // Short clicks every 0.5 s over 8 s.
    let mut samples = vec![0.0f32; RATE as usize * 8];
    for beat in 0..16 {
        let start = (beat as f32 * 0.5 * RATE as f32) as usize;
        for offset in 0..200 {
            if let Some(sample) = samples.get_mut(start + offset) {
                *sample = 1.0 - offset as f32 / 200.0;
            }
        }
    }
    let audio = from_pcm(samples, RATE);
    let bpm = tempo::detect_bpm(&audio).expect("tempo should be detected");
    assert!((115.0..=125.0).contains(&bpm), "bpm was {bpm}");
}
