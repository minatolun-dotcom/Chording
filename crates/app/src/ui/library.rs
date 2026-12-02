#[cfg(not(target_os = "android"))]
use std::path::PathBuf;

use chordai_core::library::LibraryEntry;
use eframe::egui::{
    self, Align2, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};

use crate::app::{ChordaiApp, Screen};
use crate::ui::theme;

pub fn show(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    app.scan_inbox_if_due();

    let entries: Vec<LibraryEntry> = app
        .library
        .as_ref()
        .map(|library| library.entries().to_vec())
        .unwrap_or_default();

    ui.add_space(4.0);
    theme::title(ui, "Your songs");
    ui.add_space(1.0);
    theme::caption(
        ui,
        match entries.len() {
            0 => "No songs yet".to_string(),
            1 => "1 song on this device".to_string(),
            count => format!("{count} songs on this device"),
        },
    );
    ui.add_space(14.0);

    import_card(app, ui);

    ui.add_space(10.0);
    if entries.is_empty() {
        empty_state(ui);
        return;
    }

    ui.horizontal(|ui| {
        theme::section(ui, "Recent");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            theme::caption(ui, "Newest first");
        });
    });
    ui.add_space(4.0);

    // The page does not scroll. The list is the only part that may, and only
    // when there are more songs than the screen can hold, so every song stays
    // reachable without the whole page moving.
    let height = (ui.clip_rect().bottom() - ui.cursor().top() - 8.0).max(96.0);
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        Vec2::new(width, height),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            egui::ScrollArea::vertical()
                .id_salt("song_list")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(width);
                    for entry in entries.iter().rev() {
                        song_row(app, ui, entry);
                        ui.add_space(6.0);
                    }
                });
        },
    );
}

fn import_card(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let busy = app.is_busy();
    theme::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Add a song")
                    .font(theme::semibold(16.0))
                    .color(theme::CREAM),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if busy {
                    ui.spinner();
                    theme::caption(ui, "working…");
                }
            });
        });
        ui.add_space(8.0);
        if theme::primary_button(ui, "Choose audio file", ui.available_width()).clicked() {
            pick_file(app);
        }

        ui.add_space(8.0);
        let gap = 10.0;
        let input_width = (ui.available_width() - 64.0 - gap).max(120.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            theme::text_field(ui, &mut app.url_input, "Paste a link", input_width);
            let fill = if busy { theme::SURFACE_2 } else { theme::CREAM };
            let color = if busy { theme::MUTED } else { theme::NAVY };
            let response = ui.add_sized(
                Vec2::new(64.0, 48.0),
                egui::Button::new(
                    RichText::new("Add")
                        .font(theme::semibold(14.0))
                        .color(color),
                )
                .fill(fill)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(12)),
            );
            if response.clicked() && !busy {
                add_url(app);
            }
        });
    });
}

fn empty_state(ui: &mut egui::Ui) {
    theme::card(ui, |ui| {
        crate::ui::chord_sketch(ui, 100.0);
        ui.add_space(2.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new("Your first song goes here")
                    .font(theme::semibold(17.0))
                    .color(theme::INK),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new("Import a track to see its chords, key and tempo.")
                    .font(theme::regular(13.5))
                    .color(theme::MUTED),
            );
        });
    });
}

fn song_row(app: &mut ChordaiApp, ui: &mut egui::Ui, entry: &LibraryEntry) {
    let width = ui.available_width();
    let height = 72.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let trash_rect = Rect::from_center_size(
        Pos2::new(rect.right() - 24.0, rect.center().y),
        Vec2::splat(40.0),
    );
    let open_rect = Rect::from_min_max(rect.min, Pos2::new(trash_rect.left() - 4.0, rect.max.y));
    let id = ui.scope_id().with(("song", &entry.id));
    let open = ui.interact(open_rect, id.with("open"), Sense::click());
    let trash = ui.interact(trash_rect, id.with("trash"), Sense::click());

    let selected = app.selected_id.as_deref() == Some(entry.id.as_str());
    let painter = ui.painter();
    let fill = if selected || open.hovered() {
        theme::SURFACE_2
    } else {
        theme::SURFACE
    };
    painter.rect_filled(rect, CornerRadius::same(16), fill);
    if selected {
        painter.rect_stroke(
            rect,
            CornerRadius::same(16),
            Stroke::new(1.0, theme::CREAM.gamma_multiply(0.45)),
            StrokeKind::Inside,
        );
    }

    let cover_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 10.0, rect.center().y - 24.0),
        Vec2::splat(48.0),
    );
    theme::paint_cover(painter, cover_rect, &entry.title);

    let text_left = cover_rect.right() + 12.0;
    let text_right = trash_rect.left() - 6.0;
    let title = elide(
        ui,
        &entry.title,
        theme::medium(15.0),
        (text_right - text_left).max(40.0),
    );
    painter.text(
        Pos2::new(text_left, rect.top() + 22.0),
        Align2::LEFT_CENTER,
        title,
        theme::medium(15.0),
        theme::INK,
    );
    let state = if entry.analysis_file.is_some() {
        "Analysed"
    } else {
        "Not analysed"
    };
    painter.text(
        Pos2::new(text_left, rect.top() + 43.0),
        Align2::LEFT_CENTER,
        format!("{} · {state}", source_label(&entry.origin)),
        theme::regular(11.5),
        theme::MUTED,
    );

    let chevron = Rect::from_center_size(
        Pos2::new(trash_rect.left() - 12.0, rect.center().y),
        Vec2::splat(18.0),
    );
    theme::draw_icon(
        painter,
        theme::Icon::ChevronRight,
        chevron,
        theme::MUTED.gamma_multiply(0.8),
    );
    if trash.hovered() {
        painter.rect_filled(trash_rect, CornerRadius::same(12), theme::SURFACE_3);
    }
    theme::draw_icon(
        ui.painter(),
        theme::Icon::Trash,
        Rect::from_center_size(trash_rect.center(), Vec2::splat(21.0)),
        if trash.hovered() {
            theme::DANGER
        } else {
            theme::MUTED
        },
    );

    if open.clicked() {
        app.select_entry(&entry.id);
        app.screen = Screen::Analysis;
    }
    if trash.clicked() {
        app.confirm_delete = if app.confirm_delete.as_deref() == Some(entry.id.as_str()) {
            None
        } else {
            Some(entry.id.clone())
        };
    }

    if app.confirm_delete.as_deref() == Some(entry.id.as_str()) {
        ui.add_space(4.0);
        delete_confirm(app, ui, entry);
        ui.add_space(4.0);
    }
}

fn delete_confirm(app: &mut ChordaiApp, ui: &mut egui::Ui, entry: &LibraryEntry) {
    theme::inset(ui, |ui| {
        ui.label(
            RichText::new(format!("Delete “{}”?", entry.title))
                .font(theme::medium(14.0))
                .color(theme::INK),
        );
        ui.add_space(2.0);
        theme::caption(ui, "The audio and its analysis will be removed.");
        ui.add_space(10.0);
        let width = (ui.available_width() - 10.0) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if theme::secondary_button(ui, "Keep", width).clicked() {
                app.confirm_delete = None;
            }
            let delete = ui.add_sized(
                Vec2::new(width, 46.0),
                egui::Button::new(
                    RichText::new("Delete")
                        .font(theme::semibold(14.5))
                        .color(theme::INK),
                )
                .fill(theme::DANGER)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(14)),
            );
            if delete.clicked() {
                app.delete_entry(&entry.id);
            }
        });
    });
}

fn elide(ui: &egui::Ui, text: &str, font: egui::FontId, width: f32) -> String {
    if ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), theme::INK)
        .size()
        .x
        <= width
    {
        return text.to_string();
    }
    let mut result = String::new();
    for character in text.chars() {
        let mut candidate = result.clone();
        candidate.push(character);
        candidate.push('…');
        if ui
            .painter()
            .layout_no_wrap(candidate, font.clone(), theme::INK)
            .size()
            .x
            > width
        {
            break;
        }
        result.push(character);
    }
    format!("{}…", result.trim_end())
}

fn source_label(origin: &str) -> String {
    match origin {
        "local" => "From this device".to_string(),
        "inbox" => "Imported".to_string(),
        other => other.to_string(),
    }
}

fn add_url(app: &mut ChordaiApp) {
    let url = app.url_input.trim().to_string();
    if url.is_empty() {
        app.set_status("Paste a link first.");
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
    app.set_status("Downloading…");
    app.start_download(url, destination, inbox);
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
fn pick_file(app: &mut ChordaiApp) {
    let Some(android_app) = app.android_app.clone() else {
        app.set_status("Android app handle is unavailable.");
        return;
    };
    match crate::android::launch_picker(&android_app, &app.inbox()) {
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
            app.screen = Screen::Analysis;
        }
        Some(Err(err)) => app.set_status(format!("Import failed: {err}")),
        None => app.set_status("Library is not available."),
    }
}
