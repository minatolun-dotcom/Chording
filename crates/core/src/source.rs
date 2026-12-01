//! Turning a URL or a local path into a local audio file.

use std::fmt;
use std::fs::File;
use std::path::Path;

use url::Url;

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
    url.query_pairs()
        .find(|(key, _)| key == "v")
        .map(|(_, value)| value.into_owned())
}

fn http_client() -> Result<reqwest::blocking::Client, SourceError> {
    reqwest::blocking::Client::builder()
        .user_agent("chordai-rs/0.1")
        .build()
        .map_err(SourceError::from)
}

fn resolve_youtube(raw: &str) -> Result<String, SourceError> {
    let video_id = youtube_video_id(raw)
        .ok_or_else(|| SourceError::new("could not parse YouTube video id"))?;
    let runtime = tokio::runtime::Runtime::new()
        .map_err(|err| SourceError::new(format!("tokio runtime: {err}")))?;
    runtime.block_on(async move {
        use innertube::{FormatFilter, FormatType, Innertube, QualityPreference};

        let yt = Innertube::new()
            .await
            .map_err(|err| SourceError::new(format!("YouTube init failed: {err}")))?;
        let filter = FormatFilter {
            format_type: FormatType::AudioOnly,
            quality: QualityPreference::Highest,
            container: None,
        };
        yt.get_stream_url(&video_id, &filter)
            .await
            .map_err(|err| SourceError::new(format!("YouTube stream resolution failed: {err}")))
    })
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
    let resolved = match classify_url(raw) {
        UrlKind::Direct => raw.trim().to_string(),
        UrlKind::YouTube => resolve_youtube(raw)?,
        UrlKind::SoundCloud => resolve_soundcloud(raw)?,
        UrlKind::Unsupported => {
            return Err(SourceError::new(format!("unsupported URL: {raw}")));
        }
    };

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let client = http_client()?;
    let mut response = client.get(&resolved).send()?.error_for_status()?;
    let mut file = File::create(dest)?;
    std::io::copy(&mut response, &mut file)?;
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
