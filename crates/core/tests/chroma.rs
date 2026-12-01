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
fn silence_is_all_zero() {
    let chroma = compute(&from_pcm(vec![0.0; 44_100], 44_100));
    assert!(
        chroma
            .frames
            .iter()
            .all(|frame| frame.iter().all(|v| *v == 0.0))
    );
}
