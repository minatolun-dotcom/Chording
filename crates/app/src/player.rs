//! Audio playback for the Song screen.
//!
//! Android uses the platform `MediaPlayer` through a tiny Java helper, so no
//! extra native audio backend is linked into the APK. Desktop builds play the
//! decoded PCM with rodio while developing the UI on a host.

use std::path::Path;

#[cfg(target_os = "android")]
mod android {
    use std::path::Path;

    use jni::{JValue, jni_sig, jni_str};
    use winit::platform::android::activity::AndroidApp;

    fn with_env<T>(
        app: Option<&AndroidApp>,
        call: impl FnOnce(&mut jni::Env<'_>) -> Result<T, jni::errors::Error>,
    ) -> Option<T> {
        let vm_ptr = app.map(|app| app.vm_as_ptr() as usize).unwrap_or(0);
        if vm_ptr == 0 {
            return None;
        }
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let vm = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) };
            vm.attach_current_thread(|env| call(env)).ok()
        }));
        outcome.ok().flatten()
    }

    pub(super) struct Backend {
        app: Option<AndroidApp>,
    }

    impl Backend {
        pub(super) fn new(app: Option<AndroidApp>) -> Self {
            Self { app }
        }

        pub(super) fn open(&self, path: &Path) -> Result<(), String> {
            let path = path.to_string_lossy().into_owned();
            let opened = with_env(self.app.as_ref(), |env| {
                let value = env.new_string(path)?;
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioPlayer"),
                    jni_str!("open"),
                    jni_sig!("(Ljava/lang/String;)Z"),
                    &[JValue::from(&value)],
                )?
                .z()
            });
            if opened == Some(true) {
                Ok(())
            } else {
                Err("Android could not open that audio file".to_string())
            }
        }

        pub(super) fn start(&self) -> Result<(), String> {
            let started = with_env(self.app.as_ref(), |env| {
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioPlayer"),
                    jni_str!("start"),
                    jni_sig!("()Z"),
                    &[],
                )?
                .z()
            });
            if started == Some(true) {
                Ok(())
            } else {
                Err("Android could not start playback".to_string())
            }
        }

        pub(super) fn pause(&self) {
            let _ = with_env(self.app.as_ref(), |env| {
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioPlayer"),
                    jni_str!("pause"),
                    jni_sig!("()V"),
                    &[],
                )?;
                Ok(())
            });
        }

        pub(super) fn resume(&self) -> Result<(), String> {
            let resumed = with_env(self.app.as_ref(), |env| {
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioPlayer"),
                    jni_str!("resume"),
                    jni_sig!("()Z"),
                    &[],
                )?
                .z()
            });
            if resumed == Some(true) {
                Ok(())
            } else {
                Err("Android could not resume playback".to_string())
            }
        }

        pub(super) fn seek(&self, seconds: f32) {
            let milliseconds = (seconds.max(0.0) * 1000.0) as i32;
            let _ = with_env(self.app.as_ref(), |env| {
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioPlayer"),
                    jni_str!("seekTo"),
                    jni_sig!("(I)V"),
                    &[JValue::from(milliseconds)],
                )?;
                Ok(())
            });
        }

        pub(super) fn position(&self) -> Option<f32> {
            with_env(self.app.as_ref(), |env| {
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioPlayer"),
                    jni_str!("positionMs"),
                    jni_sig!("()I"),
                    &[],
                )?
                .i()
            })
            .map(|milliseconds| milliseconds as f32 / 1000.0)
        }

        pub(super) fn is_playing(&self) -> bool {
            with_env(self.app.as_ref(), |env| {
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioPlayer"),
                    jni_str!("isPlaying"),
                    jni_sig!("()Z"),
                    &[],
                )?
                .z()
            })
            .unwrap_or(false)
        }

        pub(super) fn stop(&self) {
            let _ = with_env(self.app.as_ref(), |env| {
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioPlayer"),
                    jni_str!("stop"),
                    jni_sig!("()V"),
                    &[],
                )?;
                Ok(())
            });
        }
    }
}

#[cfg(not(target_os = "android"))]
mod desktop {
    use std::time::Instant;

    use chordai_core::audio::decode;

    pub(super) fn sample_index(sample_rate: u32, seconds: f32) -> usize {
        (seconds.max(0.0) * sample_rate as f32) as usize
    }

    pub(super) struct Backend {
        samples: Vec<f32>,
        played: f32,
        started: Instant,
        playing: bool,
        _stream: Option<rodio::OutputStream>,
        sink: Option<rodio::Sink>,
    }

    impl Backend {
        pub(super) fn new() -> Self {
            Self {
                samples: Vec::new(),
                played: 0.0,
                started: Instant::now(),
                playing: false,
                _stream: None,
                sink: None,
            }
        }

        fn duration(&self) -> f32 {
            self.samples.len() as f32 / chordai_core::audio::TARGET_SAMPLE_RATE as f32
        }

        pub(super) fn load(&mut self, path: &std::path::Path, from: f32) -> Result<(), String> {
            self.stop();
            let audio = decode(path).map_err(|error| error.to_string())?;
            self.samples = audio.samples;
            self.start_from(from)
        }

        fn start_from(&mut self, seconds: f32) -> Result<(), String> {
            if self.samples.is_empty() {
                return Err("No decoded audio to play".to_string());
            }
            let stream = rodio::OutputStreamBuilder::open_default_stream()
                .map_err(|error| error.to_string())?;
            let sink = rodio::Sink::connect_new(stream.mixer());
            let start = sample_index(chordai_core::audio::TARGET_SAMPLE_RATE, seconds)
                .min(self.samples.len() - 1);
            let source = rodio::buffer::SamplesBuffer::new(
                1,
                chordai_core::audio::TARGET_SAMPLE_RATE,
                self.samples[start..].to_vec(),
            );
            sink.append(source);
            sink.play();
            self._stream = Some(stream);
            self.sink = Some(sink);
            self.played = seconds;
            self.started = Instant::now();
            self.playing = true;
            Ok(())
        }

        pub(super) fn pause(&mut self) {
            if self.playing {
                self.played = self.position().unwrap_or(self.played);
                self.playing = false;
                if let Some(sink) = &self.sink {
                    sink.pause();
                }
            }
        }

        pub(super) fn resume(&mut self) -> Result<(), String> {
            if self.sink.is_some() {
                self.started = Instant::now();
                self.playing = true;
                if let Some(sink) = &self.sink {
                    sink.play();
                }
                Ok(())
            } else {
                Err("No audio loaded".to_string())
            }
        }

        pub(super) fn seek(&mut self, seconds: f32) {
            if self.playing {
                let _ = self.start_from(seconds);
            } else {
                self.played = seconds.min(self.duration());
            }
        }

        pub(super) fn position(&self) -> Option<f32> {
            if self.samples.is_empty() {
                return None;
            }
            let elapsed = if self.playing {
                self.started.elapsed().as_secs_f32()
            } else {
                0.0
            };
            Some((self.played + elapsed).min(self.duration()))
        }

        pub(super) fn is_playing(&self) -> bool {
            self.playing
        }

        pub(super) fn stop(&mut self) {
            if let Some(sink) = &self.sink {
                sink.stop();
            }
            self.sink = None;
            self._stream = None;
            self.played = 0.0;
            self.playing = false;
        }
    }
}

pub struct Player {
    #[cfg(target_os = "android")]
    inner: android::Backend,
    #[cfg(not(target_os = "android"))]
    inner: desktop::Backend,
}

impl Player {
    #[cfg(target_os = "android")]
    pub fn new(app: Option<winit::platform::android::activity::AndroidApp>) -> Self {
        Self {
            inner: android::Backend::new(app),
        }
    }

    #[cfg(not(target_os = "android"))]
    pub fn new() -> Self {
        Self {
            inner: desktop::Backend::new(),
        }
    }

    /// Load a file and start playing from `from` seconds.
    pub fn play(&mut self, path: &Path, from: f32) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            self.inner.open(path)?;
            self.inner.start()?;
            if from > 0.0 {
                self.inner.seek(from);
            }
            Ok(())
        }
        #[cfg(not(target_os = "android"))]
        self.inner.load(path, from)
    }

    pub fn pause(&mut self) {
        self.inner.pause();
    }

    pub fn resume(&mut self) -> Result<(), String> {
        self.inner.resume()
    }

    pub fn seek(&mut self, seconds: f32) {
        self.inner.seek(seconds);
    }

    pub fn position(&self) -> Option<f32> {
        self.inner.position()
    }

    pub fn is_playing(&self) -> bool {
        #[cfg(target_os = "android")]
        return self.inner.is_playing();
        #[cfg(not(target_os = "android"))]
        return self.inner.is_playing();
    }

    pub fn stop(&mut self) {
        self.inner.stop();
    }
}

#[cfg(not(target_os = "android"))]
impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    #[cfg(not(target_os = "android"))]
    #[test]
    fn seek_sample_is_clamped_to_zero() {
        assert_eq!(super::desktop::sample_index(44100, -3.0), 0);
        assert_eq!(super::desktop::sample_index(44100, 0.5), 22050);
    }

    #[cfg(target_os = "android")]
    #[test]
    fn android_backend_compiles() {}
}
