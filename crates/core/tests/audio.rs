use std::path::PathBuf;

use chordai_core::audio::{decode, from_pcm};

fn test_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("chordai-core-{}-{name}", std::process::id()))
}

#[test]
fn decodes_mono_wav_to_44100_pcm() {
    let path = test_path("sine.wav");
    let mut writer = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 44100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for i in 0..44100 {
        let t = i as f32 / 44100.0;
        writer
            .write_sample((t * 2.0 * std::f32::consts::PI * 440.0).sin() as i16)
            .unwrap();
    }
    writer.finalize().unwrap();

    let audio = decode(&path).unwrap();
    assert_eq!(audio.sample_rate, 44100);
    assert_eq!(audio.samples.len(), 44100);
    assert!((audio.duration - 1.0).abs() < 0.01);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn decodes_common_compressed_formats() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for name in ["tone.mp3", "tone.m4a"] {
        let path = fixtures.join(name);
        let audio = decode(&path).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(audio.sample_rate, 44100, "{name}");
        assert!(!audio.samples.is_empty(), "{name}");
        assert!(
            (audio.duration - 1.0).abs() < 0.1,
            "{name}: {}",
            audio.duration
        );
    }
}

#[test]
fn corrupt_file_is_error() {
    let path = test_path("corrupt.wav");
    std::fs::write(&path, b"this is not audio").unwrap();
    assert!(decode(&path).is_err());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn from_pcm_sets_duration() {
    let audio = from_pcm(vec![0.0; 22050], 44100);
    assert!((audio.duration - 0.5).abs() < 1e-6);
}
