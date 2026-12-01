pub mod android;
pub mod app;
pub mod ui;

pub use app::ChordaiApp;

#[cfg(target_os = "android")]
use winit::platform::android::activity::AndroidApp;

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
