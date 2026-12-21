//! Audio playback for the Song screen.
//!
//! Android uses the platform `MediaPlayer` through a tiny Java helper, so no
//! extra native audio backend is linked into the APK. Desktop builds play the
//! decoded PCM with rodio while developing the UI on a host.

use std::path::Path;
use std::time::{Duration, Instant};

/// How often the platform clock is sampled. The position is extrapolated
/// between samples from the monotonic clock so the playhead moves every frame
/// without waiting on a JNI call. Frequent reads added work on the Java thread
/// and could jitter, so one reading a second is enough to confirm playback and
/// catch real drift.
const SAMPLE_INTERVAL: Duration = Duration::from_millis(1000);

/// How long the platform player may report "not playing" while it prepares a
/// freshly opened file. Cold devices can take several seconds.
const PREPARE_GRACE: Duration = Duration::from_secs(5);

/// How long readings right after a seek may still describe the old position.
const SEEK_GUARD: Duration = Duration::from_millis(1500);

/// Error between the clock and a platform sample that is treated as a real
/// jump instead of a small correction.
const SNAP_ERROR: f32 = 0.75;

/// Largest playback-rate change used to ease out a small clock error. A tiny
/// correction keeps the playhead moving at a steady pace instead of visibly
/// speeding up or slowing down after each platform sample.
const DRIFT_LIMIT: f32 = 0.02;

#[cfg(target_os = "android")]
mod android {
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};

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
        /// True while the stem mixer is the active player.
        stems: AtomicBool,
    }

    impl Backend {
        pub(super) fn new(app: Option<AndroidApp>) -> Self {
            Self {
                app,
                samples: std::sync::mpsc::channel(),
                stems: AtomicBool::new(false),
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
            let stems = self.stems.load(Ordering::Relaxed);
            app.run_on_java_main_thread(Box::new(move || {
                let vm = unsafe { jni::JavaVM::from_raw(vm as *mut jni::sys::JavaVM) };
                let result = vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
                    let (playing, position) = if stems {
                        let playing = env
                            .call_static_method(
                                jni_str!("com/chordairust/app/StemPlayer"),
                                jni_str!("isPlaying"),
                                jni_sig!("()Z"),
                                &[],
                            )?
                            .z()?;
                        let position = env
                            .call_static_method(
                                jni_str!("com/chordairust/app/StemPlayer"),
                                jni_str!("positionMs"),
                                jni_sig!("()I"),
                                &[],
                            )?
                            .i()?;
                        (playing, position)
                    } else {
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
                        (playing, position)
                    };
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
            self.stems.store(false, Ordering::Relaxed);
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

        pub(super) fn open_stems(
            &self,
            dir: &Path,
            gains: [f32; 6],
            from: f32,
        ) -> Result<(), String> {
            self.stems.store(true, Ordering::Relaxed);
            let dir = dir.to_string_lossy().into_owned();
            post(self.app.as_ref(), move |env| {
                let value = env.new_string(dir)?;
                let returned = env
                    .call_static_method(
                        jni_str!("com/chordairust/app/StemPlayer"),
                        jni_str!("open"),
                        jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
                        &[JValue::from(&value)],
                    )?
                    .l()?;
                if !returned.as_raw().is_null() {
                    let string = unsafe { jni::objects::JString::from_raw(env, returned.as_raw()) };
                    log::error!(
                        "Android could not open the stems: {}",
                        string.try_to_string(env)?
                    );
                }
                Ok(())
            });
            self.set_stem_gains(gains);
            if from > 0.0 {
                self.seek(from);
            }
            self.start()?;
            Ok(())
        }

        pub(super) fn set_stem_gains(&self, gains: [f32; 6]) {
            post(self.app.as_ref(), move |env| {
                let array = env.new_float_array(gains.len())?;
                array.set_region(env, 0, &gains)?;
                env.call_static_method(
                    jni_str!("com/chordairust/app/StemPlayer"),
                    jni_str!("setGains"),
                    jni_sig!("([F)V"),
                    &[JValue::from(&array)],
                )?;
                Ok(())
            });
        }

        pub(super) fn start(&self) -> Result<(), String> {
            let stems = self.stems.load(Ordering::Relaxed);
            post(self.app.as_ref(), move |env| {
                if stems {
                    env.call_static_method(
                        jni_str!("com/chordairust/app/StemPlayer"),
                        jni_str!("start"),
                        jni_sig!("()Z"),
                        &[],
                    )?;
                } else {
                    env.call_static_method(
                        jni_str!("com/chordairust/app/AudioPlayer"),
                        jni_str!("start"),
                        jni_sig!("()Z"),
                        &[],
                    )?;
                }
                Ok(())
            });
            Ok(())
        }

        pub(super) fn pause(&self) {
            let stems = self.stems.load(Ordering::Relaxed);
            post(self.app.as_ref(), move |env| {
                if stems {
                    env.call_static_method(
                        jni_str!("com/chordairust/app/StemPlayer"),
                        jni_str!("pause"),
                        jni_sig!("()V"),
                        &[],
                    )?;
                } else {
                    env.call_static_method(
                        jni_str!("com/chordairust/app/AudioPlayer"),
                        jni_str!("pause"),
                        jni_sig!("()V"),
                        &[],
                    )?;
                }
                Ok(())
            });
        }

        pub(super) fn resume(&self) -> Result<(), String> {
            let stems = self.stems.load(Ordering::Relaxed);
            post(self.app.as_ref(), move |env| {
                if stems {
                    env.call_static_method(
                        jni_str!("com/chordairust/app/StemPlayer"),
                        jni_str!("resume"),
                        jni_sig!("()Z"),
                        &[],
                    )?;
                } else {
                    env.call_static_method(
                        jni_str!("com/chordairust/app/AudioPlayer"),
                        jni_str!("resume"),
                        jni_sig!("()Z"),
                        &[],
                    )?;
                }
                Ok(())
            });
            Ok(())
        }

        pub(super) fn set_speed(&self, speed: f32) {
            if self.stems.load(Ordering::Relaxed) {
                return;
            }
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
            let stems = self.stems.load(Ordering::Relaxed);
            post(self.app.as_ref(), move |env| {
                if stems {
                    env.call_static_method(
                        jni_str!("com/chordairust/app/StemPlayer"),
                        jni_str!("seekTo"),
                        jni_sig!("(I)V"),
                        &[JValue::from(milliseconds)],
                    )?;
                } else {
                    env.call_static_method(
                        jni_str!("com/chordairust/app/AudioPlayer"),
                        jni_str!("seekTo"),
                        jni_sig!("(I)V"),
                        &[JValue::from(milliseconds)],
                    )?;
                }
                Ok(())
            });
        }

        pub(super) fn stop(&self) {
            let stems = self.stems.load(Ordering::Relaxed);
            post(self.app.as_ref(), move |env| {
                if stems {
                    env.call_static_method(
                        jni_str!("com/chordairust/app/StemPlayer"),
                        jni_str!("stop"),
                        jni_sig!("()V"),
                        &[],
                    )?;
                } else {
                    env.call_static_method(
                        jni_str!("com/chordairust/app/AudioPlayer"),
                        jni_str!("stop"),
                        jni_sig!("()V"),
                        &[],
                    )?;
                }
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
        /// Set while stem playback is active (desktop dev path).
        stems_dir: Option<std::path::PathBuf>,
        stem_gains: [f32; 6],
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
                stems_dir: None,
                stem_gains: [1.0; 6],
            }
        }

        pub(super) fn set_speed(&mut self, speed: f32) {
            if self.stems_dir.is_some() {
                return;
            }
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
            self.stems_dir = None;
            self.load_file(path, from)
        }

        fn load_file(&mut self, path: &std::path::Path, from: f32) -> Result<(), String> {
            self.stop();
            let audio = decode(path).map_err(|error| error.to_string())?;
            self.samples = audio.samples;
            self.start_from(from)
        }

        pub(super) fn play_stems(
            &mut self,
            dir: &std::path::Path,
            from: f32,
            gains: [f32; 6],
        ) -> Result<(), String> {
            self.stems_dir = Some(dir.to_path_buf());
            self.stem_gains = gains;
            self.load_mixed(from)
        }

        fn load_mixed(&mut self, from: f32) -> Result<(), String> {
            let dir = self
                .stems_dir
                .clone()
                .ok_or_else(|| "No stems loaded".to_string())?;
            let mix =
                std::env::temp_dir().join(format!("chordai-stems-mix-{}.wav", std::process::id()));
            chordai_core::stems::mix_stems_to_wav(&dir, &self.stem_gains, &mix)?;
            self.load_file(&mix, from)
        }

        pub(super) fn set_stem_gains(&mut self, gains: [f32; 6]) {
            self.stem_gains = gains;
            if self.stems_dir.is_some() {
                let was_playing = self.playing;
                let position = self.position().unwrap_or(self.played);
                let _ = self.load_mixed(position);
                if !was_playing {
                    self.pause();
                }
            }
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
    /// Extra playback rate used to ease small clock errors out instead of
    /// snapping the playhead on every platform sample.
    drift: f32,
    /// Target of the last seek and when it was requested. Samples still
    /// reporting the old position are ignored until a matching one arrives.
    seek_guard: Option<(f32, Instant)>,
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
            drift: 0.0,
            seek_guard: None,
        }
    }

    fn advance(&self) -> f32 {
        self.advance_at(Instant::now())
    }

    fn advance_at(&self, now: Instant) -> f32 {
        if !self.loaded {
            return 0.0;
        }
        let elapsed = if self.playing && self.started {
            let rate = (self.speed + self.drift).max(0.05);
            now.saturating_duration_since(self.anchor).as_secs_f32() * rate
        } else {
            0.0
        };
        (self.position + elapsed).max(0.0)
    }

    /// Fold one platform sample into the clock. The first sample after play
    /// anchors the clock at the real audio position. Later samples only ease
    /// out small errors through `drift`, so the playhead never steps back on
    /// the coarser platform position readings.
    fn follow(&mut self, target: f32, now: Instant) {
        if !self.started {
            self.position = target;
            self.anchor = now;
            self.started = true;
            self.drift = 0.0;
            return;
        }
        let predicted = self.advance_at(now);
        let error = target - predicted;
        if error.abs() > SNAP_ERROR {
            self.position = target;
            self.anchor = now;
            self.drift = 0.0;
        } else {
            let bound = DRIFT_LIMIT * self.speed.max(0.1);
            self.position = predicted;
            self.anchor = now;
            // Ignore sub-10 ms noise from the platform position (it updates in
            // small steps); larger errors are eased out over about a second.
            self.drift = if error.abs() <= 0.01 {
                0.0
            } else {
                (error / 1.0).clamp(-bound, bound)
            };
        }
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
        self.clock.requested_at = None;
        let now = Instant::now();
        if !playing {
            self.clock.position = position;
            self.clock.anchor = now;
            self.clock.playing = false;
            self.clock.started = false;
            self.clock.drift = 0.0;
            self.clock.seek_guard = None;
            return;
        }
        // A platform player can still report the pre-seek position for a few
        // frames after a seek. Ignore those readings instead of snapping back.
        if let Some((target, since)) = self.clock.seek_guard {
            if now.saturating_duration_since(since) >= SEEK_GUARD
                || (position - target).abs() <= 0.6
            {
                self.clock.seek_guard = None;
            } else {
                return;
            }
        }
        // Samples arrive a little after they are taken; advance the reported
        // position by that delay so it lines up with the frame's clock.
        let transit = now.saturating_duration_since(at).as_secs_f32().min(0.25);
        let target = position + transit * self.clock.speed;
        self.clock.playing = true;
        self.clock.follow(target, now);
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
        }
        #[cfg(not(target_os = "android"))]
        {
            self.inner.load(path, from)?;
        }
        self.begin_clock(from);
        Ok(())
    }

    /// Start playing the six stems of a song from `from` seconds, mixed with
    /// the given gains (engine order).
    pub fn play_stems(&mut self, dir: &Path, from: f32, gains: [f32; 6]) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            self.inner.open_stems(dir, gains, from)?;
        }
        #[cfg(not(target_os = "android"))]
        {
            self.inner.play_stems(dir, from, gains)?;
        }
        self.begin_clock(from);
        Ok(())
    }

    /// Change the stem gains while playing (engine order).
    pub fn set_stem_gains(&mut self, gains: [f32; 6]) {
        self.inner.set_stem_gains(gains);
    }

    fn begin_clock(&mut self, from: f32) {
        self.clock = Clock {
            loaded: true,
            playing: true,
            started: false,
            position: from,
            anchor: Instant::now(),
            // Ask on the next frame instead of waiting a full sample interval,
            // so confirmation arrives as early as possible.
            requested_sample_at: Instant::now()
                .checked_sub(SAMPLE_INTERVAL)
                .unwrap_or_else(Instant::now),
            speed: 1.0,
            requested_at: Some(Instant::now()),
            last_poll: None,
            drift: 0.0,
            seek_guard: (from > 0.0).then_some((from, Instant::now())),
        };
    }

    pub fn pause(&mut self) {
        self.inner.pause();
        self.clock.position = self.clock.advance();
        self.clock.playing = false;
        self.clock.requested_at = None;
        self.clock.anchor = Instant::now();
        self.clock.drift = 0.0;
    }

    pub fn resume(&mut self) -> Result<(), String> {
        let resumed = self.inner.resume();
        if resumed.is_ok() {
            self.clock.playing = true;
            // If playback had already begun before the pause, keep advancing
            // from where it stopped so the playhead never freezes or jumps on
            // resume. The next platform sample only eases out any error.
            if self.clock.started {
                self.clock.anchor = Instant::now();
                self.clock.drift = 0.0;
            }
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
        let target = seconds.max(0.0);
        self.clock.position = target;
        self.clock.anchor = now;
        self.clock.drift = 0.0;
        if self.clock.loaded {
            self.clock.seek_guard = Some((target, now));
        }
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
        self.clock.drift = 0.0;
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

    #[test]
    fn clock_smooths_small_corrections_without_stepping_back() {
        use std::time::{Duration, Instant};

        let mut clock = super::Clock::idle();
        clock.loaded = true;
        clock.playing = true;
        clock.started = true;
        clock.position = 1.0;
        clock.anchor = Instant::now() - Duration::from_millis(100);
        let before = clock.advance();
        assert!((1.095..=1.105).contains(&before), "position was {before}");

        // A sample 50 ms behind the extrapolated clock slows the clock down a
        // little but does not move the playhead backwards.
        let now = Instant::now();
        clock.follow(before - 0.05, now);
        let after = clock.advance_at(now);
        assert!(
            (after - before).abs() < 0.001,
            "jumped from {before} to {after}"
        );
        assert!(clock.drift < 0.0);

        // A real jump still snaps to the new position.
        clock.follow(5.0, now);
        assert!((clock.advance_at(now) - 5.0).abs() < 0.001);
    }

    #[test]
    fn clock_keeps_corrections_gentle_and_ignores_tiny_jitter() {
        use std::time::{Duration, Instant};

        let mut clock = super::Clock::idle();
        clock.loaded = true;
        clock.playing = true;
        clock.started = true;
        clock.position = 2.0;
        clock.anchor = Instant::now() - Duration::from_millis(100);
        let now = Instant::now();

        clock.follow(2.105, now);
        assert_eq!(clock.drift, 0.0, "5 ms jitter must not change the rate");

        let predicted = clock.advance_at(now);
        clock.follow(predicted + 0.5, now);
        assert!((clock.drift - super::DRIFT_LIMIT).abs() < 1.0e-6);
        let predicted = clock.advance_at(now);
        clock.follow(predicted - 0.5, now);
        assert!((clock.drift + super::DRIFT_LIMIT).abs() < 1.0e-6);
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
