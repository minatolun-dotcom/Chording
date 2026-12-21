//! A small CPU rasteriser for egui, used only by tests.
//!
//! It exists so the phone layout can be checked without a GPU or a display:
//! the test runs the real UI, tessellates it, and writes a PPM screenshot.

use std::collections::HashMap;
use std::path::Path;

use eframe::egui::epaint::{ClippedPrimitive, ImageData, Primitive, TextureId};
use eframe::egui::{self, Pos2, Rect, Vec2};

use crate::app::ChordaiApp;
use crate::ui::theme;

#[derive(Default)]
struct Texture {
    size: [usize; 2],
    pixels: Vec<[u8; 4]>,
}

pub(crate) struct Preview {
    ctx: egui::Context,
    textures: HashMap<TextureId, Texture>,
    pixels_per_point: f32,
    downsample: usize,
}

impl Preview {
    pub(crate) fn new(pixels_per_point: f32, downsample: usize) -> Self {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        // Screenshots are taken frame by frame with no wall clock, so an
        // animation-free context captures the settled layout instead of a fade.
        ctx.all_styles_mut(|style| style.animation_time = 0.0);
        Self {
            ctx,
            textures: HashMap::new(),
            pixels_per_point,
            downsample,
        }
    }

    /// Run the UI several times so the font atlas and scroll areas settle, then
    /// write a PPM of the last frame.
    pub(crate) fn capture(&mut self, app: &mut ChordaiApp, logical: Vec2, path: &Path) {
        for _ in 0..3 {
            let _ = self.run(app, logical);
        }
        let primitives = self.run(app, logical);
        let (width, height, rgb) = render(
            &primitives,
            &self.textures,
            logical,
            self.pixels_per_point,
            self.downsample,
        );
        let mut ppm = Vec::with_capacity(width * height * 3 + 32);
        ppm.extend_from_slice(format!("P6\n{width} {height}\n255\n").as_bytes());
        ppm.extend_from_slice(&rgb);
        std::fs::write(path, ppm).expect("write preview");
    }

    fn run(&mut self, app: &mut ChordaiApp, logical: Vec2) -> Vec<ClippedPrimitive> {
        self.run_events(app, logical, Vec::new())
    }

    fn run_events(
        &mut self,
        app: &mut ChordaiApp,
        logical: Vec2,
        events: Vec<egui::Event>,
    ) -> Vec<ClippedPrimitive> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, logical)),
            events,
            ..Default::default()
        };
        let mut output = self.ctx.run_ui(input, |ui| app.draw(ui));
        for (id, deltas) in &output.textures_delta.set {
            for delta in deltas {
                let ImageData::Color(image) = &delta.image;
                let pixels: Vec<[u8; 4]> = image
                    .pixels
                    .iter()
                    .map(|pixel| [pixel.r(), pixel.g(), pixel.b(), pixel.a()])
                    .collect();
                match delta.pos {
                    None => {
                        self.textures.insert(
                            *id,
                            Texture {
                                size: image.size,
                                pixels,
                            },
                        );
                    }
                    Some([x, y]) => {
                        if let Some(target) = self.textures.get_mut(id) {
                            for row in 0..image.size[1] {
                                let source = row * image.size[0];
                                let destination = (y + row) * target.size[0] + x;
                                let count = image.size[0];
                                target.pixels[destination..destination + count]
                                    .copy_from_slice(&pixels[source..source + count]);
                            }
                        }
                    }
                }
            }
        }
        output.textures_delta.clear();
        self.ctx.tessellate(output.shapes, self.pixels_per_point)
    }
}

fn render(
    primitives: &[ClippedPrimitive],
    textures: &HashMap<TextureId, Texture>,
    logical: Vec2,
    ppp: f32,
    downsample: usize,
) -> (usize, usize, Vec<u8>) {
    let width = (logical.x * ppp) as usize;
    let height = (logical.y * ppp) as usize;
    let background = [
        theme::BG.r() as f32 / 255.0,
        theme::BG.g() as f32 / 255.0,
        theme::BG.b() as f32 / 255.0,
    ];
    let mut buffer = vec![background; width * height];

    for primitive in primitives {
        let Primitive::Mesh(mesh) = &primitive.primitive else {
            continue;
        };
        let clip = primitive.clip_rect;
        let clip_min_x = (clip.min.x * ppp).floor().clamp(0.0, width as f32) as i32;
        let clip_max_x = (clip.max.x * ppp).ceil().clamp(0.0, width as f32) as i32;
        let clip_min_y = (clip.min.y * ppp).floor().clamp(0.0, height as f32) as i32;
        let clip_max_y = (clip.max.y * ppp).ceil().clamp(0.0, height as f32) as i32;
        let texture = textures.get(&mesh.texture_id);

        for triangle in mesh.indices.as_chunks::<3>().0 {
            let vertex = [
                mesh.vertices[triangle[0] as usize],
                mesh.vertices[triangle[1] as usize],
                mesh.vertices[triangle[2] as usize],
            ];
            let p = [
                Pos2::new(vertex[0].pos.x * ppp, vertex[0].pos.y * ppp),
                Pos2::new(vertex[1].pos.x * ppp, vertex[1].pos.y * ppp),
                Pos2::new(vertex[2].pos.x * ppp, vertex[2].pos.y * ppp),
            ];
            let area =
                (p[1].x - p[0].x) * (p[2].y - p[0].y) - (p[2].x - p[0].x) * (p[1].y - p[0].y);
            if area.abs() < 1.0e-6 {
                continue;
            }
            let sign = area.signum();
            let min_x = p
                .iter()
                .map(|position| position.x)
                .fold(f32::INFINITY, f32::min)
                .floor()
                .max(clip_min_x as f32) as i32;
            let max_x = p
                .iter()
                .map(|position| position.x)
                .fold(f32::NEG_INFINITY, f32::max)
                .ceil()
                .min(clip_max_x as f32) as i32;
            let min_y = p
                .iter()
                .map(|position| position.y)
                .fold(f32::INFINITY, f32::min)
                .floor()
                .max(clip_min_y as f32) as i32;
            let max_y = p
                .iter()
                .map(|position| position.y)
                .fold(f32::NEG_INFINITY, f32::max)
                .ceil()
                .min(clip_max_y as f32) as i32;

            for y in min_y..max_y {
                for x in min_x..max_x {
                    let point = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let weights = [
                        sign * edge(p[1], p[2], point) / area.abs(),
                        sign * edge(p[2], p[0], point) / area.abs(),
                        sign * edge(p[0], p[1], point) / area.abs(),
                    ];
                    if weights.iter().any(|weight| *weight < -0.0005) {
                        continue;
                    }
                    let sum: f32 = weights.iter().sum();
                    if sum <= 0.0 {
                        continue;
                    }
                    let weights = weights.map(|weight| weight / sum);

                    let uv = [
                        vertex[0].uv.x * weights[0]
                            + vertex[1].uv.x * weights[1]
                            + vertex[2].uv.x * weights[2],
                        vertex[0].uv.y * weights[0]
                            + vertex[1].uv.y * weights[1]
                            + vertex[2].uv.y * weights[2],
                    ];
                    let color = [
                        vertex[0].color.r() as f32 * weights[0]
                            + vertex[1].color.r() as f32 * weights[1]
                            + vertex[2].color.r() as f32 * weights[2],
                        vertex[0].color.g() as f32 * weights[0]
                            + vertex[1].color.g() as f32 * weights[1]
                            + vertex[2].color.g() as f32 * weights[2],
                        vertex[0].color.b() as f32 * weights[0]
                            + vertex[1].color.b() as f32 * weights[1]
                            + vertex[2].color.b() as f32 * weights[2],
                        vertex[0].color.a() as f32 * weights[0]
                            + vertex[1].color.a() as f32 * weights[1]
                            + vertex[2].color.a() as f32 * weights[2],
                    ];

                    let texel = texture.map_or([255.0, 255.0, 255.0, 255.0], |texture| {
                        let tx = (uv[0] * texture.size[0] as f32)
                            .clamp(0.0, texture.size[0] as f32 - 1.0)
                            as usize;
                        let ty = (uv[1] * texture.size[1] as f32)
                            .clamp(0.0, texture.size[1] as f32 - 1.0)
                            as usize;
                        let pixel = texture.pixels[ty * texture.size[0] + tx];
                        [
                            pixel[0] as f32,
                            pixel[1] as f32,
                            pixel[2] as f32,
                            pixel[3] as f32,
                        ]
                    });

                    // egui colours and the font atlas are premultiplied sRGBA.
                    let source = [
                        color[0] * texel[0] / (255.0 * 255.0),
                        color[1] * texel[1] / (255.0 * 255.0),
                        color[2] * texel[2] / (255.0 * 255.0),
                        color[3] * texel[3] / (255.0 * 255.0),
                    ];
                    let destination = &mut buffer[y as usize * width + x as usize];
                    for channel in 0..3 {
                        destination[channel] =
                            source[channel] + destination[channel] * (1.0 - source[3]);
                    }
                }
            }
        }
    }

    let scale = downsample.max(1);
    let out_width = width / scale;
    let out_height = height / scale;
    let mut rgb = Vec::with_capacity(out_width * out_height * 3);
    for out_y in 0..out_height {
        for out_x in 0..out_width {
            let mut sum = [0.0f32; 3];
            for sample_y in 0..scale {
                for sample_x in 0..scale {
                    let pixel =
                        buffer[(out_y * scale + sample_y) * width + out_x * scale + sample_x];
                    for channel in 0..3 {
                        sum[channel] += pixel[channel];
                    }
                }
            }
            for value in sum {
                rgb.push(
                    (value / (scale * scale) as f32 * 255.0)
                        .clamp(0.0, 255.0)
                        .round() as u8,
                );
            }
        }
    }
    (out_width, out_height, rgb)
}

fn edge(a: Pos2, b: Pos2, point: Pos2) -> f32 {
    (b.x - a.x) * (point.y - a.y) - (b.y - a.y) * (point.x - a.x)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use chordai_core::theory::{Analysis, ChordSegment};

    use super::*;
    use crate::android::Insets;
    use crate::app::Screen;

    fn analysis() -> Analysis {
        Analysis {
            segments: vec![
                ChordSegment {
                    start: 0.0,
                    end: 11.0,
                    chord: "Bm".into(),
                    confidence: 0.88,
                },
                ChordSegment {
                    start: 11.0,
                    end: 23.0,
                    chord: "G".into(),
                    confidence: 0.74,
                },
                ChordSegment {
                    start: 23.0,
                    end: 35.0,
                    chord: "D".into(),
                    confidence: 0.81,
                },
                ChordSegment {
                    start: 35.0,
                    end: 47.0,
                    chord: "A".into(),
                    confidence: 0.69,
                },
                ChordSegment {
                    start: 47.0,
                    end: 62.0,
                    chord: "Bm".into(),
                    confidence: 0.9,
                },
                ChordSegment {
                    start: 62.0,
                    end: 78.0,
                    chord: "G".into(),
                    confidence: 0.77,
                },
                ChordSegment {
                    start: 78.0,
                    end: 94.0,
                    chord: "D".into(),
                    confidence: 0.83,
                },
                ChordSegment {
                    start: 94.0,
                    end: 110.0,
                    chord: "A".into(),
                    confidence: 0.71,
                },
                ChordSegment {
                    start: 110.0,
                    end: 132.0,
                    chord: "Em".into(),
                    confidence: 0.6,
                },
                ChordSegment {
                    start: 132.0,
                    end: 156.0,
                    chord: "F#m".into(),
                    confidence: 0.66,
                },
                ChordSegment {
                    start: 156.0,
                    end: 180.0,
                    chord: "Bm".into(),
                    confidence: 0.86,
                },
            ],
            key: Some("D".into()),
            bpm: Some(104.0),
            beat_phase: Some(0.25),
            time_signature: Some("4/4".into()),
            complexity: chordai_core::analysis::ChordComplexity::Precise,
            revision: chordai_core::theory::ANALYSIS_REVISION,
            transpose: 0,
            capo: 0,
            bpm_offset: 0,
            trim_start: 0.0,
            duration: 180.0,
        }
    }

    #[test]
    #[ignore = "writes PPM screenshots when CHORDAI_PREVIEW_DIR is set"]
    fn render_screens() {
        let Ok(directory) = std::env::var("CHORDAI_PREVIEW_DIR") else {
            return;
        };
        let directory = PathBuf::from(directory);
        std::fs::create_dir_all(&directory).expect("preview directory");

        let root = std::env::temp_dir().join(format!("chordai-preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("preview library");
        let seed = root.join("seed.wav");
        std::fs::write(&seed, b"RIFF").expect("seed");

        let phone = Vec2::new(390.0, 844.0);
        let mut preview = Preview::new(2.0, 2);

        let mut empty = ChordaiApp::with_root(root.join("empty"), Insets::default());
        preview.capture(&mut empty, phone, &directory.join("songs-empty.ppm"));
        preview.capture(
            &mut empty,
            Vec2::new(320.0, 640.0),
            &directory.join("songs-empty-small.ppm"),
        );
        empty.screen = Screen::Stems;
        preview.capture(&mut empty, phone, &directory.join("stems-empty.ppm"));
        empty.screen = Screen::Library;

        let mut app = ChordaiApp::with_root(root.join("songs"), Insets::default());
        let id = app
            .library
            .as_mut()
            .expect("library")
            .add(
                "Midnight City Lights (Extended Dance Remix)",
                &seed,
                "local",
            )
            .expect("entry");
        app.library
            .as_mut()
            .expect("library")
            .add("Slow Sunday Morning", &seed, "soundcloud")
            .expect("entry");
        let stems_ready_id = app
            .stems_library
            .as_mut()
            .expect("stems library")
            .add(
                "Midnight City Lights (Extended Dance Remix)",
                &seed,
                "local",
            )
            .expect("stems entry");
        let stems_plain_id = app
            .stems_library
            .as_mut()
            .expect("stems library")
            .add("Slow Sunday Morning", &seed, "soundcloud")
            .expect("stems entry");
        preview.capture(&mut app, phone, &directory.join("songs.ppm"));
        preview.capture(
            &mut app,
            Vec2::new(390.0, 1700.0),
            &directory.join("songs-tall.ppm"),
        );
        preview.capture(
            &mut app,
            Vec2::new(320.0, 640.0),
            &directory.join("songs-small.ppm"),
        );
        preview.capture(
            &mut app,
            Vec2::new(820.0, 600.0),
            &directory.join("songs-wide.ppm"),
        );
        app.screen = Screen::History;
        preview.capture(&mut app, phone, &directory.join("history.ppm"));
        app.screen = Screen::Library;
        app.link_open = true;
        preview.capture(&mut app, phone, &directory.join("songs-link.ppm"));
        app.link_open = false;
        app.song_query = "slow".to_string();
        app.search.freeze(
            "slow",
            [
                (
                    "Slow Dancing In A Burning Room (Live in L.A.)",
                    "codyates2181",
                    "6:13",
                ),
                ("Slow Sunday Morning — guitar cover", "Nina Plays", "3:42"),
                (
                    "Slow Dancing In A Burning Room (Lyrics)",
                    "Ethereal Music",
                    "4:01",
                ),
                ("How to play slow blues on guitar", "Blues Lab", "12:08"),
            ]
            .into_iter()
            .enumerate()
            .map(
                |(index, (title, author, duration))| chordai_core::source::YoutubeResult {
                    video_id: format!("preview{index}"),
                    title: title.to_string(),
                    author: author.to_string(),
                    duration: Some(duration.to_string()),
                    thumbnail_url: None,
                },
            )
            .collect(),
        );
        preview.capture(&mut app, phone, &directory.join("songs-search.ppm"));
        preview.capture(
            &mut app,
            Vec2::new(320.0, 640.0),
            &directory.join("songs-search-small.ppm"),
        );

        // The import overlay, which spans the download and the analysis.
        app.import = Some(crate::app::ImportFlow {
            target: crate::app::ImportTarget::Chords,
            video_id: "preview0".to_string(),
            title: "Slow Dancing In A Burning Room (Live in L.A.)".to_string(),
            received: 9_400_000,
            total: Some(15_692_741),
            phase: crate::app::ImportPhase::Downloading,
            phase_at: Instant::now(),
            error: None,
        });
        preview.capture(&mut app, phone, &directory.join("songs-import.ppm"));
        preview.capture(
            &mut app,
            Vec2::new(320.0, 640.0),
            &directory.join("songs-import-small.ppm"),
        );
        if let Some(flow) = app.import.as_mut() {
            flow.phase = crate::app::ImportPhase::Analysing;
            flow.phase_at = Instant::now() - Duration::from_secs(6);
        }
        preview.capture(
            &mut app,
            phone,
            &directory.join("songs-import-analysing.ppm"),
        );
        if let Some(flow) = app.import.as_mut() {
            flow.phase = crate::app::ImportPhase::Failed;
            flow.error = Some("The download stopped early at 9.4 MB.".to_string());
        }
        preview.capture(&mut app, phone, &directory.join("songs-import-failed.ppm"));
        app.import = None;

        app.search.unfreeze();
        app.song_query.clear();

        app.screen = Screen::Tuner;
        app.tuner.mic = crate::android::MicPermission::Granted;
        app.tuner.reading = Some(chordai_core::tuner::Reading {
            string: 1,
            cents: 6.0,
            frequency: 111.0,
            clarity: 0.9,
        });
        app.tuner.frozen = true;
        preview.capture(&mut app, phone, &directory.join("tuner.ppm"));
        preview.capture(
            &mut app,
            Vec2::new(320.0, 640.0),
            &directory.join("tuner-small.ppm"),
        );
        app.tuner.reading = Some(chordai_core::tuner::Reading {
            string: 5,
            cents: 0.0,
            frequency: 329.628,
            clarity: 0.95,
        });
        preview.capture(&mut app, phone, &directory.join("tuner-in-tune.ppm"));
        app.tuner.target = Some(1);
        app.tuner.reading = Some(chordai_core::tuner::Reading {
            string: 1,
            cents: -18.0,
            frequency: 108.9,
            clarity: 0.9,
        });
        preview.capture(&mut app, phone, &directory.join("tuner-pick.ppm"));

        app.tuner.set_instrument(1);
        app.tuner.reading = Some(chordai_core::tuner::Reading {
            string: 0,
            cents: -4.0,
            frequency: 41.2,
            clarity: 0.9,
        });
        preview.capture(&mut app, phone, &directory.join("tuner-bass.ppm"));
        app.tuner.set_instrument(2);
        app.tuner.reading = Some(chordai_core::tuner::Reading {
            string: 3,
            cents: 2.0,
            frequency: 440.0,
            clarity: 0.95,
        });
        preview.capture(&mut app, phone, &directory.join("tuner-ukulele.ppm"));
        app.tuner.menu = Some(crate::tuner::TunerMenu::Instruments);
        preview.capture(&mut app, phone, &directory.join("tuner-instruments.ppm"));
        app.tuner.menu = None;
        app.tuner.set_instrument(0);

        app.tuner.target = None;
        app.tuner.mic = crate::android::MicPermission::Unknown;
        app.tuner.reading = None;
        preview.capture(&mut app, phone, &directory.join("tuner-prompt.ppm"));
        app.tuner.mic = crate::android::MicPermission::Denied;
        preview.capture(&mut app, phone, &directory.join("tuner-denied.ppm"));

        app.screen = Screen::Analysis;
        app.selected_id = Some(id.clone());
        app.analysis = Some(analysis());
        app.waveform = (0..2000)
            .map(|index| {
                let sample = index as f32;
                let pulse = (sample * 0.05).sin().abs();
                let grain = ((sample * 1.7).sin() * (sample * 0.73).cos()).abs();
                (0.22 + 0.78 * pulse) * (0.3 + 0.7 * grain)
            })
            .collect();
        app.cursor_time = Some(42.0);
        preview.capture(&mut app, phone, &directory.join("song.ppm"));
        preview.capture(
            &mut app,
            Vec2::new(390.0, 1700.0),
            &directory.join("song-tall.ppm"),
        );
        preview.capture(
            &mut app,
            Vec2::new(320.0, 640.0),
            &directory.join("song-small.ppm"),
        );
        preview.capture(
            &mut app,
            Vec2::new(820.0, 600.0),
            &directory.join("song-wide.ppm"),
        );

        if let Some(analysis) = app.analysis.as_mut() {
            analysis.capo = 2;
        }
        preview.capture(&mut app, phone, &directory.join("song-capo.ppm"));

        if let Some(analysis) = app.analysis.as_mut() {
            analysis.key = Some("Bm".to_string());
            analysis.capo = 0;
            analysis.transpose = 0;
        }
        preview.capture(&mut app, phone, &directory.join("song-minor.ppm"));
        if let Some(analysis) = app.analysis.as_mut() {
            analysis.key = Some("D".to_string());
        }

        if let Some(analysis) = app.analysis.as_mut() {
            analysis.transpose = 2;
            analysis.capo = 2;
        }
        preview.capture(&mut app, phone, &directory.join("song-practice.ppm"));
        app.editing_segment = Some(1);
        app.edit_text = "D".to_string();
        preview.capture(&mut app, phone, &directory.join("song-editing.ppm"));
        app.editing_segment = None;
        app.cursor_time = None;
        app.analysis = None;
        preview.capture(&mut app, phone, &directory.join("song-empty.ppm"));

        // The Stems tab, in every state.
        let stems = crate::stems::stems_dir(&root.join("songs"), &stems_ready_id);
        std::fs::create_dir_all(&stems).expect("preview stems dir");
        for name in chordai_core::stems::STEM_NAMES {
            std::fs::write(stems.join(format!("{name}.wav")), b"RIFF").expect("stem");
        }
        app.screen = Screen::Stems;
        app.stems_home = true;
        app.stems_query.clear();
        preview.capture(&mut app, phone, &directory.join("stems-home.ppm"));
        preview.capture(
            &mut app,
            Vec2::new(320.0, 640.0),
            &directory.join("stems-home-small.ppm"),
        );
        app.stems_query = "slow".to_string();
        app.stems_search.freeze(
            "slow",
            [
                ("Slow Dancing In A Burning Room (Live in L.A.)", "codyates2181", "6:13"),
                ("Slow Sunday Morning — guitar cover", "Nina Plays", "3:42"),
                ("How to play slow blues on guitar", "Blues Lab", "12:08"),
            ]
            .into_iter()
            .enumerate()
            .map(|(index, (title, author, duration))| {
                chordai_core::source::YoutubeResult {
                    video_id: format!("preview{index}"),
                    title: title.to_string(),
                    author: author.to_string(),
                    duration: Some(duration.to_string()),
                    thumbnail_url: None,
                }
            })
            .collect(),
        );
        preview.capture(&mut app, phone, &directory.join("stems-search.ppm"));
        preview.capture(
            &mut app,
            Vec2::new(320.0, 640.0),
            &directory.join("stems-search-small.ppm"),
        );
        app.import = Some(crate::app::ImportFlow {
            target: crate::app::ImportTarget::Stems,
            video_id: "preview0".to_string(),
            title: "Slow Dancing In A Burning Room (Live in L.A.)".to_string(),
            received: 3_200_000,
            total: Some(8_000_000),
            phase: crate::app::ImportPhase::Downloading,
            phase_at: Instant::now(),
            error: None,
        });
        preview.capture(&mut app, phone, &directory.join("stems-import.ppm"));
        app.import = None;
        app.stems_search.unfreeze();
        app.stems_query.clear();
        app.select_stems_song(&stems_plain_id);
        app.stems_flow = None;
        app.export_flow = None;
        app.stems_picker_open = false;
        app.confirm_remove_stems = false;
        app.cursor_time = None;
        preview.capture(&mut app, phone, &directory.join("stems-idle.ppm"));
        preview.capture(
            &mut app,
            Vec2::new(320.0, 640.0),
            &directory.join("stems-idle-small.ppm"),
        );
        app.stems_picker_open = true;
        preview.capture(&mut app, phone, &directory.join("stems-picker.ppm"));
        app.stems_picker_open = false;

        let stems_id = app.stems_song.clone().expect("stems song");
        app.stems_flow = Some(crate::app::StemsFlow {
            song_id: stems_id.clone(),
            phase: crate::stems::StemsPhase::Separating,
            fraction: 0.42,
            started: Instant::now() - Duration::from_secs(23),
            estimated_total: Some(55.0),
            error: None,
        });
        preview.capture(&mut app, phone, &directory.join("stems-working.ppm"));
        preview.capture(
            &mut app,
            Vec2::new(320.0, 640.0),
            &directory.join("stems-working-small.ppm"),
        );
        if let Some(flow) = app.stems_flow.as_mut() {
            flow.error = Some("Could not download the stems model: offline.".to_string());
        }
        preview.capture(&mut app, phone, &directory.join("stems-failed.ppm"));
        app.stems_flow = None;

        app.select_stems_song(&stems_ready_id);
        assert!(app.stems_ready);
        let stems_id = app.stems_song.clone().expect("stems song");
        app.stems_duration = 247.0;
        app.cursor_time = Some(64.0);
        app.stem_mix = chordai_core::stems::StemMix {
            muted: [false, false, false, true, false, false],
            solo: None,
            volumes: [0.8, 1.0, 0.9, 1.0, 0.6, 0.7],
            enabled: false,
        };
        preview.capture(&mut app, phone, &directory.join("stems-ready.ppm"));
        preview.capture(
            &mut app,
            Vec2::new(320.0, 640.0),
            &directory.join("stems-ready-small.ppm"),
        );
        preview.capture(
            &mut app,
            Vec2::new(390.0, 1700.0),
            &directory.join("stems-ready-tall.ppm"),
        );
        preview.capture(
            &mut app,
            Vec2::new(820.0, 600.0),
            &directory.join("stems-ready-wide.ppm"),
        );
        app.export_flow = Some(crate::app::ExportFlow {
            song_id: stems_id.clone(),
            running: false,
            result: Some(Ok(
                "Downloads/Chording/Midnight City Lights (Extended Dance Remix) - stems mix.wav"
                    .to_string(),
            )),
        });
        preview.capture(&mut app, phone, &directory.join("stems-exported.ppm"));
        preview.capture(
            &mut app,
            Vec2::new(390.0, 1700.0),
            &directory.join("stems-exported-tall.ppm"),
        );
        app.export_flow = Some(crate::app::ExportFlow {
            song_id: stems_id.clone(),
            running: false,
            result: Some(Err("Could not save the mix: no space left.".to_string())),
        });
        preview.capture(&mut app, phone, &directory.join("stems-export-error.ppm"));
        app.export_flow = None;
        app.confirm_remove_stems = true;
        preview.capture(&mut app, phone, &directory.join("stems-remove.ppm"));
        preview.capture(
            &mut app,
            Vec2::new(390.0, 1700.0),
            &directory.join("stems-remove-tall.ppm"),
        );
        app.confirm_remove_stems = false;

        // A second song's job running while another song is shown.
        app.stems_ready = false;
        app.stems_flow = Some(crate::app::StemsFlow {
            song_id: "another-song".to_string(),
            phase: crate::stems::StemsPhase::Separating,
            fraction: 0.3,
            started: Instant::now(),
            estimated_total: None,
            error: None,
        });
        preview.capture(&mut app, phone, &directory.join("stems-busy-other.ppm"));
        app.stems_flow = None;

        let _ = std::fs::remove_dir_all(&root);
    }
}
