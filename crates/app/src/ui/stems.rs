//! The Stems tab: pick a song, split it into six tracks on this phone, mix
//! them with mute, solo and volume, play the mix, and export it as a WAV.

use std::time::Instant;

use chordai_core::library::LibraryEntry;
use chordai_core::stems::{StemMix, effective_gains};
use eframe::egui::{
    self, Align, Align2, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Vec2,
};

use crate::app::{ChordaiApp, StemChange};
use crate::stems::StemsPhase;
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

pub fn show(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    app.scan_stems_inbox_if_due();
    app.ensure_stems_song();
    ui.add_space(8.0);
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
        empty(ui, app);
        return;
    }
    song_card(app, ui, &entries);
    ui.add_space(12.0);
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

fn empty(ui: &mut egui::Ui, app: &mut ChordaiApp) {
    let mut add = false;
    theme::card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(
            RichText::new("No songs to split yet")
                .font(theme::semibold(16.0))
                .color(theme::INK),
        );
        ui.add_space(4.0);
        theme::caption(ui, "Pick an audio file from this device.");
        ui.add_space(12.0);
        if theme::primary_button(ui, "Add song", 150.0).clicked() {
            add = true;
        }
    });
    if add {
        add_song(app);
    }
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

/// The Stems page song: cover, title, source and a Change chip. The chip
/// opens an inline list of songs instead of a modal.
fn song_card(app: &mut ChordaiApp, ui: &mut egui::Ui, entries: &[LibraryEntry]) {
    let Some(song_id) = app.stems_song.clone() else {
        return;
    };
    let Some(entry) = entries.iter().find(|entry| entry.id == song_id).cloned() else {
        return;
    };
    let open = app.stems_picker_open;
    let mut toggle = false;
    let mut pick: Option<String> = None;
    let mut add = false;
    theme::card(ui, |ui| {
        let width = ui.available_width();
        let (row, response) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::click());
        let painter = ui.painter();
        let cover = Rect::from_min_size(
            Pos2::new(row.left(), row.center().y - 22.0),
            Vec2::splat(44.0),
        );
        theme::paint_cover(painter, cover, &entry.title);
        let chip = Rect::from_min_size(
            Pos2::new(row.right() - 68.0, row.center().y - 15.0),
            Vec2::new(68.0, 30.0),
        );
        let chip_fill = if response.is_pointer_button_down_on() {
            theme::SURFACE_2.gamma_multiply(0.8)
        } else if response.hovered() {
            theme::SURFACE_3
        } else {
            theme::SURFACE_2
        };
        painter.rect_filled(chip, CornerRadius::same(15), chip_fill);
        painter.text(
            chip.center(),
            Align2::CENTER_CENTER,
            if open { "Done" } else { "Change" },
            theme::medium(12.0),
            if open { theme::CREAM } else { theme::INK },
        );
        let text_left = cover.right() + 12.0;
        let text_width = (chip.left() - 10.0 - text_left).max(40.0);
        let title = elide(ui, &entry.title, theme::medium(15.0), text_width);
        let painter = ui.painter();
        painter.text(
            Pos2::new(text_left, row.top() + 18.0),
            Align2::LEFT_CENTER,
            title,
            theme::medium(15.0),
            theme::INK,
        );
        let subtitle = elide(
            ui,
            &crate::ui::source_label(&entry.origin),
            theme::regular(11.5),
            text_width,
        );
        painter.text(
            Pos2::new(text_left, row.top() + 37.0),
            Align2::LEFT_CENTER,
            subtitle,
            theme::regular(11.5),
            theme::MUTED,
        );
        if response.clicked() {
            toggle = true;
        }
        if open {
            ui.add_space(8.0);
            theme::divider(ui);
            ui.add_space(4.0);
            for item in entries.iter().rev() {
                let ready =
                    chordai_core::stems::stems_ready(&crate::stems::stems_dir(&app.root, &item.id));
                let selected = item.id == song_id;
                let (row, response) =
                    ui.allocate_exact_size(Vec2::new(width, 46.0), Sense::click());
                let painter = ui.painter();
                if selected || response.hovered() {
                    painter.rect_filled(
                        row,
                        CornerRadius::same(12),
                        if selected {
                            theme::SURFACE_2
                        } else {
                            theme::SURFACE_2.gamma_multiply(0.6)
                        },
                    );
                }
                let art = Rect::from_min_size(
                    Pos2::new(row.left() + 6.0, row.center().y - 16.0),
                    Vec2::splat(32.0),
                );
                theme::paint_cover(painter, art, &item.title);
                let chip_width = if ready { 54.0 } else { 0.0 };
                let text_left = art.right() + 10.0;
                let text_width = (row.right() - 8.0 - chip_width - 8.0 - text_left).max(40.0);
                let title = elide(ui, &item.title, theme::medium(13.5), text_width);
                let painter = ui.painter();
                painter.text(
                    Pos2::new(text_left, row.center().y),
                    Align2::LEFT_CENTER,
                    title,
                    theme::medium(13.5),
                    theme::INK,
                );
                if ready {
                    let chip = Rect::from_min_size(
                        Pos2::new(row.right() - chip_width - 6.0, row.center().y - 11.0),
                        Vec2::new(chip_width, 22.0),
                    );
                    painter.rect_filled(chip, CornerRadius::same(11), theme::CREAM);
                    painter.text(
                        chip.center(),
                        Align2::CENTER_CENTER,
                        "Stems",
                        theme::semibold(10.5),
                        theme::NAVY,
                    );
                }
                if response.clicked() {
                    pick = Some(item.id.clone());
                }
            }
            ui.add_space(4.0);
            let (row, response) = ui.allocate_exact_size(Vec2::new(width, 46.0), Sense::click());
            let painter = ui.painter();
            if response.hovered() {
                painter.rect_filled(
                    row,
                    CornerRadius::same(12),
                    theme::SURFACE_2.gamma_multiply(0.6),
                );
            }
            let art = Rect::from_min_size(
                Pos2::new(row.left() + 6.0, row.center().y - 16.0),
                Vec2::splat(32.0),
            );
            painter.circle_filled(art.center(), 16.0, theme::CREAM);
            theme::draw_icon(painter, Icon::Plus, art.shrink(8.0), theme::NAVY);
            let text_left = art.right() + 10.0;
            let label = elide(
                ui,
                "Add song",
                theme::medium(13.5),
                (row.right() - 8.0 - text_left).max(40.0),
            );
            ui.painter().text(
                Pos2::new(text_left, row.center().y),
                Align2::LEFT_CENTER,
                label,
                theme::medium(13.5),
                theme::INK,
            );
            if response.clicked() {
                add = true;
            }
            ui.add_space(2.0);
        }
    });
    if toggle {
        app.stems_picker_open = !open;
    }
    if let Some(id) = pick {
        app.select_stems_song(&id);
    }
    if add {
        app.stems_picker_open = false;
        add_song(app);
    }
}

fn idle(ui: &mut egui::Ui, app: &mut ChordaiApp) {
    let mut separate = false;
    theme::card(ui, |ui| {
        ui.label(
            RichText::new("Six tracks from one song")
                .font(theme::semibold(17.0))
                .color(theme::INK),
        );
        ui.add_space(4.0);
        theme::caption(
            ui,
            "Vocals, drums, bass, guitar, piano and other, split on this phone. Nothing is uploaded.",
        );
        ui.add_space(12.0);
        theme::inset(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            split_preview(ui);
        });
        ui.add_space(14.0);
        if theme::primary_button(ui, "Separate song", ui.available_width()).clicked() {
            separate = true;
        }
        ui.add_space(6.0);
        theme::caption(
            ui,
            "The first run downloads a 55 MB model. Takes about half the song length.",
        );
    });
    if separate {
        app.separate_stems();
    }
}

/// Decorative mini waveforms for the six tracks, shown before separation.
fn split_preview(ui: &mut egui::Ui) {
    for (position, (index, name, icon)) in TRACKS.iter().enumerate() {
        let (row, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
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
        if position + 1 < TRACKS.len() {
            ui.add_space(2.0);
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
    theme::card(ui, |ui| {
        let (title, detail) = match phase {
            StemsPhase::DownloadingModel => (
                "Downloading the model".to_string(),
                "The 55 MB model downloads once and works for every song.".to_string(),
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
    theme::card(ui, |ui| {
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
    ui.add_space(12.0);
    mixer(app, ui);
    ui.add_space(12.0);
    export_panel(app, ui);
}

fn transport(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let duration = app.stems_duration.max(0.1);
    let cursor = app.cursor_time.unwrap_or(0.0).clamp(0.0, duration);
    let playing = app.player.is_playing();
    let mut toggle = false;
    let mut scrub: Option<f32> = None;
    let mut commit: Option<f32> = None;
    theme::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let (button, response) = ui.allocate_exact_size(Vec2::splat(54.0), Sense::click());
            let fill = if response.is_pointer_button_down_on() {
                theme::CREAM.gamma_multiply(0.85)
            } else if response.hovered() {
                theme::CREAM.gamma_multiply(0.93)
            } else {
                theme::CREAM
            };
            ui.painter().circle_filled(button.center(), 27.0, fill);
            theme::draw_icon(
                ui.painter(),
                if playing { Icon::Pause } else { Icon::Play },
                Rect::from_center_size(button.center(), Vec2::splat(22.0)),
                theme::NAVY,
            );
            if response.clicked() {
                toggle = true;
            }
            let width = ui.available_width();
            ui.allocate_ui_with_layout(
                Vec2::new(width, 54.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(crate::app::format_time(cursor))
                                .font(theme::semibold(14.0))
                                .color(theme::INK),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("of {}", crate::app::format_time(duration)))
                                    .font(theme::regular(11.5))
                                    .color(theme::MUTED),
                            );
                        });
                    });
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 26.0),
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
    let mut change: Option<(usize, StemChange)> = None;
    theme::card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(
            RichText::new("Mix")
                .font(theme::semibold(16.0))
                .color(theme::INK),
        );
        ui.add_space(10.0);
        for (position, (index, name, icon)) in TRACKS.iter().enumerate() {
            if position > 0 {
                theme::divider(ui);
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

/// One channel strip: icon badge, name, M and S toggles, and a volume slider.
fn mix_row(
    ui: &mut egui::Ui,
    index: usize,
    name: &str,
    icon: Icon,
    mix: &StemMix,
    gain: f32,
) -> RowAction {
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::hover());
    let audible = gain > 0.0;
    let id = ui.scope_id().with(("stem_row", index));
    let badge = Rect::from_min_size(
        Pos2::new(row.left(), row.center().y - 18.0),
        Vec2::splat(36.0),
    );
    let name_left = badge.right() + 2.0;
    let name_width = if width < 280.0 { 48.0 } else { 62.0 };
    let m_center = name_left + name_width + 18.0;
    let m_rect = Rect::from_center_size(Pos2::new(m_center, row.center().y), Vec2::splat(36.0));
    let s_rect = Rect::from_center_size(
        Pos2::new(m_rect.right() + 6.0 + 18.0, row.center().y),
        Vec2::splat(36.0),
    );
    let slider_left = s_rect.right() + 12.0;
    let slider_area = Rect::from_min_max(
        Pos2::new(slider_left, row.center().y - 22.0),
        Pos2::new(row.right(), row.center().y + 22.0),
    );
    let mute = ui.interact(
        m_rect.expand2(Vec2::new(0.0, 4.0)),
        id.with("mute"),
        Sense::click(),
    );
    let solo = ui.interact(
        s_rect.expand2(Vec2::new(0.0, 4.0)),
        id.with("solo"),
        Sense::click(),
    );
    let slider = ui.interact(slider_area, id.with("volume"), Sense::click_and_drag());

    let painter = ui.painter();
    theme::draw_icon(
        painter,
        icon,
        Rect::from_center_size(badge.center(), Vec2::splat(22.0)),
        if audible {
            theme::CREAM
        } else {
            theme::MUTED.gamma_multiply(0.65)
        },
    );
    let name_rect = Rect::from_min_max(
        Pos2::new(name_left, row.top()),
        Pos2::new(m_rect.left() - 6.0, row.bottom()),
    );
    painter.with_clip_rect(name_rect).text(
        Pos2::new(name_left, row.center().y),
        Align2::LEFT_CENTER,
        name,
        theme::medium(14.0),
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
    let track_left = slider_area.left() + 7.0;
    let track_right = slider_area.right() - 7.0;
    let track_width = (track_right - track_left).max(1.0);
    let track = Rect::from_min_max(
        Pos2::new(track_left, row.center().y - 2.0),
        Pos2::new(track_right, row.center().y + 2.0),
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
    let radius = if slider.dragged() { 8.5 } else { 7.0 };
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
    painter.circle_filled(rect.center(), 18.0, fill);
    let glyph = Rect::from_center_size(rect.center(), Vec2::splat(20.0));
    if on {
        theme::draw_icon(painter, icon, glyph, theme::NAVY);
    } else {
        painter.circle_stroke(rect.center(), 17.5, Stroke::new(1.0, theme::LINE));
        theme::draw_icon(painter, icon, glyph, theme::MUTED);
        // A slash across the icon marks the toggle as off.
        let inset = glyph.width() * 4.0 / 24.0;
        let start = Pos2::new(glyph.left() + inset, glyph.top() + inset);
        let end = Pos2::new(glyph.right() - inset, glyph.bottom() - inset);
        painter.line_segment([start, end], Stroke::new(4.0, fill));
        painter.line_segment([start, end], Stroke::new(1.8, theme::MUTED));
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
    theme::card(ui, |ui| {
        let (label, enabled) = if running {
            ("Exporting mix…", false)
        } else {
            ("Export mix", !silent)
        };
        if export_button(ui, label, Icon::Download, enabled).clicked() && enabled && !running {
            export = true;
        }
        if let Some(result) = &result {
            ui.add_space(10.0);
            match result {
                Ok(location) => {
                    ui.horizontal(|ui| {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                        ui.painter()
                            .circle_filled(icon_rect.center(), 9.0, theme::CYAN);
                        theme::draw_icon(
                            ui.painter(),
                            Icon::Check,
                            icon_rect.shrink(4.5),
                            theme::NAVY,
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("Saved to {location}"))
                                    .font(theme::regular(12.5))
                                    .color(theme::CREAM_DIM),
                            )
                            .wrap(),
                        );
                    });
                }
                Err(error) => {
                    ui.label(
                        RichText::new(error)
                            .font(theme::regular(12.5))
                            .color(theme::DANGER),
                    );
                }
            }
        }
        ui.add_space(10.0);
        theme::divider(ui);
        ui.add_space(4.0);
        if confirming {
            theme::caption(
                ui,
                "Remove the six stem files for this song? The song stays in Stems.",
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if theme::quiet_button(ui, "Remove", theme::DANGER).clicked() {
                    confirm = true;
                }
                if theme::quiet_button(ui, "Cancel", theme::MUTED).clicked() {
                    cancel = true;
                }
            });
        } else if theme::quiet_button(ui, "Remove stems", theme::MUTED).clicked() {
            remove = true;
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
fn export_button(ui: &mut egui::Ui, label: &str, icon: Icon, enabled: bool) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 50.0), Sense::click());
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
    let galley = painter.layout_no_wrap(label.to_owned(), theme::semibold(15.0), color);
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
