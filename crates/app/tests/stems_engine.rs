use std::path::{Path, PathBuf};

use chordai_core::audio::decode_stereo_raw;

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn model() -> PathBuf {
    workspace().join("target/stems-engine/models/htdemucs_6s.safetensors")
}

fn test_dir(name: &str) -> PathBuf {
    let dir = workspace()
        .join("target/stems-engine/tests")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_synthetic_mix(path: &Path, seconds: u32) -> Vec<i64> {
    // 44.1 kHz stereo: a steady bass tone (110 Hz, 0.25), quiet mid tones
    // (440/660 Hz, 0.08 each side) and a click every 0.5 s from 0.25 s (0.6,
    // 5 ms decaying noise). Returns the expected click sample positions.
    let rate = 44_100u32;
    let frames = rate * seconds;
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).unwrap();
    let mut clicks = Vec::new();
    let mut noise: u32 = 0x1234_5678;
    let mut next_noise = || {
        noise = noise.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        ((noise >> 8) & 0xffff) as f32 / 32_768.0 - 1.0
    };
    let click_len = 220usize;
    for frame in 0..frames {
        let t = frame as f32 / rate as f32;
        let tau = std::f32::consts::TAU;
        let mut l = 0.25 * (t * 110.0 * tau).sin() + 0.08 * (t * 440.0 * tau).sin();
        let mut r = 0.25 * (t * 110.0 * tau).sin() + 0.08 * (t * 660.0 * tau).sin();
        // A click starts at each 0.25 + 0.5*k second mark.
        let k = ((frame as f32 / rate as f32 - 0.25) / 0.5).floor();
        let start = (0.25 + 0.5 * k.max(0.0)) * rate as f32;
        let offset = frame as f32 - start;
        if k >= 0.0 && offset >= 0.0 && offset < click_len as f32 {
            let env = (1.0 - offset / click_len as f32).powi(2) * 0.6;
            let n = next_noise() * env;
            l += n;
            r += n;
            if offset < 1.0 && clicks.last() != Some(&(start as i64)) {
                clicks.push(start as i64);
            }
        }
        let l = (l.clamp(-1.0, 1.0) * 32_767.0) as i16;
        let r = (r.clamp(-1.0, 1.0) * 32_767.0) as i16;
        writer.write_sample(l).unwrap();
        writer.write_sample(r).unwrap();
    }
    writer.finalize().unwrap();
    clicks
}

fn read_wav(path: &Path) -> (hound::WavSpec, Vec<i16>) {
    let mut reader = hound::WavReader::open(path).unwrap();
    let spec = reader.spec();
    let samples: Vec<i16> = reader.samples::<i16>().map(|s| s.unwrap()).collect();
    (spec, samples)
}

fn mono_dft(samples: &[i16], start_frame: usize, frames: usize, freq: f32, rate: f32) -> f32 {
    let mut sum = 0.0f32;
    for i in 0..frames {
        let t = i as f32 / rate;
        sum += samples[(start_frame + i) * 2] as f32 * (t * freq * std::f32::consts::TAU).sin();
    }
    sum.abs()
}

#[test]
fn missing_engine_does_not_panic() {
    let _ = chordai_app::stems_engine::available();
}

#[test]
#[ignore = "runs the real Demucs engine; needs the host lib and model (scripts/build-stems-engine.sh host --model)"]
fn synthetic_mix_separates_accurately_and_keeps_timing() {
    assert!(
        model().is_file(),
        "model missing at {}; run scripts/build-stems-engine.sh host --model",
        model().display()
    );
    assert!(
        chordai_app::stems_engine::available(),
        "host lib missing; run scripts/build-stems-engine.sh host"
    );
    chordai_app::stems_engine::load_model(&model()).unwrap();

    let dir = test_dir("synthetic");
    let wav = dir.join("mix.wav");
    let raw = dir.join("mix.raw");
    let prepared = dir.join("prepared.raw");
    let out = dir.join("stems");
    std::fs::create_dir_all(&out).unwrap();
    let clicks = write_synthetic_mix(&wav, 8);
    assert_eq!(clicks.len(), 16, "expected 16 clicks, got {}", clicks.len());

    let rate = decode_stereo_raw(&wav, &raw).unwrap();
    assert_eq!(rate, 44_100);
    chordai_app::stems_engine::prepare_input(&raw, rate, 2, &prepared, &mut |_, _| true).unwrap();
    let started = std::time::Instant::now();
    let mut stages = 0;
    let cancelled = chordai_app::stems_engine::separate(&prepared, &out, 1, 2, false, &mut |_, _| {
        stages += 1;
        true
    })
    .unwrap();
    let elapsed = started.elapsed().as_secs_f32();
    assert!(!cancelled);
    assert!(stages > 0, "progress was reported");
    eprintln!(
        "8 s synthetic song separated in {elapsed:.1}s (real-time factor {:.2}x)",
        8.0 / elapsed.max(0.001)
    );

    let (_, input) = read_wav(&wav);
    let input_frames = input.len() / 2;
    let mut stems = Vec::new();
    for name in chordai_core::stems::STEM_NAMES {
        let path = out.join(format!("{name}.wav"));
        assert!(path.is_file(), "missing {name}.wav");
        let (spec, samples) = read_wav(&path);
        assert_eq!(spec.channels, 2, "{name} channels");
        assert_eq!(spec.sample_rate, 44_100, "{name} rate");
        assert_eq!(spec.bits_per_sample, 16, "{name} bits");
        assert_eq!(samples.len() / 2, input_frames, "{name} length");
        stems.push((name, samples));
    }

    // Sum of stems should reconstruct the input well.
    let mut dot = 0.0f64;
    let mut input_energy = 0.0f64;
    let mut sum_energy = 0.0f64;
    for frame in 0..input_frames {
        for ch in 0..2 {
            let index = frame * 2 + ch;
            let target = input[index] as f64;
            let sum: f64 = stems.iter().map(|(_, s)| s[index] as f64).sum();
            dot += target * sum;
            input_energy += target * target;
            sum_energy += sum * sum;
        }
    }
    let correlation = dot / (input_energy * sum_energy).sqrt();
    eprintln!("sum-of-stems correlation {correlation:.4}");
    assert!(
        correlation > 0.95,
        "sum of stems does not match the input: {correlation}"
    );

    // The 110 Hz bass tone belongs to bass.wav.
    let mut bass_scores: Vec<(String, f32)> = stems
        .iter()
        .map(|(name, samples)| {
            (
                name.to_string(),
                mono_dft(samples, 44_100, 44_100, 110.0, 44_100.0),
            )
        })
        .collect();
    bass_scores.sort_by(|a, b| b.1.total_cmp(&a.1));
    eprintln!("110 Hz energy: {bass_scores:?}");
    assert_eq!(bass_scores[0].0, "bass", "bass tone went to the wrong stem");

    // Clicks in drums.wav stay aligned with the source positions (within 5 ms).
    let drums = &stems.iter().find(|(name, _)| *name == "drums").unwrap().1;
    for click in &clicks {
        let centre = *click as usize;
        let lo = centre.saturating_sub(2205);
        let hi = (centre + 2205).min(input_frames);
        let mut best = lo;
        let mut peak = 0i32;
        for frame in lo..hi {
            let value = drums[frame * 2].abs() as i32 + drums[frame * 2 + 1].abs() as i32;
            if value > peak {
                peak = value;
                best = frame;
            }
        }
        let offset = best as i64 - *click;
        assert!(
            offset.abs() <= 220,
            "click near {click} landed at {best} (offset {offset} samples)"
        );
    }
}

/// Time and memory for a real song clip, on the host CPU only.
///
/// Set `CHORDAI_STEMS_CLIP` to an audio file and `CHORDAI_STEMS_OUT` to an empty
/// folder for the six WAVs, then run:
/// `cargo test --release -p chordai-app --test stems_engine -- --ignored benchmark_real_clip --nocapture`
#[test]
#[ignore = "benchmark; needs the host lib, model and CHORDAI_STEMS_CLIP"]
fn benchmark_real_clip() {
    let clip = std::env::var("CHORDAI_STEMS_CLIP").expect("set CHORDAI_STEMS_CLIP");
    let out = PathBuf::from(std::env::var("CHORDAI_STEMS_OUT").expect("set CHORDAI_STEMS_OUT"));
    assert!(
        model().is_file(),
        "model missing; run scripts/build-stems-engine.sh host --model"
    );
    assert!(chordai_app::stems_engine::available(), "host lib missing");
    chordai_app::stems_engine::load_model(&model()).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    let work = test_dir("benchmark");
    let raw = work.join("input.raw");
    let prepared = work.join("prepared.raw");
    let rate = decode_stereo_raw(Path::new(&clip), &raw).unwrap();
    let frames: u64 = std::fs::metadata(&raw).unwrap().len() / 8;
    let seconds = frames as f32 / rate as f32;
    chordai_app::stems_engine::prepare_input(&raw, rate, 2, &prepared, &mut |_, _| true).unwrap();
    let started = std::time::Instant::now();
    let cancelled =
        chordai_app::stems_engine::separate(&prepared, &out, 1, 1, false, &mut |_, _| true).unwrap();
    let elapsed = started.elapsed().as_secs_f32();
    assert!(!cancelled);
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let peak = status
        .lines()
        .find(|line| line.starts_with("VmHWM:"))
        .unwrap_or("VmHWM: unknown");
    eprintln!(
        "real clip {seconds:.1} s separated in {elapsed:.1}s (real-time factor {:.2}x), {peak}",
        seconds / elapsed.max(0.001)
    );
    let _ = std::fs::remove_dir_all(&work);
}
