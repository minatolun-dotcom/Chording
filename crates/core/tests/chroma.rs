use chordai_core::analysis::chroma::{Chroma, compute};
use chordai_core::audio::from_pcm;

#[test]
fn c_sine_peaks_in_chroma_bin_zero() {
    let sample_rate = 44_100;
    let samples: Vec<f32> = (0..sample_rate * 2)
        .map(|i| {
            let t = i as f32 / sample_rate as f32;
            (t * 2.0 * std::f32::consts::PI * 261.63).sin()
        })
        .collect();
    let chroma: Chroma = compute(&from_pcm(samples, sample_rate));
    assert!(!chroma.frames.is_empty());
    assert!(chroma.frames.iter().any(|frame| {
        let peak = frame
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        peak.0 == 0 && *peak.1 > 0.5
    }));
}

#[test]
fn a_centred_vocal_third_is_discounted_but_a_wide_one_is_not() {
    let mut mono = [0.0f32; 12];
    mono[0] = 1.0; // C
    mono[4] = 0.70; // E, the suspected vocal
    mono[7] = 0.80; // G
    let mut side = [0.0f32; 12];
    side[0] = 1.0;
    side[7] = 0.80;
    let chroma = Chroma {
        frames: vec![mono],
        side: vec![side],
        bass: Vec::new(),
        hop_seconds: 0.02,
        center_offset: 0.0,
    };
    assert!(
        chroma.chord_frame(0)[4] < 0.25,
        "the centred third should be discounted"
    );

    let mut wide = [0.0f32; 12];
    wide[4] = 0.70;
    wide[0] = 0.90;
    wide[7] = 0.80;
    let chroma = Chroma {
        frames: vec![mono],
        side: vec![wide],
        bass: Vec::new(),
        hop_seconds: 0.02,
        center_offset: 0.0,
    };
    assert!(
        chroma.chord_frame(0)[4] > 0.5,
        "an instrumental third must survive"
    );
}

#[test]
fn silence_is_all_zero() {
    let chroma = compute(&from_pcm(vec![0.0; 44_100], 44_100));
    assert!(
        chroma
            .frames
            .iter()
            .all(|frame| frame.iter().all(|v| *v == 0.0))
    );
}
