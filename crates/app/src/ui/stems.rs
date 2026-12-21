//! The Stems tab: pick a song, split it into six tracks on this phone, mix
//! them with mute, solo and volume, play the mix, and export it as a WAV.

use std::time::Instant;

use chordai_core::library::LibraryEntry;
use chordai_core::stems::{StemMix, effective_gains};
use eframe::egui::{
    self, Align, Align2, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Vec2,
};

use crate::app::{ChordaiApp, ImportTarget, Screen, StemChange};
use crate::stems::{StemsPhase, StemsQuality};
use crate::ui::theme::{self, Icon};

/// Display order: vocals, drums, bass, guitar, piano, other, with the engine
/// index and the icon of each stem.
const TRACKS: [(usize, &str, Icon); 6] = [
    (3, "Vocals", Icon::Vocals),
    (0, "Drums", Icon::Drums),
    (1, "Bass", Icon::Bass),
    (4, "Guitar", Icon::Guitar),
    (5, "Piano", Icon::Piano),
    (2, "Other", Icon::Other),
];

/// Display order for a Karaoke split: only vocals and instrumental.
const KARAOKE_TRACKS: [(usize, &str, Icon); 2] = [
    (3, "Vocals", Icon::Vocals),
    (2, "Instrumental", Icon::Other),
];

/// The Stems home: a search pill with upload, the newest stem songs and live
/// YouTube results. It shares the Chords flow but keeps its own query, results
/// and visual copy, and a download lands in the Stems list, not in Chords.
pub fn home(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    app.scan_stems_inbox_if_due();
    app.stems_search.poll(&app.stems_query, ui.ctx());
    if app.stems_search.is_active() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(80));
    }
    let entries: Vec<LibraryEntry> = app
        .stems_library
        .as_ref()
        .map(|library| library.entries().to_vec())
        .unwrap_or_default();
    stems_landing(app, ui, &entries);
    crate::ui::library::stems_import_modal(app, ui);
}

fn stems_landing(app: &mut ChordaiApp, ui: &mut egui::Ui, entries: &[LibraryEntry]) {
    const HEADLINE: f32 = 64.0;
    const ROW_HEIGHT: f32 = 68.0;
    const ROW_GAP: f32 = 8.0;

    let t = crate::ui::search_morph_for(ui, "stems_search_morph", !app.stems_query.trim().is_empty());
    let home = 1.0 - t;
    let width = ui.available_width();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(8.0 * home + 10.0 * t);

        let (head, _) = ui.allocate_exact_size(Vec2::new(width, HEADLINE * home), Sense::hover());
        if home > 0.02 {
            let opacity = home;
            let painter = ui.painter().with_clip_rect(head);
            painter.text(
                Pos2::new(head.left(), head.top() + 14.0),
                Align2::LEFT_CENTER,
                "Pull any song",
                theme::semibold(29.0),
                with_alpha(theme::INK, opacity),
            );
            painter.text(
                Pos2::new(head.left(), head.top() + 44.0),
                Align2::LEFT_CENTER,
                "apart.",
                theme::semibold(29.0),
                with_alpha(theme::INK, opacity),
            );
        }
        ui.add_space(12.0 * home);

        ui.scope(|ui| {
            ui.multiply_opacity(1.0);
            let (_, upload) = theme::search_field_with_id(
                ui,
                &mut app.stems_query,
                width,
                "stems_search_text",
                "Search a song to split",
            );
            if upload.clicked() {
                add_song(app);
            }
        });

        if home > 0.001 {
            let recent: Vec<LibraryEntry> = entries.iter().rev().take(2).cloned().collect();
            let rows = if recent.is_empty() {
                52.0
            } else {
                recent.len() as f32 * (ROW_HEIGHT + ROW_GAP)
            };
            let full = 18.0 + 26.0 + rows;
            let (block, _) = ui.allocate_exact_size(Vec2::new(width, full * home), Sense::hover());
            let child = Rect::from_min_size(block.min, Vec2::new(width, full));
            ui.scope_builder(egui::UiBuilder::new().max_rect(child), |ui| {
                ui.set_clip_rect(block);
                ui.multiply_opacity(home);
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(18.0);
                let (head, _) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::hover());
                ui.painter().text(
                    Pos2::new(head.left(), head.center().y),
                    Align2::LEFT_CENTER,
                    "Recent in Stems",
                    theme::semibold(13.0),
                    theme::INK,
                );
                ui.add_space(8.0);
                if recent.is_empty() {
                    ui.label(
                        RichText::new("No songs to split yet. Search above or tap upload.")
                            .font(theme::regular(12.5))
                            .color(theme::MUTED),
                    );
                } else {
                    for entry in &recent {
                        stem_song_row(app, ui, entry);
                        ui.add_space(ROW_GAP);
                    }
                }
            });
        }

        if t > 0.001 {
            ui.add_space(14.0 * t);
            ui.scope(|ui| {
                ui.multiply_opacity(t);
                stems_search_results(app, ui, entries);
            });
        }
    });
}

fn with_alpha(color: eframe::egui::Color32, opacity: f32) -> eframe::egui::Color32 {
    eframe::egui::Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// Search results for Stems: songs already in the Stems list first, then live
/// YouTube matches. Tapping a local row opens it; tapping a video downloads it
/// into Stems.
fn stems_search_results(app: &mut ChordaiApp, ui: &mut egui::Ui, entries: &[LibraryEntry]) {
    let query = app.stems_query.trim().to_lowercase();
    let local: Vec<LibraryEntry> = entries
        .iter()
        .rev()
        .filter(|entry| {
            entry.title.to_lowercase().contains(&query)
                || crate::ui::source_label(&entry.origin)
                    .to_lowercase()
                    .contains(&query)
        })
        .cloned()
        .collect();
    let videos = app.stems_search.results.clone();
    let error = app.stems_search.error.clone();
    let answered = !app.stems_search.answered().is_empty();
    let active = app.stems_search.is_active();
    let searching = app.stems_search.is_searching();
    let height = (ui.clip_rect().bottom() - ui.cursor().top() - 8.0).max(96.0);
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        Vec2::new(width, height),
        Layout::top_down(Align::Min),
        |ui| {
            egui::ScrollArea::vertical()
                .id_salt("stems_search")
                .auto_shrink([false, false])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.set_width(width);
                    if !local.is_empty() {
                        stem_section_label(ui, "In Stems");
                        for entry in &local {
                            stem_song_row(app, ui, entry);
                            ui.add_space(6.0);
                        }
                        ui.add_space(6.0);
                    }
                    if let Some(err) = &error {
                        theme::caption(ui, err);
                        return;
                    }
                    if videos.is_empty() {
                        let text = if active {
                            "Searching YouTube…"
                        } else if answered {
                            "No videos found."
                        } else {
                            "Type to search YouTube for Stems."
                        };
                        theme::caption(ui, text);
                        return;
                    }
                    stem_section_label(
                        ui,
                        if searching {
                            "YouTube · searching"
                        } else {
                            "YouTube"
                        },
                    );
                    for video in &videos {
                        let thumbnail = app.stems_search.thumbnail(&video.video_id);
                        crate::ui::library::video_row_for(
                            app,
                            ui,
                            video,
                            thumbnail,
                            ImportTarget::Stems,
                        );
                        ui.add_space(6.0);
                    }
                });
        },
    );
}

fn stem_section_label(ui: &mut egui::Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(
        RichText::new(text.to_uppercase())
            .font(theme::medium(10.5))
            .color(theme::MUTED.gamma_multiply(0.85)),
    );
    ui.add_space(6.0);
}

/// One song in the Stems list: a row with its split state. Tapping opens the
/// split controls for that song.
fn stem_song_row(app: &mut ChordaiApp, ui: &mut egui::Ui, entry: &LibraryEntry) {
    let width = ui.available_width();
    let height = 68.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let dir = crate::stems::stems_dir(&app.root, &entry.id);
    let ready = chordai_core::stems::stems_ready(&dir);
    let karaoke = ready && chordai_core::stems::is_karaoke(&dir);
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(16),
        if response.hovered() {
            theme::SURFACE_2
        } else {
            theme::SURFACE
        },
    );
    let art = Rect::from_min_size(
        Pos2::new(rect.left() + 10.0, rect.center().y - 22.0),
        Vec2::splat(44.0),
    );
    theme::paint_cover(ui.painter(), art, &entry.title);
    let label = if karaoke {
        "Karaoke"
    } else if ready {
        "Stems"
    } else {
        "Not split"
    };
    let chip_font = theme::medium(10.5);
    let chip_text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), chip_font, if ready { theme::NAVY } else { theme::MUTED });
    let chip_width = chip_text.size().x + 16.0;
    let chip = Rect::from_min_size(
        Pos2::new(
            rect.right() - 12.0 - chip_width,
            rect.center().y - 11.0,
        ),
        Vec2::new(chip_width, 22.0),
    );
    ui.painter()
        .rect_filled(chip, CornerRadius::same(11), if ready { theme::CREAM } else { theme::SURFACE_3 });
    ui.painter().galley(
        chip.center() - chip_text.size() * 0.5,
        chip_text,
        if ready { theme::NAVY } else { theme::MUTED },
    );
    let text_left = art.right() + 12.0;
    let text_right = chip.left() - 10.0;
    let title = elide(
        ui,
        &entry.title,
        theme::medium(14.5),
        (text_right - text_left).max(36.0),
    );
    let painter = ui.painter();
    painter.text(
        Pos2::new(text_left, rect.top() + 23.0),
        Align2::LEFT_CENTER,
        title,
        theme::medium(14.5),
        theme::INK,
    );
    let meta = elide(
        ui,
        &crate::ui::source_label(&entry.origin),
        theme::regular(11.5),
        (text_right - text_left).max(36.0),
    );
    ui.painter().text(
        Pos2::new(text_left, rect.top() + 44.0),
        Align2::LEFT_CENTER,
        meta,
        theme::regular(11.5),
        theme::MUTED,
    );
    if response.clicked() {
        app.select_stems_song(&entry.id);
        app.screen = Screen::Stems;
    }
}

/// A tighter card for the one-window Stems workspace.
fn compact_card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    egui::Frame::default()
        .fill(theme::SURFACE)
        .corner_radius(CornerRadius::same(18))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, add)
}

pub fn show(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    app.scan_stems_inbox_if_due();
    if !app.stems_home {
        app.ensure_stems_song();
    }
    if app.stems_home {
        home(app, ui);
        return;
    }
    ui.add_space(4.0);
    if !app.stems_supported() {
        unsupported(ui);
        return;
    }
    let entries: Vec<LibraryEntry> = app
        .stems_library
        .as_ref()
        .map(|library| library.entries().to_vec())
        .unwrap_or_default();
    if entries.is_empty() {
        app.stems_go_home();
        return;
    }
    song_card(app, ui);
    ui.add_space(8.0);
    let Some(song_id) = app.stems_song.clone() else {
        return;
    };
    let flow = app
        .stems_flow
        .as_ref()
        .filter(|flow| flow.song_id == song_id)
        .map(|flow| {
            (
                flow.phase,
                flow.fraction,
                flow.started,
                flow.estimated_total,
                flow.error.clone(),
            )
        });
    if let Some((phase, fraction, started, estimated_total, error)) = flow {
        if let Some(error) = error {
            failed(ui, &error, app);
        } else {
            working(ui, app, phase, fraction, started, estimated_total);
        }
        return;
    }
    if app.stems_working() {
        theme::card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            theme::caption(
                ui,
                "Another song is still separating. Try again when it finishes.",
            );
        });
        return;
    }
    if app.stems_ready {
        ready(app, ui);
    } else {
        idle(ui, app);
    }
}

fn unsupported(ui: &mut egui::Ui) {
    theme::card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        theme::caption(ui, "Stems need a 64-bit phone.");
    });
}

/// Open the picker for a song that only the Stems tab will use.
fn add_song(app: &mut ChordaiApp) {
    #[cfg(target_os = "android")]
    {
        let Some(android_app) = app.android_app.clone() else {
            app.set_status("Android app handle is unavailable.");
            return;
        };
        match crate::android::launch_picker(&android_app, &app.stems_inbox()) {
            Ok(()) => app.set_status("Opening the file picker…"),
            Err(err) => app.set_status(err),
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "Audio",
                &["mp3", "m4a", "aac", "wav", "flac", "ogg", "opus", "webm"],
            )
            .pick_file()
        else {
            return;
        };
        app.import_stems_file(&path);
    }
}

/// The Stems page song: cover, title, source and a Change chip. The chip goes
/// back to the Stems home, where another song can be picked or added.
fn song_card(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let Some(song_id) = app.stems_song.clone() else {
        return;
    };
    let Some(entry) = app
        .stems_library
        .as_ref()
        .and_then(|library| library.entry(&song_id))
        .cloned()
    else {
        return;
    };
    let mut change = false;
    compact_card(ui, |ui| {
        let width = ui.available_width();
        let (row, response) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::click());
        let painter = ui.painter();
        let cover = Rect::from_min_size(
            Pos2::new(row.left(), row.center().y - 17.0),
            Vec2::splat(34.0),
        );
        theme::paint_cover(painter, cover, &entry.title);
        let chip = Rect::from_min_size(
            Pos2::new(row.right() - 60.0, row.center().y - 13.0),
            Vec2::new(60.0, 26.0),
        );
        let chip_fill = if response.is_pointer_button_down_on() {
            theme::SURFACE_2.gamma_multiply(0.8)
        } else if response.hovered() {
            theme::SURFACE_3
        } else {
            theme::SURFACE_2
        };
        painter.rect_filled(chip, CornerRadius::same(13), chip_fill);
        painter.text(
            chip.center(),
            Align2::CENTER_CENTER,
            "Change",
            theme::medium(11.5),
            theme::INK,
        );
        let text_left = cover.right() + 10.0;
        let text_width = (chip.left() - 8.0 - text_left).max(40.0);
        let title = elide(ui, &entry.title, theme::medium(14.0), text_width);
        let painter = ui.painter();
        painter.text(
            Pos2::new(text_left, row.top() + 12.0),
            Align2::LEFT_CENTER,
            title,
            theme::medium(14.0),
            theme::INK,
        );
        let subtitle = elide(
            ui,
            &crate::ui::source_label(&entry.origin),
            theme::regular(11.0),
            text_width,
        );
        painter.text(
            Pos2::new(text_left, row.top() + 29.0),
            Align2::LEFT_CENTER,
            subtitle,
            theme::regular(11.0),
            theme::MUTED,
        );
        if response.clicked() {
            change = true;
        }
    });
    if change {
        app.stems_go_home();
    }
}

fn idle(ui: &mut egui::Ui, app: &mut ChordaiApp) {
    let mut separate = false;
    let karaoke = app.stems_quality == StemsQuality::Karaoke;
    compact_card(ui, |ui| {
        ui.label(
            RichText::new(if karaoke {
                "Karaoke from one song"
            } else {
                "Six tracks from one song"
            })
            .font(theme::semibold(17.0))
            .color(theme::INK),
        );
        ui.add_space(4.0);
        theme::caption(
            ui,
            if karaoke {
                "Vocals and instrumental, split with a smaller model on this phone. Nothing is uploaded."
            } else {
                "Vocals, drums, bass, guitar, piano and other, split on this phone. Nothing is uploaded."
            },
        );
        ui.add_space(8.0);
        theme::inset(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            split_preview(ui, karaoke);
        });
        ui.add_space(8.0);
        quality_picker(ui, &mut app.stems_quality, &mut app.stems_six_quality);
        ui.add_space(8.0);
        if theme::primary_button(ui, "Separate song", ui.available_width()).clicked() {
            separate = true;
        }
        ui.add_space(6.0);
        theme::caption(
            ui,
            match app.stems_quality {
                StemsQuality::High => "The first run downloads a 55 MB model. High quality runs the model twice, so it takes longer.",
                StemsQuality::Standard => "The first run downloads a 55 MB model. Standard takes about half the song length.",
                StemsQuality::Karaoke => "The first run downloads a 38 MB Spleeter model. Karaoke keeps only vocals and instrumental and is much faster.",
            },
        );
    });
    if separate {
        app.separate_stems();
    }
}

/// Two-level picker: 6 stems (with Standard/High quality) or Karaoke (2 stems).
fn quality_picker(
    ui: &mut egui::Ui,
    quality: &mut StemsQuality,
    six_quality: &mut StemsQuality,
) {
    let karaoke = *quality == StemsQuality::Karaoke;
    let height = if karaoke { 34.0 } else { 72.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let top = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 34.0));
    ui.painter()
        .rect_filled(top, CornerRadius::same(11), theme::SURFACE_2);
    let modes = [(false, "6 stems"), (true, "Karaoke (2 stems)")];
    let width = (top.width() - 4.0) / modes.len() as f32;
    for (index, (is_karaoke, label)) in modes.iter().enumerate() {
        let segment = Rect::from_min_size(
            Pos2::new(top.left() + 2.0 + index as f32 * width, top.top() + 2.0),
            Vec2::new(width, top.height() - 4.0),
        );
        let response = ui.interact(
            segment,
            ui.scope_id().with(("stems_mode", index)),
            Sense::click(),
        );
        let selected = karaoke == *is_karaoke;
        if selected {
            ui.painter()
                .rect_filled(segment, CornerRadius::same(9), theme::CREAM);
        }
        ui.painter().text(
            segment.center(),
            Align2::CENTER_CENTER,
            *label,
            theme::medium(12.5),
            if selected { theme::NAVY } else { theme::MUTED },
        );
        if response.clicked() && !selected {
            if *is_karaoke {
                if *quality != StemsQuality::Karaoke {
                    *six_quality = *quality;
                }
                *quality = StemsQuality::Karaoke;
            } else {
                *quality = if *six_quality == StemsQuality::Karaoke {
                    StemsQuality::High
                } else {
                    *six_quality
                };
            }
        }
    }
    if karaoke {
        return;
    }
    let sub = Rect::from_min_size(
        Pos2::new(rect.left(), rect.top() + 38.0),
        Vec2::new(rect.width(), 34.0),
    );
    ui.painter()
        .rect_filled(sub, CornerRadius::same(11), theme::SURFACE_2);
    let options = [
        (StemsQuality::Standard, "Standard (fast)"),
        (StemsQuality::High, "High quality (slow)"),
    ];
    let width = (sub.width() - 4.0) / options.len() as f32;
    for (index, (option, label)) in options.iter().enumerate() {
        let segment = Rect::from_min_size(
            Pos2::new(sub.left() + 2.0 + index as f32 * width, sub.top() + 2.0),
            Vec2::new(width, sub.height() - 4.0),
        );
        let response = ui.interact(
            segment,
            ui.scope_id().with(("stems_six_quality", index)),
            Sense::click(),
        );
        let selected = *quality == *option;
        if selected {
            ui.painter()
                .rect_filled(segment, CornerRadius::same(9), theme::CREAM);
        }
        ui.painter().text(
            segment.center(),
            Align2::CENTER_CENTER,
            *label,
            theme::medium(12.0),
            if selected { theme::NAVY } else { theme::MUTED },
        );
        if response.clicked() && !selected {
            *quality = *option;
            *six_quality = *option;
        }
    }
}

/// Decorative mini waveforms for the tracks, shown before separation.
fn split_preview(ui: &mut egui::Ui, karaoke: bool) {
    let tracks: &[(usize, &str, Icon)] = if karaoke { &KARAOKE_TRACKS } else { &TRACKS };
    for (position, (index, name, icon)) in tracks.iter().enumerate() {
        let (row, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
        let painter = ui.painter();
        let badge = Rect::from_min_size(
            Pos2::new(row.left(), row.center().y - 12.0),
            Vec2::splat(24.0),
        );
        theme::draw_icon(painter, *icon, badge.shrink(2.0), theme::CREAM);
        let name_left = badge.right() + 6.0;
        painter.text(
            Pos2::new(name_left, row.center().y),
            Align2::LEFT_CENTER,
            *name,
            theme::medium(12.0),
            theme::INK,
        );
        let bars_left = name_left + 58.0;
        let bars_right = row.right();
        if bars_right - bars_left < 12.0 {
            continue;
        }
        let count = (((bars_right - bars_left) / 4.5).floor() as usize).clamp(4, 40);
        let step = (bars_right - bars_left) / count as f32;
        for bar in 0..count {
            let noise = ((bar * 37 + *index * 101) as f32 * 0.71).sin().abs();
            let swell = ((bar as f32 * 0.55 + *index as f32 * 1.3).sin().abs() * 0.55) + 0.45;
            let height = 2.0 + noise * swell * 14.0;
            let rect = Rect::from_center_size(
                Pos2::new(bars_left + step * bar as f32 + step * 0.5, row.center().y),
                Vec2::new((step * 0.48).max(1.5), height),
            );
            painter.rect_filled(
                rect,
                CornerRadius::same(1),
                theme::CREAM.gamma_multiply(0.35 + swell * 0.4),
            );
        }
        if position + 1 < tracks.len() {
            ui.add_space(1.0);
        }
    }
}

fn working(
    ui: &mut egui::Ui,
    app: &mut ChordaiApp,
    phase: StemsPhase,
    fraction: f32,
    started: Instant,
    estimated_total: Option<f32>,
) {
    let fraction = fraction.clamp(0.0, 1.0);
    let mut cancel = false;
    compact_card(ui, |ui| {
        let (title, detail) = match phase {
            StemsPhase::DownloadingModel => (
                "Downloading the model".to_string(),
                "The model downloads once and works for every song.".to_string(),
            ),
            StemsPhase::Preparing => (
                "Preparing the audio".to_string(),
                "Decoding the song into stereo.".to_string(),
            ),
            StemsPhase::Separating => (
                "Separating the tracks".to_string(),
                eta_label(started, estimated_total).unwrap_or_default(),
            ),
        };
        let right = format!("{:.0}%", fraction * 100.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(title)
                    .font(theme::semibold(16.0))
                    .color(theme::INK),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(right)
                        .font(theme::semibold(13.5))
                        .color(theme::CREAM),
                );
            });
        });
        ui.add_space(10.0);
        let duration = if ui.style().animation_time > 0.0 {
            0.24
        } else {
            0.0
        };
        let value = ui.ctx().animate_value_with_time(
            egui::Id::unique("stems_progress_bar"),
            fraction,
            duration,
        );
        progress_bar(ui, value);
        ui.add_space(10.0);
        theme::caption(ui, &detail);
        ui.add_space(12.0);
        if theme::secondary_button(ui, "Cancel", 120.0).clicked() {
            cancel = true;
        }
        ui.ctx().request_repaint();
    });
    if cancel {
        app.cancel_stems();
    }
}

/// Time left for the separation, shown under the progress bar.
fn eta_label(started: Instant, estimated_total: Option<f32>) -> Option<String> {
    let total = estimated_total?;
    let left = (total - started.elapsed().as_secs_f32()).max(0.0);
    let seconds = (left.ceil() as u32).max(1);
    if seconds >= 60 {
        let minutes = ((seconds as f32) / 60.0).round() as u32;
        Some(format!("{minutes} min left"))
    } else {
        Some(format!("{seconds} s left"))
    }
}

fn progress_bar(ui: &mut egui::Ui, fraction: f32) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 8.0), Sense::hover());
    let radius = CornerRadius::same(4);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, theme::SURFACE_3);
    let filled = rect.width() * fraction.clamp(0.0, 1.0);
    if filled > 0.5 {
        painter.rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(filled, rect.height())),
            radius,
            theme::CREAM,
        );
    }
}

fn failed(ui: &mut egui::Ui, error: &str, app: &mut ChordaiApp) {
    let mut retry = false;
    compact_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(
            RichText::new("Could not separate this song")
                .font(theme::semibold(16.0))
                .color(theme::DANGER),
        );
        ui.add_space(4.0);
        theme::caption(ui, error);
        ui.add_space(12.0);
        if theme::primary_button(ui, "Try again", 160.0).clicked() {
            retry = true;
        }
    });
    if retry {
        app.separate_stems();
    }
}

fn ready(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    transport(app, ui);
    ui.add_space(8.0);
    mixer(app, ui);
    if app.stems_karaoke {
        ui.add_space(4.0);
        theme::caption(ui, "Karaoke split: only vocals and instrumental. Use Mute on Vocals for a backing track.");
    }
    ui.add_space(8.0);
    export_panel(app, ui);
}

fn transport(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let duration = app.stems_duration.max(0.1);
    let cursor = app.cursor_time.unwrap_or(0.0).clamp(0.0, duration);
    let playing = app.player.is_playing();
    let mut toggle = false;
    let mut scrub: Option<f32> = None;
    let mut commit: Option<f32> = None;
    compact_card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let (button, response) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
            let fill = if response.is_pointer_button_down_on() {
                theme::CREAM.gamma_multiply(0.85)
            } else if response.hovered() {
                theme::CREAM.gamma_multiply(0.93)
            } else {
                theme::CREAM
            };
            ui.painter().circle_filled(button.center(), 20.0, fill);
            theme::draw_icon(
                ui.painter(),
                if playing { Icon::Pause } else { Icon::Play },
                Rect::from_center_size(button.center(), Vec2::splat(18.0)),
                theme::NAVY,
            );
            if response.clicked() {
                toggle = true;
            }
            let width = ui.available_width();
            ui.allocate_ui_with_layout(
                Vec2::new(width, 40.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(crate::app::format_time(cursor))
                                .font(theme::semibold(12.5))
                                .color(theme::INK),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("of {}", crate::app::format_time(duration)))
                                    .font(theme::regular(11.0))
                                    .color(theme::MUTED),
                            );
                        });
                    });
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 22.0),
                        Sense::click_and_drag(),
                    );
                    let value = match response.interact_pointer_pos() {
                        Some(pos)
                            if response.clicked()
                                || response.dragged()
                                || response.drag_stopped() =>
                        {
                            ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0)
                        }
                        _ => (cursor / duration).clamp(0.0, 1.0),
                    };
                    draw_seek(ui.painter(), rect, value);
                    if response.dragged() {
                        scrub = Some(value * duration);
                    }
                    if response.drag_stopped() || response.clicked() {
                        commit = Some(value * duration);
                    }
                },
            );
        });
    });
    if toggle {
        app.toggle_play();
    }
    if let Some(seconds) = scrub {
        app.scrub_stems_to(seconds);
    }
    if let Some(seconds) = commit {
        app.seek_stems_to(seconds);
    }
}

fn draw_seek(painter: &egui::Painter, rect: Rect, value: f32) {
    let left = rect.left() + 7.0;
    let right = rect.right() - 7.0;
    let track = Rect::from_min_max(
        Pos2::new(left, rect.center().y - 2.0),
        Pos2::new(right, rect.center().y + 2.0),
    );
    painter.rect_filled(track, CornerRadius::same(2), theme::SURFACE_3);
    let knob_x = left + (right - left) * value.clamp(0.0, 1.0);
    if knob_x > left + 0.5 {
        painter.rect_filled(
            Rect::from_min_max(track.min, Pos2::new(knob_x, track.max.y)),
            CornerRadius::same(2),
            theme::CREAM,
        );
    }
    painter.circle_filled(Pos2::new(knob_x, rect.center().y), 7.0, theme::CREAM);
}

fn mixer(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let mix = app.stem_mix.clone();
    let gains = effective_gains(&mix.muted, mix.solo, &mix.volumes);
    let tracks: &[(usize, &str, Icon)] = if app.stems_karaoke { &KARAOKE_TRACKS } else { &TRACKS };
    let mut change: Option<(usize, StemChange)> = None;
    compact_card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(
            RichText::new(if app.stems_karaoke { "Karaoke mix" } else { "Mix" })
                .font(theme::semibold(14.0))
                .color(theme::INK),
        );
        ui.add_space(4.0);
        for (position, (index, name, icon)) in tracks.iter().enumerate() {
            if position > 0 {
                ui.add_space(1.0);
                theme::divider(ui);
                ui.add_space(1.0);
            }
            match mix_row(ui, *index, name, *icon, &mix, gains[*index]) {
                RowAction::Mute => change = Some((*index, StemChange::ToggleMute)),
                RowAction::Solo => change = Some((*index, StemChange::ToggleSolo)),
                RowAction::Volume(volume) => change = Some((*index, StemChange::SetVolume(volume))),
                RowAction::None => {}
            }
        }
    });
    if let Some((index, change)) = change {
        app.set_stem_track(index, change);
    }
}

enum RowAction {
    None,
    Mute,
    Solo,
    Volume(f32),
}

/// One compact channel strip: icon, name, M and S toggles, and a volume slider.
fn mix_row(
    ui: &mut egui::Ui,
    index: usize,
    name: &str,
    icon: Icon,
    mix: &StemMix,
    gain: f32,
) -> RowAction {
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::hover());
    let audible = gain > 0.0;
    let id = ui.scope_id().with(("stem_row", index));
    let badge = Rect::from_center_size(
        Pos2::new(row.left() + 10.0, row.center().y),
        Vec2::splat(22.0),
    );
    let name_left = badge.right() + 2.0;
    let name_width = if width < 280.0 { 76.0 } else { 86.0 };
    let m_center = name_left + name_width + 10.0;
    let m_rect = Rect::from_center_size(Pos2::new(m_center, row.center().y), Vec2::splat(26.0));
    let s_rect = Rect::from_center_size(
        Pos2::new(m_rect.right() + 2.0 + 13.0, row.center().y),
        Vec2::splat(26.0),
    );
    let slider_left = s_rect.right() + 6.0;
    let slider_area = Rect::from_min_max(
        Pos2::new(slider_left, row.center().y - 15.0),
        Pos2::new(row.right(), row.center().y + 15.0),
    );
    let mute = ui.interact(m_rect, id.with("mute"), Sense::click());
    let solo = ui.interact(s_rect, id.with("solo"), Sense::click());
    let slider = ui.interact(slider_area, id.with("volume"), Sense::click_and_drag());

    let painter = ui.painter();
    theme::draw_icon(
        painter,
        icon,
        Rect::from_center_size(badge.center(), Vec2::splat(18.0)),
        if audible {
            theme::CREAM
        } else {
            theme::MUTED.gamma_multiply(0.65)
        },
    );
    let name_rect = Rect::from_min_max(
        Pos2::new(name_left, row.top()),
        Pos2::new(m_rect.left() - 4.0, row.bottom()),
    );
    painter.with_clip_rect(name_rect).text(
        Pos2::new(name_left, row.center().y),
        Align2::LEFT_CENTER,
        name,
        theme::medium(12.0),
        if audible { theme::INK } else { theme::MUTED },
    );
    draw_toggle(
        painter,
        m_rect,
        Icon::Mute,
        mix.muted[index],
        mute.is_pointer_button_down_on(),
        mute.hovered(),
    );
    draw_toggle(
        painter,
        s_rect,
        Icon::Solo,
        mix.solo == Some(index),
        solo.is_pointer_button_down_on(),
        solo.hovered(),
    );

    let value = mix.volumes[index].clamp(0.0, 1.0);
    let track_left = slider_area.left() + 5.0;
    let track_right = slider_area.right() - 5.0;
    let track_width = (track_right - track_left).max(1.0);
    let track = Rect::from_min_max(
        Pos2::new(track_left, row.center().y - 1.5),
        Pos2::new(track_right, row.center().y + 1.5),
    );
    painter.rect_filled(track, CornerRadius::same(2), theme::SURFACE_3);
    let active = if audible {
        theme::CREAM
    } else {
        theme::MUTED.gamma_multiply(0.6)
    };
    let knob_x = track_left + track_width * value;
    if value > 0.0 {
        painter.rect_filled(
            Rect::from_min_max(track.min, Pos2::new(knob_x, track.max.y)),
            CornerRadius::same(2),
            active,
        );
    }
    let radius = if slider.dragged() { 6.5 } else { 5.5 };
    painter.circle_filled(Pos2::new(knob_x, row.center().y), radius, active);

    if mute.clicked() {
        return RowAction::Mute;
    }
    if solo.clicked() {
        return RowAction::Solo;
    }
    if slider.dragged() || slider.clicked() {
        if let Some(pos) = slider.interact_pointer_pos() {
            let fraction = ((pos.x - track_left) / track_width).clamp(0.0, 1.0);
            return RowAction::Volume(fraction);
        }
    }
    RowAction::None
}

fn draw_toggle(
    painter: &egui::Painter,
    rect: Rect,
    icon: Icon,
    on: bool,
    pressed: bool,
    hovered: bool,
) {
    let fill = if on {
        if pressed {
            theme::CREAM.gamma_multiply(0.85)
        } else if hovered {
            theme::CREAM.gamma_multiply(0.93)
        } else {
            theme::CREAM
        }
    } else if pressed {
        theme::SURFACE_2.gamma_multiply(0.8)
    } else if hovered {
        theme::SURFACE_3
    } else {
        theme::SURFACE_2
    };
    painter.circle_filled(rect.center(), 12.0, fill);
    let glyph = Rect::from_center_size(rect.center(), Vec2::splat(15.0));
    if on {
        theme::draw_icon(painter, icon, glyph, theme::NAVY);
    } else {
        painter.circle_stroke(rect.center(), 11.5, Stroke::new(1.0, theme::LINE));
        theme::draw_icon(painter, icon, glyph, theme::MUTED);
        // A slash across the icon marks the toggle as off.
        let inset = glyph.width() * 4.0 / 24.0;
        let start = Pos2::new(glyph.left() + inset, glyph.top() + inset);
        let end = Pos2::new(glyph.right() - inset, glyph.bottom() - inset);
        painter.line_segment([start, end], Stroke::new(3.0, fill));
        painter.line_segment([start, end], Stroke::new(1.4, theme::MUTED));
    }
}

fn export_panel(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let gains = effective_gains(
        &app.stem_mix.muted,
        app.stem_mix.solo,
        &app.stem_mix.volumes,
    );
    let silent = gains.iter().all(|gain| *gain <= 0.0);
    let running = app.export_running();
    let confirming = app.confirm_remove_stems;
    let result = app
        .export_flow
        .as_ref()
        .and_then(|flow| flow.result.clone());
    let mut export = false;
    let mut remove = false;
    let mut confirm = false;
    let mut cancel = false;
    compact_card(ui, |ui| {
        if confirming {
            theme::caption(
                ui,
                "Remove the six stem files for this song? The song stays in Stems.",
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if theme::quiet_button(ui, "Remove", theme::DANGER).clicked() {
                    confirm = true;
                }
                if theme::quiet_button(ui, "Cancel", theme::MUTED).clicked() {
                    cancel = true;
                }
            });
        } else {
            let (label, enabled) = if running {
                ("Exporting mix…", false)
            } else {
                ("Export mix", !silent)
            };
            let row_width = ui.available_width();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if export_button(
                    ui,
                    label,
                    Icon::Download,
                    enabled,
                    (row_width - 40.0).max(120.0),
                )
                .clicked()
                    && enabled
                    && !running
                {
                    export = true;
                }
                if theme::icon_button(ui, Icon::Trash, theme::MUTED).clicked() {
                    remove = true;
                }
            });
        }
        if let Some(result) = &result {
            ui.add_space(4.0);
            match result {
                Ok(location) => {
                    ui.horizontal(|ui| {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        ui.painter()
                            .circle_filled(icon_rect.center(), 8.0, theme::CYAN);
                        theme::draw_icon(
                            ui.painter(),
                            Icon::Check,
                            icon_rect.shrink(4.0),
                            theme::NAVY,
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("Saved to {location}"))
                                    .font(theme::regular(11.5))
                                    .color(theme::CREAM_DIM),
                            )
                            .truncate(),
                        );
                    });
                }
                Err(error) => {
                    ui.label(
                        RichText::new(error)
                            .font(theme::regular(11.5))
                            .color(theme::DANGER),
                    );
                }
            }
        }
    });
    if export {
        app.export_stems();
    }
    if remove {
        app.confirm_remove_stems = true;
    }
    if confirm {
        app.remove_stems();
    }
    if cancel {
        app.confirm_remove_stems = false;
    }
}

/// A full-width primary button with a leading icon; the disabled state is a
/// slate button with muted text and a hairline border.
fn export_button(
    ui: &mut egui::Ui,
    label: &str,
    icon: Icon,
    enabled: bool,
    width: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::click());
    let painter = ui.painter();
    let (fill, color) = if !enabled {
        (theme::SURFACE_2, theme::MUTED)
    } else if response.is_pointer_button_down_on() {
        (theme::CREAM.gamma_multiply(0.85), theme::NAVY)
    } else if response.hovered() {
        (theme::CREAM.gamma_multiply(0.93), theme::NAVY)
    } else {
        (theme::CREAM, theme::NAVY)
    };
    painter.rect_filled(rect, CornerRadius::same(14), fill);
    if !enabled {
        painter.rect_stroke(
            rect,
            CornerRadius::same(14),
            Stroke::new(1.0, theme::LINE),
            StrokeKind::Inside,
        );
    }
    let galley = painter.layout_no_wrap(label.to_owned(), theme::semibold(14.0), color);
    let icon_size = 18.0;
    let gap = 8.0;
    let total = icon_size + gap + galley.size().x;
    let left = rect.center().x - total * 0.5;
    theme::draw_icon(
        painter,
        icon,
        Rect::from_center_size(
            Pos2::new(left + icon_size * 0.5, rect.center().y),
            Vec2::splat(icon_size),
        ),
        color,
    );
    painter.galley(
        Pos2::new(
            left + icon_size + gap,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        color,
    );
    response
}

/// Shorten a label with an ellipsis so it fits `max_width` in `font`.
fn elide(ui: &egui::Ui, text: &str, font: egui::FontId, max_width: f32) -> String {
    let painter = ui.painter();
    if painter
        .layout_no_wrap(text.to_owned(), font.clone(), theme::INK)
        .size()
        .x
        <= max_width
    {
        return text.to_string();
    }
    let mut low = 0usize;
    let mut high = text.chars().count();
    while low < high {
        let mid = (low + high + 1) / 2;
        let candidate = format!("{}…", text.chars().take(mid).collect::<String>());
        if painter
            .layout_no_wrap(candidate, font.clone(), theme::INK)
            .size()
            .x
            <= max_width
        {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    format!("{}…", text.chars().take(low).collect::<String>())
}
