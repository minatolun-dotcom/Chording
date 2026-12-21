//! Turning a URL or a local path into a local audio file.

use std::fmt;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use url::Url;

/// Refuse to download more than this in one go.
const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlKind {
    Direct,
    YouTube,
    SoundCloud,
    Unsupported,
}

#[derive(Debug)]
pub struct SourceError(String);

impl SourceError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SourceError {}

impl From<std::io::Error> for SourceError {
    fn from(err: std::io::Error) -> Self {
        Self(err.to_string())
    }
}

impl From<reqwest::Error> for SourceError {
    fn from(err: reqwest::Error) -> Self {
        Self(err.to_string())
    }
}

fn host_matches(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

pub fn classify_url(raw: &str) -> UrlKind {
    let Ok(url) = Url::parse(raw.trim()) else {
        return UrlKind::Unsupported;
    };
    let Some(host) = url.host_str() else {
        return UrlKind::Unsupported;
    };
    let host = host.to_ascii_lowercase();

    if host_matches(&host, "youtube.com") || host == "youtu.be" {
        return UrlKind::YouTube;
    }
    if host_matches(&host, "soundcloud.com") {
        return UrlKind::SoundCloud;
    }
    match url.scheme() {
        "http" | "https" => UrlKind::Direct,
        _ => UrlKind::Unsupported,
    }
}

fn youtube_video_id(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    if host == "youtu.be" {
        return url
            .path_segments()
            .and_then(|mut segments| segments.next())
            .filter(|id| !id.is_empty())
            .map(str::to_string);
    }
    // /shorts/<id>, /embed/<id>, /live/<id>
    let mut segments = url.path_segments()?;
    match segments.next() {
        Some("shorts" | "embed" | "live") => {
            return segments
                .next()
                .filter(|id| !id.is_empty())
                .map(str::to_string);
        }
        Some("watch") => {}
        _ => {}
    }
    url.query_pairs()
        .find(|(key, _)| key == "v")
        .map(|(_, value)| value.into_owned())
}

fn http_client() -> Result<reqwest::blocking::Client, SourceError> {
    reqwest::blocking::Client::builder()
        .user_agent("chordai-rs/0.1")
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(900))
        .build()
        .map_err(SourceError::from)
}

/// A resolved, deciphered googlevideo URL for the best AAC audio track.
fn resolve_youtube(raw: &str) -> Result<String, SourceError> {
    let video_id = youtube_video_id(raw)
        .ok_or_else(|| SourceError::new("could not parse YouTube video id"))?;
    let runtime = tokio::runtime::Runtime::new()
        .map_err(|err| SourceError::new(format!("tokio runtime: {err}")))?;
    runtime.block_on(async move {
        use innertube::endpoints::player::{resolve_stream_url_full, select_format};
        use innertube::models::video::GetVideoInfoOptions;
        use innertube::{FormatFilter, FormatType, Innertube, QualityPreference, SessionOptions};

        let yt = Innertube::with_options(SessionOptions::default())
            .await
            .map_err(|err| SourceError::new(format!("YouTube init failed: {err}")))?;
        let filter = FormatFilter {
            format_type: FormatType::AudioOnly,
            quality: QualityPreference::Highest,
            // AAC in MP4 is what the analyser can decode; WebM/Opus is not.
            container: Some("mp4".to_string()),
        };
        // Only some player clients hand out a URL that serves the whole track;
        // the default one answers 403 to every range after the first.
        let options = GetVideoInfoOptions {
            client: Some("VISIONOS".to_string()),
            po_token: None,
            playback_context: None,
        };
        let info = yt
            .get_basic_info(&video_id, Some(&options))
            .await
            .map_err(|err| SourceError::new(format!("YouTube stream resolution failed: {err}")))?;
        let format = select_format(&info.player_response, &filter)
            .map_err(|err| SourceError::new(format!("no audio track: {err}")))?;
        resolve_stream_url_full(format, &yt.player.decipherer, None, None)
            .map_err(|err| SourceError::new(format!("YouTube stream resolution failed: {err}")))
    })
}

/// Total size from a range response's `Content-Range: bytes a-b/total`.
fn content_range_total(response: &reqwest::blocking::Response) -> Option<u64> {
    let value = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)?
        .to_str()
        .ok()?;
    value.rsplit('/').next()?.trim().parse().ok()
}

/// Pull a googlevideo stream in bounded pieces.
///
/// These URLs reject a plain request outright (403) and also reject an
/// open-ended `bytes=0-`, but a bounded range is served. Chunking keeps every
/// request acceptable and lets the transfer stop at the byte cap.
fn download_ranged(
    url: &str,
    partial: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), SourceError> {
    const CHUNK: u64 = 1024 * 1024;

    let client = http_client()?;
    let mut file = File::create(partial)?;
    let mut buffer = [0u8; 64 * 1024];
    let mut copied: u64 = 0;
    let mut total: Option<u64> = None;
    'chunks: loop {
        let end = copied + CHUNK - 1;
        // A busy CDN occasionally refuses one range with 403 or 429 even
        // though the URL is valid. Give that chunk one short retry before the
        // caller resolves a fresh URL and starts over.
        let mut attempt = 0usize;
        let mut response = loop {
            let response = client
                .get(url)
                .header(reqwest::header::RANGE, format!("bytes={copied}-{end}"))
                .send()?;
            let status = response.status();
            if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
                break 'chunks;
            }
            let retryable = status == reqwest::StatusCode::FORBIDDEN
                || status == reqwest::StatusCode::TOO_MANY_REQUESTS
                || status.is_server_error();
            if retryable && attempt < 1 {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(300));
                continue;
            }
            break response;
        };
        if total.is_none() {
            total = content_range_total(&response);
            progress(copied, total);
        }
        let mut wrote: u64 = 0;
        loop {
            let read = response.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            wrote += read as u64;
            copied += read as u64;
            if copied > MAX_DOWNLOAD_BYTES {
                return Err(SourceError::new("file is too large to download"));
            }
            file.write_all(&buffer[..read])?;
            progress(copied, total);
        }
        // A short answer means the stream ended.
        if wrote < CHUNK {
            break;
        }
    }
    file.sync_all()?;
    Ok(())
}

/// Resolve a YouTube stream and pull it in ranges, retrying from scratch with
/// a fresh signed URL when a transfer fails.
///
/// googlevideo URLs are short-lived and can answer 403 after serving the first
/// chunk, especially on mobile networks. Re-resolving gives a new URL and
/// usually succeeds; the partial file is deleted before each new attempt.
fn download_youtube(
    raw: &str,
    partial: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), SourceError> {
    const ATTEMPTS: usize = 3;
    let mut last_error = SourceError::new("YouTube download failed");
    for attempt in 0..ATTEMPTS {
        let url = match resolve_youtube(raw) {
            Ok(url) => url,
            Err(err) => {
                last_error = err;
                if attempt + 1 < ATTEMPTS {
                    std::thread::sleep(Duration::from_millis(400 * (attempt + 1) as u64));
                }
                continue;
            }
        };
        match download_ranged(&url, partial, progress) {
            Ok(()) => return Ok(()),
            Err(err) => {
                last_error = err;
                let _ = std::fs::remove_file(partial);
                if attempt + 1 < ATTEMPTS {
                    std::thread::sleep(Duration::from_millis(400 * (attempt + 1) as u64));
                }
            }
        }
    }
    Err(last_error)
}

/// One YouTube video from a search, trimmed to what the home page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YoutubeResult {
    pub video_id: String,
    pub title: String,
    pub author: String,
    /// `m:ss` or `h:mm:ss` as YouTube reported it, when available.
    pub duration: Option<String>,
    /// A small still for the row; `None` falls back to a drawn tile.
    pub thumbnail_url: Option<String>,
}

impl YoutubeResult {
    pub fn url(&self) -> String {
        format!("https://www.youtube.com/watch?v={}", self.video_id)
    }
}

/// The smallest still that will still look sharp in a row, so a search does
/// not pull a 720p frame per result.
fn pick_thumbnail(thumbnails: &[innertube::Thumbnail]) -> Option<String> {
    thumbnails
        .iter()
        .filter(|thumbnail| thumbnail.width >= 160)
        .min_by_key(|thumbnail| thumbnail.width)
        .or_else(|| thumbnails.iter().max_by_key(|thumbnail| thumbnail.width))
        .map(|thumbnail| thumbnail.url.clone())
}

/// Thumbnails are tens of kilobytes; anything much larger is not one.
const MAX_THUMBNAIL_BYTES: u64 = 4 * 1024 * 1024;

fn thumbnail_client() -> &'static reqwest::blocking::Client {
    static CLIENT: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .user_agent("chordai-rs/0.1")
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(12))
            .build()
            .unwrap_or_else(|_| reqwest::blocking::Client::new())
    })
}

/// Fetch one search-result still. One shared client keeps the image host's
/// connections warm across a whole result page.
pub fn fetch_thumbnail(url: &str) -> Result<Vec<u8>, SourceError> {
    let response = thumbnail_client().get(url).send()?.error_for_status()?;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_THUMBNAIL_BYTES)
    {
        return Err(SourceError::new("thumbnail is too large"));
    }
    let mut bytes = Vec::new();
    response.take(MAX_THUMBNAIL_BYTES).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// A reusable YouTube search client.
///
/// Building `Innertube` fetches player and visitor data, which costs more than
/// the search itself. Keep one client alive and reuse it for every query so
/// search-as-you-type stays fast.
pub struct YoutubeSearch {
    runtime: tokio::runtime::Runtime,
    client: Option<innertube::Innertube>,
}

impl YoutubeSearch {
    pub fn new() -> Result<Self, SourceError> {
        let runtime = tokio::runtime::Runtime::new()
            .map_err(|err| SourceError::new(format!("tokio runtime: {err}")))?;
        Ok(Self {
            runtime,
            client: None,
        })
    }

    /// Build the client ahead of the first query. Startup does not wait for
    /// this; it runs on the search worker so the first keystroke is quick.
    pub fn warm(&mut self) -> Result<(), SourceError> {
        let client = &mut self.client;
        self.runtime.block_on(async move {
            use innertube::Innertube;

            if client.is_none() {
                *client = Some(
                    Innertube::new()
                        .await
                        .map_err(|err| SourceError::new(format!("YouTube init failed: {err}")))?,
                );
            }
            Ok(())
        })
    }

    /// Videos matching `query`, relevance-ordered and capped at `limit`.
    pub fn search(&mut self, query: &str, limit: usize) -> Result<Vec<YoutubeResult>, SourceError> {
        let query = query.trim().to_string();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let limit = limit.max(1);
        self.warm()?;
        let client = &mut self.client;
        self.runtime.block_on(async move {
            use innertube::{SearchFilters, SearchResultItem, SearchTypeFilter};

            let Some(yt) = client.as_ref() else {
                return Ok(Vec::new());
            };
            let filters = SearchFilters {
                search_type: Some(SearchTypeFilter::Video),
                ..Default::default()
            };
            let results = yt
                .search_with_filters(&query, Some(&filters), None)
                .await
                .map_err(|err| SourceError::new(format!("YouTube search failed: {err}")))?;
            Ok(results
                .items
                .into_iter()
                .filter_map(|item| match item {
                    SearchResultItem::Video(video) => Some(YoutubeResult {
                        video_id: video.video_id,
                        title: video.title,
                        author: video.author,
                        duration: video.duration,
                        thumbnail_url: pick_thumbnail(&video.thumbnails),
                    }),
                    _ => None,
                })
                .take(limit)
                .collect())
        })
    }
}

fn resolve_soundcloud(raw: &str) -> Result<String, SourceError> {
    let runtime = tokio::runtime::Runtime::new()
        .map_err(|err| SourceError::new(format!("tokio runtime: {err}")))?;
    runtime.block_on(async move {
        use rsoundcloud::{ResourceId, SoundCloudClient, TracksApi};

        let client_id = SoundCloudClient::generate_client_id()
            .await
            .map_err(|err| SourceError::new(format!("SoundCloud client id failed: {err}")))?;
        let client = SoundCloudClient::new(Some(client_id.clone()), None)
            .await
            .map_err(|err| SourceError::new(format!("SoundCloud init failed: {err}")))?;
        let track = client
            .get_track(ResourceId::Url(raw.to_string()))
            .await
            .map_err(|err| SourceError::new(format!("SoundCloud track lookup failed: {err}")))?;
        let transcoding = track
            .track
            .media
            .transcodings
            .iter()
            .find(|transcoding| transcoding.format.protocol == "progressive")
            .or_else(|| track.track.media.transcodings.first())
            .ok_or_else(|| SourceError::new("SoundCloud track has no playable stream"))?;
        let separator = if transcoding.url.contains('?') {
            '&'
        } else {
            '?'
        };
        Ok(format!(
            "{}{separator}client_id={client_id}",
            transcoding.url
        ))
    })
}

/// Download a URL (direct, YouTube or SoundCloud) to `dest`, creating parent dirs.
pub fn download(raw: &str, dest: &Path) -> Result<(), SourceError> {
    download_with_progress(raw, dest, |_, _| {})
}

/// `download`, reporting `(bytes written, total bytes when the server says)`.
pub fn download_with_progress(
    raw: &str,
    dest: &Path,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<(), SourceError> {
    let kind = classify_url(raw);
    if kind == UrlKind::Unsupported {
        return Err(SourceError::new(format!("unsupported URL: {raw}")));
    }

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file_name = dest
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".to_string());
    let partial = dest.with_file_name(format!("{file_name}.part"));

    let result = match kind {
        UrlKind::YouTube => download_youtube(raw, &partial, &mut progress),
        UrlKind::SoundCloud => {
            resolve_soundcloud(raw).and_then(|url| download_url(&url, &partial, &mut progress))
        }
        _ => download_url(raw.trim(), &partial, &mut progress),
    };

    match result {
        Ok(()) => {
            std::fs::rename(&partial, dest)?;
            Ok(())
        }
        Err(err) => {
            let _ = std::fs::remove_file(&partial);
            Err(err)
        }
    }
}

fn download_url(
    url: &str,
    partial: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), SourceError> {
    let client = http_client()?;
    let mut response = client.get(url).send()?.error_for_status()?;
    let total = response.content_length();
    if total.is_some_and(|length| length > MAX_DOWNLOAD_BYTES) {
        return Err(SourceError::new("file is too large to download"));
    }
    progress(0, total);

    let mut file = File::create(partial)?;
    let mut buffer = [0u8; 64 * 1024];
    let mut copied: u64 = 0;
    loop {
        let read = response.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        copied += read as u64;
        if copied > MAX_DOWNLOAD_BYTES {
            return Err(SourceError::new("file is too large to download"));
        }
        file.write_all(&buffer[..read])?;
        progress(copied, total);
    }
    file.sync_all()?;
    Ok(())
}

/// Copy a local file into the library, creating parent dirs.
pub fn copy_local(from: &Path, to: &Path) -> Result<(), SourceError> {
    if !from.is_file() {
        return Err(SourceError::new(format!(
            "not a readable file: {}",
            from.display()
        )));
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(from, to)?;
    Ok(())
}
