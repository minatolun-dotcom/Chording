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

    // The home page is only the search and two actions. Songs live in the
    // history overlay, so nothing competes with the search box.
    ui.add_space(14.0);
    theme::search_field(
        ui,
        &mut app.song_query,
        "Search songs",
        ui.available_width(),
    );
    ui.add_space(12.0);
    let gap = 10.0;
    let button_width = (ui.available_width() - gap) / 2.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        if action_button(ui, theme::Icon::Upload, "Upload", true, true, button_width).clicked() {
            app.upload_open = true;
        }
        if action_button(
            ui,
            theme::Icon::History,
            "History",
            false,
            !entries.is_empty(),
            button_width,
        )
        .clicked()
        {
            app.history_open = true;
        }
    });
    if entries.is_empty() {
        ui.add_space(16.0);
        theme::caption(ui, "No songs yet. Upload one to get started.");
    }

    let query = app.song_query.trim().to_lowercase();
    if !query.is_empty() {
        ui.add_space(18.0);
        let matches: Vec<&LibraryEntry> = entries
            .iter()
            .rev()
            .filter(|entry| {
                entry.title.to_lowercase().contains(&query)
                    || source_label(&entry.origin).to_lowercase().contains(&query)
            })
            .collect();
        if matches.is_empty() {
            theme::caption(ui, "No songs match that search.");
        } else {
            let height = (ui.clip_rect().bottom() - ui.cursor().top() - 8.0).max(96.0);
            let width = ui.available_width();
            ui.allocate_ui_with_layout(
                Vec2::new(width, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("song_search")
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.set_width(width);
                            for entry in matches {
                                song_row(app, ui, entry);
                                ui.add_space(6.0);
                            }
                        });
                },
            );
        }
    }

    if app.history_open {
        history_modal(app, ui, &entries);
    }
    if app.upload_open {
        upload_modal(app, ui);
    }
}

/// One of the two home actions. Upload is the only filled control on the page;
/// History is quieter and dims when there is nothing to list.
fn action_button(
    ui: &mut egui::Ui,
    icon: theme::Icon,
    label: &str,
    primary: bool,
    enabled: bool,
    width: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 58.0), Sense::click());
    let (fill, ink) = if !enabled {
        (theme::SURFACE, theme::MUTED.gamma_multiply(0.55))
    } else if primary {
        let fill = if response.is_pointer_button_down_on() {
            theme::CREAM.gamma_multiply(0.84)
        } else if response.hovered() {
            theme::CREAM.gamma_multiply(0.93)
        } else {
            theme::CREAM
        };
        (fill, theme::NAVY)
    } else {
        let fill = if response.is_pointer_button_down_on() {
            theme::SURFACE_3.gamma_multiply(0.8)
        } else if response.hovered() {
            theme::SURFACE_3
        } else {
            theme::SURFACE_2
        };
        (fill, theme::INK)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(16), fill);
    if !primary {
        painter.rect_stroke(
            rect,
            CornerRadius::same(16),
            Stroke::new(1.0, theme::LINE),
            StrokeKind::Inside,
        );
    }
    theme::draw_icon(
        painter,
        icon,
        Rect::from_center_size(
            Pos2::new(rect.left() + 26.0, rect.center().y),
            Vec2::splat(22.0),
        ),
        ink,
    );
    painter.text(
        Pos2::new(rect.left() + 46.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        theme::semibold(14.5),
        ink,
    );
    response
}

fn overlay_frame() -> egui::Frame {
    egui::Frame::default()
        .fill(theme::BG_DEEP)
        .corner_radius(CornerRadius::same(22))
        .inner_margin(egui::Margin::same(16))
        .stroke(Stroke::new(1.0, theme::LINE))
}

/// The song list, opened from History. The home page itself never shows it.
fn history_modal(app: &mut ChordaiApp, ui: &mut egui::Ui, entries: &[LibraryEntry]) {
    let screen = ui.ctx().content_rect();
    let width = (screen.width() - 56.0).min(430.0);
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::unique("song_history"))
        .frame(overlay_frame())
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("History")
                        .font(theme::semibold(19.0))
                        .color(theme::CREAM),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::icon_button(ui, theme::Icon::Close, theme::MUTED).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(8.0);
            if entries.is_empty() {
                theme::caption(ui, "No songs yet.");
                return;
            }
            let height = (screen.height() * 0.56).min(520.0);
            egui::ScrollArea::vertical()
                .id_salt("history_list")
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(width);
                    for entry in entries.iter().rev() {
                        song_row(app, ui, entry);
                        ui.add_space(6.0);
                    }
                });
        });
    if close || modal.should_close() {
        app.history_open = false;
    }
}

/// Adding a song lives behind the Upload button: choose a file, or paste a
/// link. The home page carries neither field until the user asks for it.
fn upload_modal(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let screen = ui.ctx().content_rect();
    let width = (screen.width() - 56.0).min(380.0);
    let busy = app.is_busy();
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::unique("upload_song"))
        .frame(overlay_frame())
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Add a song")
                        .font(theme::semibold(19.0))
                        .color(theme::CREAM),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::icon_button(ui, theme::Icon::Close, theme::MUTED).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(14.0);
            if theme::primary_button(ui, "Choose audio file", width).clicked() {
                pick_file(app);
                close = true;
            }
            ui.add_space(16.0);
            theme::caption(ui, "or paste a link");
            ui.add_space(6.0);
            let gap = 8.0;
            let input_width = (width - 64.0 - gap).max(120.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                theme::text_field(ui, &mut app.url_input, "https://…", input_width);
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
                    close = true;
                }
            });
        });
    if close || modal.should_close() {
        app.upload_open = false;
    }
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
        app.history_open = false;
        app.upload_open = false;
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
