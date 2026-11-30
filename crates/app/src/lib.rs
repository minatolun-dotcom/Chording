use eframe::egui;

#[cfg(target_os = "android")]
use winit::platform::android::activity::AndroidApp;

pub struct ChordaiApp {
    #[cfg(target_os = "android")]
    pub android_app: Option<AndroidApp>,
}

impl ChordaiApp {
    fn new(#[cfg(target_os = "android")] android_app: Option<AndroidApp>) -> Self {
        Self {
            #[cfg(target_os = "android")]
            android_app,
        }
    }
}

impl eframe::App for ChordaiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui.heading("Chord ai RS");
        ui.label("Chords, key and BPM from any song.");
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info),
    );
    let options = eframe::NativeOptions {
        android_app: Some(app.clone()),
        ..Default::default()
    };
    eframe::run_native(
        "Chord ai RS",
        options,
        Box::new(move |_cc| Ok(Box::new(ChordaiApp::new(Some(app.clone()))))),
    )
    .unwrap();
}

#[cfg(not(target_os = "android"))]
pub fn run() {
    eframe::run_native(
        "Chord ai RS",
        eframe::NativeOptions::default(),
        Box::new(|_cc| Ok(Box::new(ChordaiApp::new()))),
    )
    .unwrap();
}
