//! Search-as-you-type over YouTube, kept off the UI thread.
//!
//! Typing debounces into one request to a single long-lived worker. The worker
//! keeps its YouTube client warm, since building one costs more than a search,
//! and drops any request that a newer keystroke has already made obsolete.
//! Stills are fetched and decoded on separate threads once a result page is on
//! screen, so they never delay the next query.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use chordai_core::source::{YoutubeResult, YoutubeSearch};

/// Long enough to swallow typing, short enough to feel immediate.
const DEBOUNCE: Duration = Duration::from_millis(260);
const LIMIT: usize = 12;

enum Message {
    Results {
        id: u64,
        result: Result<Vec<YoutubeResult>, String>,
    },
    Thumbnail {
        id: u64,
        video_id: String,
        pixels: Vec<u8>,
        size: [usize; 2],
    },
}

pub(crate) struct Search {
    requests: Sender<(u64, String)>,
    replies: Receiver<Message>,
    next_id: u64,
    /// Latest typed query, waiting out the debounce.
    pending: Option<(String, Instant)>,
    /// Last text seen, so a settled query is not searched again every frame.
    seen: String,
    /// Query the worker is answering, with its request id.
    in_flight: Option<(u64, String)>,
    /// Id of the results on screen; stills from other ids are ignored.
    shown: u64,
    /// Query the current results or error belong to.
    answered: String,
    pub(crate) results: Vec<YoutubeResult>,
    pub(crate) error: Option<String>,
    thumbnails: HashMap<String, eframe::egui::TextureHandle>,
    /// Stills still on their way for the visible results.
    thumbs_outstanding: usize,
    /// Set by previews so a screenshot never depends on the network.
    frozen: bool,
}

impl Search {
    pub(crate) fn new() -> Self {
        let (requests, worker_requests) = mpsc::channel::<(u64, String)>();
        let (worker_replies, replies) = mpsc::channel::<Message>();
        std::thread::spawn(move || worker(worker_requests, worker_replies));
        Self {
            requests,
            replies,
            next_id: 0,
            pending: None,
            seen: String::new(),
            in_flight: None,
            shown: 0,
            answered: String::new(),
            results: Vec::new(),
            error: None,
            thumbnails: HashMap::new(),
            thumbs_outstanding: 0,
            frozen: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn freeze(&mut self, query: &str, results: Vec<YoutubeResult>) {
        self.frozen = true;
        self.answered = query.to_string();
        self.results = results;
    }

    #[cfg(test)]
    pub(crate) fn unfreeze(&mut self) {
        self.frozen = false;
    }

    /// Advance the debounce and collect anything that has landed. Called once
    /// per frame while the home page is visible.
    pub(crate) fn poll(&mut self, input: &str, ctx: &eframe::egui::Context) {
        if self.frozen {
            return;
        }
        let query = input.trim().to_string();
        if query.is_empty() {
            self.pending = None;
            self.seen.clear();
            self.in_flight = None;
            self.answered.clear();
            self.results.clear();
            self.error = None;
            self.thumbnails.clear();
            self.thumbs_outstanding = 0;
            // Drop late answers so they cannot appear under the next query.
            while self.replies.try_recv().is_ok() {}
            return;
        }

        if query != self.seen {
            self.seen = query.clone();
            self.pending = Some((query, Instant::now()));
        } else if self
            .pending
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= DEBOUNCE)
        {
            let query = self
                .pending
                .take()
                .map(|(text, _)| text)
                .unwrap_or_default();
            self.send(query);
        }

        loop {
            match self.replies.try_recv() {
                Ok(Message::Results { id, result }) => {
                    let Some((current, query)) = self.in_flight.clone() else {
                        continue;
                    };
                    if current != id {
                        continue;
                    }
                    self.in_flight = None;
                    self.answered = query;
                    self.shown = id;
                    self.thumbnails.clear();
                    self.thumbs_outstanding = 0;
                    match result {
                        Ok(items) => {
                            self.thumbs_outstanding = items
                                .iter()
                                .filter(|video| video.thumbnail_url.is_some())
                                .count();
                            self.results = items;
                            self.error = None;
                        }
                        Err(err) => {
                            self.results.clear();
                            self.error = Some(err);
                        }
                    }
                }
                Ok(Message::Thumbnail {
                    id,
                    video_id,
                    pixels,
                    size,
                }) => {
                    if id != self.shown {
                        continue;
                    }
                    // A still that could not be fetched or decoded is reported
                    // empty, so the pending count always drains.
                    self.thumbs_outstanding = self.thumbs_outstanding.saturating_sub(1);
                    if pixels.is_empty() {
                        continue;
                    }
                    let image = eframe::egui::ColorImage::from_rgba_unmultiplied(size, &pixels);
                    let texture = ctx.load_texture(
                        format!("youtube-{video_id}"),
                        image,
                        eframe::egui::TextureOptions::LINEAR,
                    );
                    self.thumbnails.insert(video_id, texture);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.in_flight = None;
                    self.error = Some("YouTube search stopped unexpectedly.".to_string());
                    break;
                }
            }
        }
    }

    fn send(&mut self, query: String) {
        self.next_id += 1;
        match self.requests.send((self.next_id, query.clone())) {
            Ok(()) => self.in_flight = Some((self.next_id, query)),
            Err(_) => self.error = Some("YouTube search is unavailable.".to_string()),
        }
    }

    /// A still for a visible row, if it has arrived.
    pub(crate) fn thumbnail(&self, video_id: &str) -> Option<eframe::egui::TextureHandle> {
        self.thumbnails.get(video_id).cloned()
    }

    /// True while a query is waiting or running, for the "searching" label.
    pub(crate) fn is_searching(&self) -> bool {
        self.pending.is_some() || self.in_flight.is_some()
    }

    /// True while anything is outstanding, so the page keeps repainting.
    pub(crate) fn is_active(&self) -> bool {
        self.is_searching() || self.thumbs_outstanding > 0
    }

    /// The query the visible results belong to.
    pub(crate) fn answered(&self) -> &str {
        &self.answered
    }
}

fn worker(requests: Receiver<(u64, String)>, replies: Sender<Message>) {
    let Ok(mut search) = YoutubeSearch::new() else {
        // Without a runtime there is nothing to retry; report every query.
        while let Ok((id, _)) = requests.recv() {
            let _ = replies.send(Message::Results {
                id,
                result: Err("YouTube search is unavailable on this device.".to_string()),
            });
        }
        return;
    };
    // Get the expensive client setup out of the way while the page is idle, so
    // the first typed query only pays for the search itself.
    let _ = search.warm();
    while let Ok((mut id, mut query)) = requests.recv() {
        // A burst of keystrokes collapses to its newest query: earlier ones
        // were never on screen long enough to matter.
        while let Ok((newer_id, newer_query)) = requests.try_recv() {
            id = newer_id;
            query = newer_query;
        }
        let result = search.search(&query, LIMIT).map_err(|err| err.to_string());
        let stills: Vec<(String, String)> = match &result {
            Ok(items) => items
                .iter()
                .filter_map(|video| Some((video.video_id.clone(), video.thumbnail_url.clone()?)))
                .collect(),
            Err(_) => Vec::new(),
        };
        if replies.send(Message::Results { id, result }).is_err() {
            return;
        }
        if stills.is_empty() {
            continue;
        }
        // A page of stills must not hold up the next query, so they load on
        // their own thread and stream in as textures.
        let replies = replies.clone();
        std::thread::spawn(move || {
            for (video_id, url) in stills {
                let decoded = chordai_core::source::fetch_thumbnail(&url)
                    .ok()
                    .and_then(|bytes| image::load_from_memory(&bytes).ok());
                let (pixels, size) = match decoded {
                    Some(image) => {
                        let rgba = image.to_rgba8();
                        let size = [rgba.width() as usize, rgba.height() as usize];
                        (rgba.into_raw(), size)
                    }
                    None => (Vec::new(), [0, 0]),
                };
                let sent = replies.send(Message::Thumbnail {
                    id,
                    video_id,
                    pixels,
                    size,
                });
                if sent.is_err() {
                    return;
                }
            }
        });
    }
}
