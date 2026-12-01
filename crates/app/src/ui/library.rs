#[cfg(not(target_os = "android"))]
use std::path::PathBuf;

use chordai_core::library::LibraryEntry;
use eframe::egui;

use crate::app::{ChordaiApp, Screen};

pub fn show(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    ui.heading("Library");

    ui.horizontal(|ui| {
        if ui.button("Pick file").clicked() {
            #[cfg(not(target_os = "android"))]
            pick_file(app);
            #[cfg(target_os = "android")]
            pick_file_android(app);
        }
        if ui.button("Refresh inbox").clicked() {
            scan_inbox(app);
        }
    });

    ui.horizontal(|ui| {
        ui.label("Audio URL:");
        ui.add(
            egui::TextEdit::singleline(&mut app.url_input)
                .hint_text("https://… or a YouTube / SoundCloud link")
                .desired_width(360.0),
        );
        if ui.button("Add URL").clicked() {
            add_url(app);
        }
    });

    // Android's picker drops files here; scanning is cheap when the inbox is empty.
    scan_inbox(app);

    let entries: Vec<LibraryEntry> = app
        .library
        .as_ref()
        .map(|library| library.entries().to_vec())
        .unwrap_or_default();

    ui.separator();
    if entries.is_empty() {
        ui.label("Nothing imported yet. Pick a file or paste an audio URL.");
        return;
    }

    let mut delete: Option<String> = None;
    egui::ScrollArea::vertical().show(ui, |ui| {
        for entry in &entries {
            ui.horizontal(|ui| {
                let selected = app.selected_id.as_deref() == Some(entry.id.as_str());
                if ui.selectable_label(selected, &entry.title).clicked() {
                    app.select_entry(&entry.id);
                    app.screen = Screen::Analysis;
                }
                ui.weak(&entry.origin);
                if entry.analysis_file.is_some() {
                    ui.weak("analysed");
                }
                if ui.button("Delete").clicked() {
                    delete = Some(entry.id.clone());
                }
            });
        }
    });

    if let Some(id) = delete {
        let result = app.library.as_mut().map(|library| library.remove(&id));
        match result {
            Some(Ok(())) => {
                if app.selected_id.as_deref() == Some(id.as_str()) {
                    app.selected_id = None;
                    app.analysis = None;
                    app.waveform.clear();
                }
                app.set_status("Entry deleted.");
            }
            Some(Err(err)) => app.set_status(format!("Delete failed: {err}")),
            None => app.set_status("Library is not available."),
        }
    }
}

fn scan_inbox(app: &mut ChordaiApp) {
    let inbox = app.inbox();
    let result = app
        .library
        .as_mut()
        .map(|library| library.scan_inbox(&inbox));
    match result {
        Some(Ok(imported)) if imported > 0 => {
            app.set_status(format!("Imported {imported} file(s)."));
        }
        Some(Err(err)) => app.set_status(format!("Inbox import failed: {err}")),
        _ => {}
    }
}

fn add_url(app: &mut ChordaiApp) {
    let url = app.url_input.trim().to_string();
    if url.is_empty() {
        app.set_status("Enter an audio URL first.");
        return;
    }
    if app.library.is_none() {
        app.set_status("Library is not available.");
        return;
    }

    let inbox = app.inbox();
    if let Err(err) = std::fs::create_dir_all(&inbox) {
        app.set_status(format!("Could not create inbox: {err}"));
        return;
    }
    let destination = inbox.join(file_name_for_url(&url));
    match chordai_core::source::download(&url, &destination) {
        Ok(()) => {
            let result = app
                .library
                .as_mut()
                .map(|library| library.scan_inbox(&inbox));
            match result {
                Some(Ok(imported)) => {
                    app.url_input.clear();
                    app.set_status(format!("Downloaded and imported {imported} file(s)."));
                }
                Some(Err(err)) => app.set_status(format!("Import failed: {err}")),
                None => app.set_status("Library is not available."),
            }
        }
        Err(err) => app.set_status(format!("Download failed: {err}")),
    }
}

fn file_name_for_url(url: &str) -> String {
    let without_fragment = url.split(['?', '#']).next().unwrap_or(url);
    let last = without_fragment
        .rsplit('/')
        .next()
        .unwrap_or("import")
        .to_string();
    let cleaned: String = last
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "import.mp3".to_string()
    } else if cleaned.contains('.') {
        cleaned
    } else {
        format!("{cleaned}.mp3")
    }
}

#[cfg(target_os = "android")]
fn pick_file_android(app: &mut ChordaiApp) {
    let Some(android_app) = app.android_app.clone() else {
        app.set_status("Android app handle is unavailable.");
        return;
    };
    match crate::android::launch_picker(&android_app) {
        Ok(()) => app.set_status("Opening the file picker…"),
        Err(err) => app.set_status(err),
    }
}

#[cfg(not(target_os = "android"))]
fn pick_file(app: &mut ChordaiApp) {
    let Some(path): Option<PathBuf> = rfd::FileDialog::new()
        .add_filter(
            "Audio",
            &["mp3", "m4a", "aac", "wav", "flac", "ogg", "opus", "webm"],
        )
        .pick_file()
    else {
        return;
    };
    let title = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Untitled".to_string());
    let result = app
        .library
        .as_mut()
        .map(|library| library.add(&title, &path, "local"));
    match result {
        Some(Ok(id)) => {
            app.set_status(format!("Imported {title}."));
            app.select_entry(&id);
        }
        Some(Err(err)) => app.set_status(format!("Import failed: {err}")),
        None => app.set_status("Library is not available."),
    }
}
