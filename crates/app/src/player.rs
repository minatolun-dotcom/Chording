//! Audio playback for the Song screen.
//!
//! Android uses the platform `MediaPlayer` through a tiny Java helper, so no
//! extra native audio backend is linked into the APK. Desktop builds play the
//! decoded PCM with rodio while developing the UI on a host.

use std::path::Path;
use std::time::{Duration, Instant};

/// How often the platform clock is sampled. The position is extrapolated
/// between samples so the playhead still moves every frame.
const SAMPLE_INTERVAL: Duration = Duration::from_millis(100);

/// How long the platform player may report "not playing" while it prepares a
/// freshly opened file. Cold devices can take several seconds.
const PREPARE_GRACE: Duration = Duration::from_secs(5);

#[cfg(target_os = "android")]
mod android {
    use std::path::Path;

    use jni::{JValue, jni_sig, jni_str};
    use winit::platform::android::activity::AndroidApp;

    // JNI `FindClass` uses the *system* class loader when called from an
    // attached native thread, so it cannot see the app's own `AudioPlayer`
    // class. Every call runs on Java's main thread, where the app class loader
    // is active.

    /// Fire-and-forget: post the call and let the UI carry on. Waiting for the
    /// Java main thread on every command stalled the frame, and turned into an
    /// ANR whenever that thread was busy (for example during a resize).
    fn post(
        app: Option<&AndroidApp>,
        call: impl FnOnce(&mut jni::Env<'_>) -> Result<(), jni::errors::Error> + Send + 'static,
    ) {
        let Some(app) = app else {
            return;
        };
        if app.vm_as_ptr().is_null() {
            return;
        }
        let worker = app.clone();
        let _ = app.run_on_java_main_thread(Box::new(move || {
            let vm = unsafe { jni::JavaVM::from_raw(worker.vm_as_ptr() as *mut jni::sys::JavaVM) };
            let result = vm.attach_current_thread(|env| {
                let outcome = call(env);
                if env.exception_check() {
                    env.exception_describe();
                    env.exception_clear();
                }
                outcome
            });
            if let Err(error) = result {
                log::error!("JNI call to the Android audio player failed: {error:?}");
            }
        }));
    }

    /// One reading of the platform player, timestamped when it was taken.
    #[derive(Clone, Copy)]
    struct Sample {
        playing: bool,
        position: f32,
        at: std::time::Instant,
    }

    pub(super) struct Backend {
        app: Option<AndroidApp>,
        samples: (
            std::sync::mpsc::Sender<Sample>,
            std::sync::mpsc::Receiver<Sample>,
        ),
    }

    impl Backend {
        pub(super) fn new(app: Option<AndroidApp>) -> Self {
            Self {
                app,
                samples: std::sync::mpsc::channel(),
            }
        }

        /// Ask the platform for one reading, without waiting for the answer.
        ///
        /// The posted closure captures only the VM pointer, never an
        /// `AndroidApp`: a long-lived clone makes the activity's `on_destroy`
        /// wait for it, which freezes the app when the window is recreated.
        pub(super) fn request_sample(&self) {
            let Some(app) = self.app.as_ref() else {
                return;
            };
            let vm = app.vm_as_ptr() as usize;
            if vm == 0 {
                return;
            }
            let sender = self.samples.0.clone();
            app.run_on_java_main_thread(Box::new(move || {
                let vm = unsafe { jni::JavaVM::from_raw(vm as *mut jni::sys::JavaVM) };
                let result = vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
                    let playing = env
                        .call_static_method(
                            jni_str!("com/chordairust/app/AudioPlayer"),
                            jni_str!("isPlaying"),
                            jni_sig!("()Z"),
                            &[],
                        )?
                        .z()?;
                    let position = env
                        .call_static_method(
                            jni_str!("com/chordairust/app/AudioPlayer"),
                            jni_str!("positionMs"),
                            jni_sig!("()I"),
                            &[],
                        )?
                        .i()?;
                    if env.exception_check() {
                        env.exception_describe();
                        env.exception_clear();
                    }
                    let _ = sender.send(Sample {
                        playing,
                        position: position.max(0) as f32 / 1000.0,
                        at: std::time::Instant::now(),
                    });
                    Ok(())
                });
                if let Err(error) = result {
                    log::error!("JNI call to the Android audio player failed: {error:?}");
                }
            }));
        }

        /// Newest reading, if one has arrived since the last call.
        pub(super) fn take_sample(&self) -> Option<(bool, f32, std::time::Instant)> {
            let mut latest = None;
            while let Ok(sample) = self.samples.1.try_recv() {
                latest = Some(sample);
            }
            latest.map(|sample| (sample.playing, sample.position, sample.at))
        }

        pub(super) fn open(&self, path: &Path) -> Result<(), String> {
            let path = path.to_string_lossy().into_owned();
            post(self.app.as_ref(), move |env| {
                let value = env.new_string(path)?;
                let returned = env
                    .call_static_method(
                        jni_str!("com/chordairust/app/AudioPlayer"),
                        jni_str!("open"),
                        jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
                        &[JValue::from(&value)],
                    )?
                    .l()?;
                if returned.as_raw().is_null() {
                    return Ok(());
                }
                let string = unsafe { jni::objects::JString::from_raw(env, returned.as_raw()) };
                log::error!(
                    "Android could not open that audio file: {}",
                    string.try_to_string(env)?
                );
                Ok(())
            });
            Ok(())
        }

        pub(super) fn start(&self) -> Result<(), String> {
            post(self.app.as_ref(), |env| {
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioPlayer"),
                    jni_str!("start"),
                    jni_sig!("()Z"),
                    &[],
                )?;
                Ok(())
            });
            Ok(())
        }

        pub(super) fn pause(&self) {
            post(self.app.as_ref(), |env| {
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
            post(self.app.as_ref(), |env| {
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioPlayer"),
                    jni_str!("resume"),
                    jni_sig!("()Z"),
                    &[],
                )?;
                Ok(())
            });
            Ok(())
        }

        pub(super) fn set_speed(&self, speed: f32) {
            post(self.app.as_ref(), move |env| {
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioPlayer"),
                    jni_str!("setSpeed"),
                    jni_sig!("(F)V"),
                    &[JValue::Float(speed)],
                )?;
                Ok(())
            });
        }

        pub(super) fn seek(&self, seconds: f32) {
            let milliseconds = (seconds.max(0.0) * 1000.0) as i32;
            post(self.app.as_ref(), move |env| {
                env.call_static_method(
                    jni_str!("com/chordairust/app/AudioPlayer"),
                    jni_str!("seekTo"),
                    jni_sig!("(I)V"),
                    &[JValue::from(milliseconds)],
                )?;
                Ok(())
            });
        }

        pub(super) fn stop(&self) {
            post(self.app.as_ref(), |env| {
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
        /// Playback rate, so `position` advances at the jog speed too.
        speed: f32,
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
                speed: 1.0,
                _stream: None,
                sink: None,
            }
        }

        pub(super) fn set_speed(&mut self, speed: f32) {
            let speed = speed.clamp(0.25, 4.0);
            if (speed - self.speed).abs() < 1.0e-3 {
                return;
            }
            if self.playing {
                self.played = self.position().unwrap_or(self.played);
                self.started = Instant::now();
            }
            self.speed = speed;
            if let Some(sink) = &self.sink {
                sink.set_speed(speed);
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
                self.started.elapsed().as_secs_f32() * self.speed
            } else {
                0.0
            };
            Some((self.played + elapsed).min(self.duration()))
        }

        pub(super) fn request_sample(&self) {}

        pub(super) fn take_sample(&self) -> Option<(bool, f32, Instant)> {
            self.position()
                .map(|position| (self.playing, position, Instant::now()))
        }

        pub(super) fn stop(&mut self) {
            if let Some(sink) = &self.sink {
                sink.stop();
            }
            self.sink = None;
            self._stream = None;
            self.played = 0.0;
            self.playing = false;
            self.speed = 1.0;
        }
    }
}

/// The UI-side view of the audio clock. The platform is the source of truth,
/// but it is only asked a few times a second; in between the position is
/// advanced from the last reading so the playhead moves every frame.
struct Clock {
    loaded: bool,
    playing: bool,
    /// False until the platform confirms playback has actually begun. A cold
    /// `MediaPlayer` can take a few hundred milliseconds to prepare, and the
    /// playhead must sit at the start rather than run ahead and snap back.
    started: bool,
    position: f32,
    anchor: Instant,
    /// When the platform was last asked for a sample.
    requested_sample_at: Instant,
    speed: f32,
    /// When play was requested. The platform reports `isPlaying == false`
    /// until it has prepared the file, which must not be mistaken for a stop.
    requested_at: Option<Instant>,
    /// Timestamp of the last sample folded into the clock.
    last_poll: Option<Instant>,
}

impl Clock {
    fn idle() -> Self {
        let now = Instant::now();
        Self {
            loaded: false,
            playing: false,
            started: false,
            position: 0.0,
            anchor: now,
            requested_sample_at: now,
            speed: 1.0,
            requested_at: None,
            last_poll: None,
        }
    }

    fn advance(&self) -> f32 {
        if !self.loaded {
            return 0.0;
        }
        let elapsed = if self.playing && self.started {
            self.anchor.elapsed().as_secs_f32() * self.speed
        } else {
            0.0
        };
        (self.position + elapsed).max(0.0)
    }
}

pub struct Player {
    #[cfg(target_os = "android")]
    inner: android::Backend,
    #[cfg(not(target_os = "android"))]
    inner: desktop::Backend,
    clock: Clock,
}

impl Player {
    #[cfg(target_os = "android")]
    pub fn new(app: Option<winit::platform::android::activity::AndroidApp>) -> Self {
        Self {
            inner: android::Backend::new(app),
            clock: Clock::idle(),
        }
    }

    #[cfg(not(target_os = "android"))]
    pub fn new() -> Self {
        Self {
            inner: desktop::Backend::new(),
            clock: Clock::idle(),
        }
    }

    /// Ask for a fresh clock reading if one is due, and fold in any answer.
    /// Never waits for the platform: the request is posted and the reply is
    /// collected on a later frame.
    pub fn tick(&mut self) {
        if !self.clock.playing {
            return;
        }
        if let Some((playing, position, at)) = self.inner.take_sample() {
            self.apply_sample(playing, position, at);
        }
        if self.clock.requested_sample_at.elapsed() >= SAMPLE_INTERVAL {
            self.clock.requested_sample_at = Instant::now();
            self.inner.request_sample();
        }
    }

    fn apply_sample(&mut self, playing: bool, position: f32, at: Instant) {
        if self.clock.last_poll == Some(at) {
            return;
        }
        // A sample taken before the last play/seek command still describes the
        // old position and must not win over the command.
        if self
            .clock
            .requested_at
            .is_some_and(|requested| at < requested)
        {
            return;
        }
        self.clock.last_poll = Some(at);
        let preparing = !playing
            && self
                .clock
                .requested_at
                .is_some_and(|requested| at.saturating_duration_since(requested) < PREPARE_GRACE);
        if preparing {
            return;
        }
        self.clock.position = position;
        self.clock.anchor = at;
        self.clock.requested_at = None;
        self.clock.playing = playing;
        // Wall-clock extrapolation starts with the first real playback sample,
        // not with the tap: otherwise the playhead runs during preparation and
        // jumps back when the audio clock catches up.
        self.clock.started = playing;
    }

    /// Load a file and start playing from `from` seconds.
    pub fn play(&mut self, path: &Path, from: f32) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            self.inner.open(path)?;
            // Queue the seek before the start so a first play away from zero
            // never sounds at 0:00 first. The posts preserve this order.
            if from > 0.0 {
                self.inner.seek(from);
            }
            self.inner.start()?;
            self.clock = Clock {
                loaded: true,
                playing: true,
                started: false,
                position: from,
                anchor: Instant::now(),
                // Ask on the next frame instead of waiting a full sample
                // interval, so confirmation arrives as early as possible.
                requested_sample_at: Instant::now()
                    .checked_sub(SAMPLE_INTERVAL)
                    .unwrap_or_else(Instant::now),
                speed: 1.0,
                requested_at: Some(Instant::now()),
                last_poll: None,
            };
            Ok(())
        }
        #[cfg(not(target_os = "android"))]
        {
            self.inner.load(path, from).inspect(|()| {
                self.clock = Clock {
                    loaded: true,
                    playing: true,
                    started: false,
                    position: from,
                    anchor: Instant::now(),
                    requested_sample_at: Instant::now()
                        .checked_sub(SAMPLE_INTERVAL)
                        .unwrap_or_else(Instant::now),
                    speed: 1.0,
                    requested_at: Some(Instant::now()),
                    last_poll: None,
                };
            })
        }
    }

    pub fn pause(&mut self) {
        self.inner.pause();
        self.clock.position = self.clock.advance();
        self.clock.playing = false;
        self.clock.started = false;
        self.clock.requested_at = None;
        self.clock.anchor = Instant::now();
    }

    pub fn resume(&mut self) -> Result<(), String> {
        let resumed = self.inner.resume();
        if resumed.is_ok() {
            self.clock.playing = true;
            self.clock.started = false;
            self.clock.anchor = Instant::now();
            self.clock.requested_at = Some(Instant::now());
            self.clock.requested_sample_at = Instant::now()
                .checked_sub(SAMPLE_INTERVAL)
                .unwrap_or_else(Instant::now);
            self.clock.last_poll = None;
        }
        resumed
    }

    pub fn seek(&mut self, seconds: f32) {
        self.inner.seek(seconds);
        let now = Instant::now();
        self.clock.position = seconds.max(0.0);
        self.clock.anchor = now;
        if self.clock.playing {
            // Ignore samples that still describe the pre-seek position.
            self.clock.requested_at = Some(now);
        }
    }

    /// Playback rate while jogging the waveform; 1.0 is normal speed.
    pub fn set_speed(&mut self, speed: f32) {
        let position = self.clock.advance();
        self.clock.position = position;
        self.clock.anchor = Instant::now();
        self.clock.speed = speed.max(0.01);
        self.inner.set_speed(speed);
    }

    pub fn position(&self) -> Option<f32> {
        self.clock.loaded.then(|| self.clock.advance())
    }

    pub fn is_playing(&self) -> bool {
        self.clock.playing
    }

    /// True when a file is open, so play can resume instead of reloading it.
    pub fn is_loaded(&self) -> bool {
        self.clock.loaded
    }

    pub fn stop(&mut self) {
        self.inner.stop();
        self.clock = Clock::idle();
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
    #[test]
    fn clock_holds_at_the_start_until_audio_confirms() {
        use std::time::{Duration, Instant};

        let mut clock = super::Clock::idle();
        clock.loaded = true;
        clock.playing = true;
        clock.started = false;
        clock.position = 0.0;
        // Even half a second after the tap, nothing has sounded yet.
        clock.anchor = Instant::now() - Duration::from_millis(500);
        assert_eq!(clock.advance(), 0.0);

        // The first playing sample anchors the clock and only then does the
        // playhead move, from the real audio position.
        clock.started = true;
        clock.position = 0.02;
        clock.anchor = Instant::now() - Duration::from_millis(100);
        let position = clock.advance();
        assert!((0.11..=0.13).contains(&position), "position was {position}");
    }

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
