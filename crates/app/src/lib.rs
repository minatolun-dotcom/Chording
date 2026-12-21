pub mod android;
pub mod app;
pub mod player;
pub mod search;
pub mod stems;
pub mod stems_engine;
#[cfg(not(feature = "revert-to-old-design"))]
pub mod tone;
pub mod tuner;
pub mod ui;
pub mod update;

#[cfg(test)]
mod preview;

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
        "Chording",
        options,
        Box::new(move |cc| {
            ui::theme::install(&cc.egui_ctx);
            android::listen_for_back(&cc.egui_ctx);
            Ok(Box::new(ChordaiApp::new(Some(app.clone()))))
        }),
    )
    .unwrap();
}

#[cfg(not(target_os = "android"))]
pub fn run() {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([420.0, 900.0])
            .with_min_inner_size([320.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Chording",
        options,
        Box::new(|cc| {
            ui::theme::install(&cc.egui_ctx);
            Ok(Box::new(ChordaiApp::new()))
        }),
    )
    .unwrap();
}
