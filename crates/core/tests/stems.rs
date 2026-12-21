use std::path::PathBuf;

use chordai_core::audio::decode_stereo_raw;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "chordai-stems-{}-{}",
        std::process::id(),
        name.replace(['/', '.'], "_")
    ));
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    dir
}

#[test]
fn stereo_decode_trims_lead_and_keeps_channels() {
    // 48 kHz stereo WAV: 1.0 s silence, then 0.5 s 440 Hz left only, 660 Hz right only.
    let wav = temp("stereo48.wav");
    let raw = temp("stereo48.raw");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for _ in 0..48_000 {
        w.write_sample(0i16).unwrap();
        w.write_sample(0i16).unwrap();
    }
    for i in 0..24_000 {
        let t = i as f32 / 48_000.0;
        let l = ((t * 440.0 * std::f32::consts::TAU).sin() * 16_000.0) as i16;
        let r = ((t * 660.0 * std::f32::consts::TAU).sin() * 16_000.0) as i16;
        w.write_sample(l).unwrap();
        w.write_sample(r).unwrap();
    }
    w.finalize().unwrap();
    let rate = decode_stereo_raw(&wav, &raw).unwrap();
    assert_eq!(rate, 48_000);
    let bytes = std::fs::read(&raw).unwrap();
    let samples: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
        .collect();
    assert_eq!(samples.len() % 2, 0);
    let frames = samples.len() / 2;
    assert!(frames > 25_000 && frames < 30_000, "frames {frames}");
    let left: f32 = samples.iter().step_by(2).map(|s| s * s).sum();
    let right: f32 = samples.iter().skip(1).step_by(2).map(|s| s * s).sum();
    assert!(left > 1.0 && right > 1.0, "both channels carry audio");
}

#[test]
fn mono_decode_is_duplicated_to_stereo() {
    let wav = temp("mono.wav");
    let raw = temp("mono.raw");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 44_100,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for i in 0..44_100 {
        w.write_sample(((i as f32 * 0.1).sin() * 8_000.0) as i16)
            .unwrap();
    }
    w.finalize().unwrap();
    assert_eq!(decode_stereo_raw(&wav, &raw).unwrap(), 44_100);
    let bytes = std::fs::read(&raw).unwrap();
    let samples: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
        .collect();
    assert!(samples.len() >= 2 * 44_000);
    for pair in samples.chunks_exact(2).take(1000) {
        assert!((pair[0] - pair[1]).abs() < 1e-6);
    }
}

use std::sync::atomic::AtomicBool;

use chordai_core::stems::{
    StemMix, effective_gains, ensure_model_with, load_mix, save_mix, sha256_file, stems_ready,
};

fn unique(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("chordai-stems2-{}-{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn sha256_matches_known_bytes() {
    let p = temp("hash.bin");
    std::fs::write(&p, b"abc").unwrap();
    assert_eq!(
        sha256_file(&p).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn download_succeeds_with_matching_hash() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = server.server_addr().to_ip().unwrap();
    let body = b"model-bytes".to_vec();
    let handle = std::thread::spawn(move || {
        let request = server.recv().unwrap();
        request
            .respond(tiny_http::Response::from_data(body))
            .unwrap();
    });
    let dir = unique("models-ok");
    let cancel = AtomicBool::new(false);
    let mut calls = 0;
    let path = ensure_model_with(
        &format!("http://{address}/m"),
        &dir,
        "357e5d6fafa34d27360fec24b4326d3534905e33c6acdee60198fb078b7b79e5",
        &mut |_, _| calls += 1,
        &cancel,
    )
    .unwrap();
    handle.join().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"model-bytes");
    assert!(calls > 0);
    assert_eq!(path, dir.join("htdemucs_6s.safetensors"));
    assert!(!dir.join("htdemucs_6s.safetensors.part").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn download_bad_hash_leaves_no_part() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = server.server_addr().to_ip().unwrap();
    let handle = std::thread::spawn(move || {
        let request = server.recv().unwrap();
        request
            .respond(tiny_http::Response::from_data(b"model-bytes".to_vec()))
            .unwrap();
    });
    let dir = unique("models-bad");
    let cancel = AtomicBool::new(false);
    let result = ensure_model_with(
        &format!("http://{address}/m"),
        &dir,
        "0000000000000000000000000000000000000000000000000000000000000000",
        &mut |_, _| {},
        &cancel,
    );
    handle.join().unwrap();
    assert!(result.is_err());
    assert!(!dir.join("htdemucs_6s.safetensors").exists());
    assert!(!dir.join("htdemucs_6s.safetensors.part").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gains_follow_mute_and_solo() {
    let muted = [false, true, false, false, false, false];
    let vols = [1.0, 0.8, 0.5, 2.0, 0.0, 0.3];
    assert_eq!(
        effective_gains(&muted, None, &vols),
        [1.0, 0.0, 0.5, 1.0, 0.0, 0.3]
    );
    assert_eq!(
        effective_gains(&muted, Some(1), &vols),
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
    );
    assert_eq!(
        effective_gains(&muted, Some(2), &vols),
        [0.0, 0.0, 0.5, 0.0, 0.0, 0.0]
    );
}

#[test]
fn mix_round_trips_and_ready_needs_all_six() {
    let dir = unique("stems-dir");
    assert!(!stems_ready(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    for name in chordai_core::stems::STEM_NAMES {
        std::fs::write(dir.join(format!("{name}.wav")), b"x").unwrap();
    }
    assert!(stems_ready(&dir));
    let mix = StemMix {
        muted: [true, false, false, false, false, false],
        solo: Some(3),
        volumes: [0.9, 1.0, 0.5, 0.7, 0.1, 0.2],
        enabled: true,
    };
    save_mix(&dir, &mix).unwrap();
    assert_eq!(load_mix(&dir), mix);
    assert_eq!(load_mix(&unique("missing-dir")), StemMix::default());
    let _ = std::fs::remove_dir_all(&dir);
}

use chordai_core::stems::{STEM_NAMES, mix_stems_to_wav};
use hound::{SampleFormat, WavSpec};

fn write_pcm16_stereo(path: &std::path::Path, frames: usize, value: i16) {
    let spec = WavSpec {
        channels: 2,
        sample_rate: 44_100,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for _ in 0..frames {
        w.write_sample(value).unwrap();
        w.write_sample(-value).unwrap();
    }
    w.finalize().unwrap();
}

#[test]
fn mix_stems_applies_gains_and_rejects_missing_files() {
    let dir = unique("mix");
    std::fs::create_dir_all(&dir).unwrap();
    for (index, name) in STEM_NAMES.iter().enumerate() {
        write_pcm16_stereo(
            &dir.join(format!("{name}.wav")),
            100,
            (index as i16 + 1) * 100,
        );
    }
    let out = dir.join("mix.wav");
    mix_stems_to_wav(&dir, &[1.0, 0.5, 0.0, 0.0, 0.0, 0.0], &out).unwrap();
    let mut r = hound::WavReader::open(&out).unwrap();
    let spec = r.spec();
    assert_eq!(spec.channels, 2);
    assert_eq!(spec.sample_rate, 44_100);
    assert_eq!(spec.bits_per_sample, 16);
    let samples: Vec<i16> = r.samples::<i16>().map(|s| s.unwrap()).collect();
    assert_eq!(samples.len(), 200);
    // 100*1.0 + 200*0.5 = 200; right = -200.
    for pair in samples.chunks_exact(2) {
        assert!((pair[0] as i32 - 200).abs() <= 1, "left {}", pair[0]);
        assert!((pair[1] as i32 + 200).abs() <= 1, "right {}", pair[1]);
    }

    std::fs::remove_file(dir.join("drums.wav")).unwrap();
    assert!(mix_stems_to_wav(&dir, &[1.0; 6], &out).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn duration_reads_the_stem_header() {
    let dir = unique("duration");
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(chordai_core::stems::stems_duration(&dir), None);
    write_pcm16_stereo(&dir.join("drums.wav"), 44_100, 1_000);
    let seconds = chordai_core::stems::stems_duration(&dir).expect("duration");
    assert!((seconds - 1.0).abs() < 0.001, "seconds {seconds}");
    for name in STEM_NAMES {
        write_pcm16_stereo(&dir.join(format!("{name}.wav")), 44_100, 1_000);
    }
    let out = dir.join("short.wav");
    mix_stems_to_wav(&dir, &[1.0; 6], &out).unwrap();
    let seconds = chordai_core::stems::wav_duration_seconds(&out).expect("duration");
    assert!((seconds - 1.0).abs() < 0.001, "seconds {seconds}");
    std::fs::write(dir.join("bad.wav"), b"not a wav").unwrap();
    assert_eq!(
        chordai_core::stems::wav_duration_seconds(&dir.join("bad.wav")),
        None
    );
    let _ = std::fs::remove_dir_all(&dir);
}
