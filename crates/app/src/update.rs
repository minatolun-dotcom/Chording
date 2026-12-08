//! Launch-time update check and resumable background APK download.
//!
//! The check is deliberately small: read the latest GitHub release, compare its
//! tag with this build, and download the APK next to the library. Both the
//! finished APK and an interrupted `.part` file survive a restart, so a slow or
//! failed download resumes where it stopped instead of starting over. The
//! installer is only opened when the user taps Install; Android still shows its
//! own confirmation. Nothing is installed silently.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use serde::Deserialize;

/// Where releases are published. A compile-time override lets the emulator
/// test run against a local server without changing the production URL.
const LATEST_RELEASE: &str =
    "https://api.github.com/repos/minatolun-dotcom/Chording/releases/latest";

fn endpoint() -> String {
    option_env!("CHORDAI_UPDATE_ENDPOINT")
        .unwrap_or(LATEST_RELEASE)
        .to_string()
}

const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const USER_AGENT: &str = "Chording-Android-Updater";
/// Read size for the network stream. Larger reads keep a fast connection busy
/// without allocating much on the phone.
const READ_BUFFER: usize = 128 * 1024;
/// How often progress crosses to the UI thread while downloading.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
/// A whole APK download may legitimately take a while on a phone network; a
/// stalled transfer now fails into a `.part` that the next attempt resumes.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    Downloading {
        version: String,
        received: u64,
        total: Option<u64>,
    },
    Ready {
        version: String,
    },
    Failed {
        message: String,
    },
}

impl Status {
    /// A failed launch check is not worth a popup: only a failure after an
    /// update was found (so a version is known) is shown to the user.
    fn is_visible(&self) -> bool {
        matches!(
            self,
            Self::Downloading { .. } | Self::Ready { .. } | Self::Failed { .. }
        )
    }
}

pub(crate) enum Event {
    Downloading {
        version: String,
        total: Option<u64>,
        notes: String,
    },
    Progress {
        received: u64,
        total: Option<u64>,
    },
    Ready {
        version: String,
        path: PathBuf,
        notes: String,
    },
    Failed(String),
}

/// Owns the background check and the downloaded APK.
pub struct Updater {
    status: Status,
    rx: Option<Receiver<Event>>,
    apk: Option<PathBuf>,
    /// A freshly downloaded APK the caller should hand to the installer to
    /// stage. Taken once, so the copy does not restart every frame.
    prepare: Option<PathBuf>,
    version: Option<String>,
    notes: String,
    notice: Option<String>,
    updates: PathBuf,
    received: u64,
    total: Option<u64>,
    /// Starts minimized on every launch and stays where the user put it.
    expanded: bool,
}

impl Default for Updater {
    fn default() -> Self {
        Self {
            status: Status::Idle,
            rx: None,
            apk: None,
            prepare: None,
            version: None,
            notes: String::new(),
            notice: None,
            updates: PathBuf::new(),
            received: 0,
            total: None,
            expanded: false,
        }
    }
}

impl Updater {
    /// Start the launch check. `updates` is an app-private directory.
    pub fn check(updates: PathBuf) -> Self {
        let mut updater = Self {
            updates,
            ..Self::default()
        };
        updater.start();
        updater
    }

    fn start(&mut self) {
        self.status = Status::Checking;
        let updates = self.updates.clone();
        let (sender, receiver) = mpsc::channel();
        self.rx = Some(receiver);
        std::thread::spawn(move || {
            if let Err(error) = run_check(&endpoint(), &updates, &sender) {
                let _ = sender.send(Event::Failed(error));
            }
        });
    }

    /// Resume a paused download, or try the launch check again. The partial
    /// file is kept, so this continues from the bytes already on disk.
    pub fn retry(&mut self) {
        if !matches!(self.status, Status::Failed { .. }) {
            return;
        }
        self.start();
    }

    /// Drain background events. Returns true when anything changed, so the UI
    /// can request a repaint.
    pub fn poll(&mut self) -> bool {
        let Some(receiver) = &self.rx else {
            return false;
        };
        let mut changed = false;
        loop {
            match receiver.try_recv() {
                Ok(event) => {
                    changed = true;
                    match event {
                        Event::Downloading {
                            version,
                            total,
                            notes,
                        } => {
                            self.version = Some(version.clone());
                            if !notes.is_empty() {
                                self.notes = notes;
                            }
                            self.received = 0;
                            self.total = total;
                            self.status = Status::Downloading {
                                version,
                                received: 0,
                                total,
                            };
                        }
                        Event::Progress { received, total } => {
                            self.received = received;
                            if total.is_some() {
                                self.total = total;
                            }
                            if let Status::Downloading {
                                received: done,
                                total: known,
                                ..
                            } = &mut self.status
                            {
                                *done = received;
                                if total.is_some() {
                                    *known = total;
                                }
                            }
                        }
                        Event::Ready {
                            version,
                            path,
                            notes,
                        } => {
                            if !notes.is_empty() {
                                self.notes = notes;
                            }
                            // A cached APK arrives with no progress events, so
                            // take its size from the file for the details.
                            if let Ok(meta) = fs::metadata(&path) {
                                self.received = meta.len();
                                self.total = Some(meta.len());
                            }
                            self.prepare = Some(path.clone());
                            self.apk = Some(path);
                            self.version = Some(version.clone());
                            self.status = Status::Ready { version };
                            self.notice = None;
                        }
                        Event::Failed(error) => {
                            log::warn!("update failed: {error}");
                            self.status = Status::Failed { message: error };
                        }
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.rx = None;
                    break;
                }
            }
        }
        changed
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn apk_path(&self) -> Option<&Path> {
        self.apk.as_deref()
    }

    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    pub fn notes(&self) -> &str {
        &self.notes
    }

    pub fn received(&self) -> u64 {
        self.received
    }

    pub fn total(&self) -> Option<u64> {
        self.total
    }

    /// The popup starts minimized and is never opened by the updater itself.
    pub fn is_expanded(&self) -> bool {
        self.expanded
    }

    pub fn toggle_expanded(&mut self) {
        self.expanded = !self.expanded;
    }

    /// The APK that just finished downloading, if the installer should stage
    /// it. Returns it only once.
    pub fn take_prepare_request(&mut self) -> Option<PathBuf> {
        self.prepare.take()
    }

    pub fn should_show(&self) -> bool {
        self.status.is_visible() && self.version.is_some()
    }

    pub fn set_notice(&mut self, notice: impl Into<String>) {
        self.notice = Some(notice.into());
    }

    /// True while the check or the download is still moving. The UI uses this
    /// to keep asking for frames: otherwise an idle app never polls the worker,
    /// so a finished download and its staged session wait for a tap.
    pub fn is_checking(&self) -> bool {
        matches!(self.status, Status::Checking | Status::Downloading { .. })
    }

    #[cfg(test)]
    pub(crate) fn preview(status: Status) -> Self {
        let (version, received, total) = match &status {
            Status::Downloading {
                version,
                received,
                total,
            } => (Some(version.clone()), *received, *total),
            Status::Ready { version } => (Some(version.clone()), 15_692_741, Some(15_692_741)),
            // Keep the card visible so its paused state can be previewed.
            Status::Failed { .. } => (Some("0.4.10".to_string()), 0, None),
            _ => (None, 0, None),
        };
        let apk = Some(PathBuf::from("/tmp/Chording-preview.apk"));
        Self {
            status,
            apk,
            version,
            notes: "Faster updates\n· Downloads resume where they stopped\n· A finished APK is kept across restarts".to_string(),
            received,
            total,
            ..Self::default()
        }
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// Check the endpoint and download a newer APK. Exposed for tests; the app
/// calls it on a worker thread through `Updater::check`.
pub(crate) fn run_check(
    endpoint: &str,
    updates: &Path,
    events: &mpsc::Sender<Event>,
) -> Result<(), String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(15))
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|error| format!("could not create the update client: {error}"))?;

    // A finished APK from a previous launch is an update already on disk.
    // Report it immediately, so the popup is ready without waiting for the
    // network (and still works when the phone is offline).
    let cached = cached_update(updates, CURRENT_VERSION);
    if let Some((cached_version, cached_path)) = &cached {
        let _ = events.send(Event::Ready {
            version: cached_version.clone(),
            path: cached_path.clone(),
            notes: read_notes(updates, cached_version),
        });
    }

    let release = match fetch_release(&client, endpoint) {
        Ok(release) => release,
        Err(error) => {
            if cached.is_some() {
                log::warn!("could not check for a newer release: {error}");
                return Ok(());
            }
            return Err(error);
        }
    };
    let version = release.tag_name.trim().trim_start_matches(['v', 'V']);
    if !is_newer(version, CURRENT_VERSION) {
        log::info!("Chording {CURRENT_VERSION} is up to date");
        return Ok(());
    }

    let notes = clean_notes(&release.body);
    if cached.as_ref().is_some_and(|(cached, _)| cached == version) {
        // The newest release is already in the cache; do not download it again.
        return Ok(());
    }

    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case("Chording.apk"))
        .or_else(|| {
            release
                .assets
                .iter()
                .find(|asset| asset.name.to_ascii_lowercase().ends_with(".apk"))
        })
        .ok_or_else(|| format!("release {version} has no APK asset"))?;

    fs::create_dir_all(updates)
        .map_err(|error| format!("could not create the update folder: {error}"))?;

    match download_apk(&client, asset, version, updates, &notes, events) {
        Ok(path) => {
            let _ = events.send(Event::Ready {
                version: version.to_string(),
                path,
                notes,
            });
            Ok(())
        }
        Err(error) => {
            // A newer release failed, but an older APK is still installable.
            // Put that back on screen instead of leaving a stalled download.
            if let Some((cached_version, cached_path)) = cached {
                let _ = events.send(Event::Ready {
                    version: cached_version.clone(),
                    path: cached_path,
                    notes: read_notes(updates, &cached_version),
                });
                Ok(())
            } else {
                Err(error)
            }
        }
    }
}

fn fetch_release(client: &reqwest::blocking::Client, endpoint: &str) -> Result<Release, String> {
    let response = client
        .get(endpoint)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|error| format!("could not reach the release server: {error}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "release server returned HTTP {}",
            response.status()
        ));
    }
    response
        .json()
        .map_err(|error| format!("could not read the release: {error}"))
}

fn download_apk(
    client: &reqwest::blocking::Client,
    asset: &Asset,
    version: &str,
    updates: &Path,
    notes: &str,
    events: &mpsc::Sender<Event>,
) -> Result<PathBuf, String> {
    let final_path = final_path(updates, version);
    let partial = partial_path(updates, version);

    if final_path.is_file() && looks_like_apk(&final_path) {
        return Ok(final_path);
    }

    // A partial file for another version is useless now; keep only this one.
    if let Ok(entries) = fs::read_dir(updates) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path != partial
                && path
                    .extension()
                    .is_some_and(|extension| extension == "part")
            {
                let _ = fs::remove_file(path);
            }
        }
    }

    let mut offset = fs::metadata(&partial).map(|meta| meta.len()).unwrap_or(0);
    if offset > 0 {
        log::info!("resuming the update download at {offset} bytes");
    }
    let _ = events.send(Event::Downloading {
        version: version.to_string(),
        total: None,
        notes: notes.to_string(),
    });

    let mut request = client.get(&asset.browser_download_url);
    if offset > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={offset}-"));
    }
    let mut response = request
        .send()
        .map_err(|error| format!("could not download the update: {error}"))?;

    let status = response.status();
    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        // The partial file may already hold every byte; finish it. Otherwise
        // the server cannot resume this file, so start clean next time.
        if let Some(total) = response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(content_range_total)
            && total == offset
        {
            return finish_download(partial, final_path, version, updates, notes);
        }
        let _ = fs::remove_file(&partial);
        return Err("The update download could not resume. Tap Resume to start again.".to_string());
    }
    if !status.is_success() {
        return Err(format!("update download returned HTTP {status}"));
    }

    let mut total = response.content_length();
    if status == reqwest::StatusCode::PARTIAL_CONTENT {
        let header = response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(parse_content_range);
        if let Some((start, range_total)) = header {
            if start != offset {
                let _ = fs::remove_file(&partial);
                return Err("The update download restarted. Tap Resume to try again.".to_string());
            }
            total = range_total.or_else(|| total.map(|length| offset + length));
        } else {
            total = total.map(|length| offset + length);
        }
    } else if offset > 0 {
        // The server ignored the range and is sending the whole file.
        offset = 0;
    }

    let mut file = if offset == 0 {
        File::create(&partial)
    } else {
        OpenOptions::new().append(true).open(&partial)
    }
    .map_err(|error| format!("could not save the update: {error}"))?;

    // Tell the UI the real size and resume offset as soon as the headers are
    // in, instead of leaving 0% on screen while the first bytes arrive.
    let _ = events.send(Event::Progress {
        received: offset,
        total,
    });

    let mut received = offset;
    let mut last_report = Instant::now();
    let mut buffer = vec![0u8; READ_BUFFER];
    let outcome = loop {
        match response.read(&mut buffer) {
            Ok(0) => break Ok(()),
            Ok(read) => {
                if let Err(error) = file.write_all(&buffer[..read]) {
                    break Err(format!("could not write the update: {error}"));
                }
                received += read as u64;
                if last_report.elapsed() >= PROGRESS_INTERVAL {
                    let _ = events.send(Event::Progress { received, total });
                    last_report = Instant::now();
                }
            }
            Err(error) => break Err(format!("update download interrupted: {error}")),
        }
    };
    // Flush even on failure: the bytes already read are the resume point.
    let _ = file.flush();
    drop(file);
    let _ = events.send(Event::Progress { received, total });
    outcome?;

    if total.is_some_and(|total| received < total) {
        return Err(format!(
            "The download stopped early at {}. Tap Resume to continue.",
            megabytes(received)
        ));
    }
    if received == 0 {
        let _ = fs::remove_file(&partial);
        return Err("the update download was empty".to_string());
    }

    finish_download(partial, final_path, version, updates, notes)
}

fn finish_download(
    partial: PathBuf,
    final_path: PathBuf,
    version: &str,
    updates: &Path,
    notes: &str,
) -> Result<PathBuf, String> {
    if !looks_like_apk(&partial) {
        let _ = fs::remove_file(&partial);
        return Err(
            "The downloaded update was not a valid APK. Tap Resume to try again.".to_string(),
        );
    }
    let _ = fs::remove_file(&final_path);
    fs::rename(&partial, &final_path)
        .map_err(|error| format!("could not store the update: {error}"))?;
    if !notes.is_empty() {
        let _ = fs::write(notes_path(updates, version), notes);
    }

    // Older downloads are no longer useful.
    if let Ok(entries) = fs::read_dir(updates) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path != final_path && path.extension().is_some_and(|extension| extension == "apk") {
                let _ = fs::remove_file(path);
            }
        }
    }
    Ok(final_path)
}

fn cached_update(updates: &Path, current: &str) -> Option<(String, PathBuf)> {
    let mut best: Option<(String, PathBuf, [u64; 3])> = None;
    for entry in fs::read_dir(updates).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(version) = name
            .strip_prefix("Chording-")
            .and_then(|name| name.strip_suffix(".apk"))
        else {
            continue;
        };
        if !is_newer(version, current) {
            continue;
        }
        let Some(key) = version_key(version) else {
            continue;
        };
        let path = entry.path();
        if !looks_like_apk(&path) {
            continue;
        }
        if best.as_ref().is_none_or(|(_, _, best_key)| key > *best_key) {
            best = Some((version.to_string(), path, key));
        }
    }
    best.map(|(version, path, _)| (version, path))
}

fn final_path(updates: &Path, version: &str) -> PathBuf {
    updates.join(format!("Chording-{version}.apk"))
}

fn partial_path(updates: &Path, version: &str) -> PathBuf {
    updates.join(format!("Chording-{version}.apk.part"))
}

fn notes_path(updates: &Path, version: &str) -> PathBuf {
    updates.join(format!("Chording-{version}.txt"))
}

fn read_notes(updates: &Path, version: &str) -> String {
    fs::read_to_string(notes_path(updates, version)).unwrap_or_default()
}

fn looks_like_apk(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).is_ok() && &magic == b"PK\x03\x04"
}

/// Parse `bytes 123-456/789`, returning the range start and the full length.
fn parse_content_range(value: &str) -> Option<(u64, Option<u64>)> {
    let range = value.trim().strip_prefix("bytes ")?;
    let (span, total) = range.split_once('/')?;
    let start = if span == "*" {
        None
    } else {
        span.split_once('-')?.0.parse().ok()
    };
    Some((start?, total.parse().ok()))
}

fn content_range_total(value: &str) -> Option<u64> {
    value.trim().rsplit_once('/')?.1.parse().ok()
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_048_576.0)
}

fn clean_notes(body: &str) -> String {
    let mut text = String::new();
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            continue;
        }
        let line = line.strip_prefix("# ").unwrap_or(line);
        let line = line.strip_prefix("- ").unwrap_or(line);
        let line = line.replace("**", "").replace('`', "");
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&line);
    }
    let text = text.trim().to_string();
    if text.chars().count() > 300 {
        let cut: String = text.chars().take(300).collect();
        // Prefer a clean cut at a paragraph rather than mid-sentence.
        let cut = cut.rsplit_once('\n').map_or(cut.as_str(), |(head, _)| head);
        format!("{cut}…")
    } else {
        text
    }
}

/// Numeric release comparison. A missing component counts as zero, so `1.2`
/// is older than `1.2.1`.
fn version_key(version: &str) -> Option<[u64; 3]> {
    let core = version
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?
        .trim();
    let mut parts = core.split('.');
    let mut key = [0u64; 3];
    for slot in &mut key {
        match parts.next() {
            Some(part) => *slot = part.parse().ok()?,
            None => break,
        }
    }
    Some(key)
}

pub(crate) fn is_newer(remote: &str, current: &str) -> bool {
    match (version_key(remote), version_key(current)) {
        (Some(remote), Some(current)) => remote > current,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use super::*;

    fn temp_root(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "chordai-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&root).expect("test update folder");
        root
    }

    fn events(receiver: Receiver<Event>) -> (Option<(String, PathBuf)>, bool) {
        let mut ready = None;
        let mut saw_progress = false;
        for event in receiver.try_iter() {
            match event {
                Event::Ready { version, path, .. } => ready = Some((version, path)),
                Event::Downloading { .. } | Event::Progress { .. } => saw_progress = true,
                Event::Failed(error) => panic!("update failed: {error}"),
            }
        }
        (ready, saw_progress)
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(is_newer("0.4.6", "0.4.5"));
        assert!(is_newer("v0.5.0", "0.4.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("0.4.5", "0.4.5"));
        assert!(!is_newer("0.4.4", "0.4.5"));
        // A suffix is not a newer numeric release.
        assert!(!is_newer("0.4.5-beta", "0.4.5"));
        assert!(!is_newer("not-a-version", "0.4.5"));
    }

    #[test]
    fn a_newer_release_downloads_and_reports_ready() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("test server");
        let address = listener.local_addr().expect("address");
        let apk = b"PK\x03\x04fake-apk-bytes".to_vec();
        let body = format!(
            r#"{{"tag_name":"v99.0.0","assets":[{{"name":"Chording.apk","browser_download_url":"http://{address}/Chording.apk"}}]}}"#
        );
        let server_apk = apk.clone();
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().expect("request");
                let mut request = [0u8; 2048];
                let read = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..read]);
                let payload = if request.starts_with("GET /latest.json") {
                    body.as_bytes()
                } else {
                    &server_apk[..]
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                )
                .expect("headers");
                stream.write_all(payload).expect("body");
            }
        });

        let root = temp_root("update");
        let (sender, receiver) = mpsc::channel();
        run_check(&format!("http://{address}/latest.json"), &root, &sender).expect("download");
        server.join().expect("server thread");

        let (ready, saw_progress) = events(receiver);
        let (version, path) = ready.expect("ready event");
        assert_eq!(version, "99.0.0");
        assert_eq!(fs::read(&path).expect("downloaded file"), apk);
        assert!(saw_progress, "the UI needs at least one progress event");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_cached_apk_is_reused_without_downloading_again() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("test server");
        let address = listener.local_addr().expect("address");
        let root = temp_root("update-cache");
        let apk = b"PK\x03\x04already-downloaded";
        let cached = final_path(&root, "99.0.0");
        fs::write(&cached, apk).expect("cached apk");
        let body = format!(
            r#"{{"tag_name":"v99.0.0","assets":[{{"name":"Chording.apk","browser_download_url":"http://{address}/Chording.apk"}}]}}"#
        );
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("request");
            let mut request = [0u8; 2048];
            let read = stream.read(&mut request).unwrap_or(0);
            let request = String::from_utf8_lossy(&request[..read]).to_string();
            seen.lock().expect("requests").push(request);
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .expect("release response");
        });

        let (sender, receiver) = mpsc::channel();
        run_check(&format!("http://{address}/latest.json"), &root, &sender).expect("check");
        server.join().expect("server thread");

        let (ready, _) = events(receiver);
        assert_eq!(ready.expect("cached ready").1, cached);
        let seen = requests.lock().expect("requests");
        assert_eq!(
            seen.len(),
            1,
            "only the release check should hit the network"
        );
        assert!(!seen[0].contains("Chording.apk"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_ready_event_records_the_cached_apk_size() {
        let root = temp_root("update-size");
        let path = final_path(&root, "99.0.0");
        let apk = b"PK\x03\x04twelve-bytes";
        fs::write(&path, apk).expect("cached apk");
        let (sender, receiver) = mpsc::channel();
        sender
            .send(Event::Ready {
                version: "99.0.0".to_string(),
                path: path.clone(),
                notes: String::new(),
            })
            .expect("ready event");

        let mut updater = Updater {
            rx: Some(receiver),
            ..Updater::default()
        };
        assert!(updater.poll());
        assert_eq!(updater.total(), Some(apk.len() as u64));
        assert_eq!(updater.received(), apk.len() as u64);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_cached_apk_is_ready_even_when_the_check_fails() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("test port");
        let address = listener.local_addr().expect("address");
        drop(listener);

        let root = temp_root("update-offline");
        let cached = final_path(&root, "99.0.0");
        fs::write(&cached, b"PK\x03\x04offline-ready").expect("cached apk");

        let (sender, receiver) = mpsc::channel();
        run_check(&format!("http://{address}/latest.json"), &root, &sender).expect("cached");

        let (ready, _) = events(receiver);
        let (version, path) = ready.expect("the cache still offers the update");
        assert_eq!(version, "99.0.0");
        assert_eq!(path, cached);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_failed_newer_download_falls_back_to_the_cached_apk() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("test server");
        let address = listener.local_addr().expect("address");
        let root = temp_root("update-fallback");
        let cached = final_path(&root, "98.0.0");
        fs::write(&cached, b"PK\x03\x04older-but-ready").expect("cached apk");
        let body = format!(
            r#"{{"tag_name":"v99.0.0","assets":[{{"name":"Chording.apk","browser_download_url":"http://{address}/Chording.apk"}}]}}"#
        );
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().expect("request");
                let mut request = [0u8; 2048];
                let read = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..read]);
                if request.starts_with("GET /latest.json") {
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                    .expect("release response");
                } else {
                    stream
                        .write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        )
                        .expect("missing apk response");
                }
            }
        });

        let (sender, receiver) = mpsc::channel();
        run_check(&format!("http://{address}/latest.json"), &root, &sender).expect("fallback");
        server.join().expect("server thread");

        let (ready, _) = events(receiver);
        let (version, path) = ready.expect("cached fallback");
        assert_eq!(version, "98.0.0");
        assert_eq!(path, cached);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_interrupted_download_resumes_from_the_partial() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("test server");
        let address = listener.local_addr().expect("address");
        let root = temp_root("update-resume");
        let apk = b"PK\x03\x04resumed-apk-body".to_vec();
        let already = 8;
        fs::write(partial_path(&root, "99.0.0"), &apk[..already]).expect("partial");
        let body = format!(
            r#"{{"tag_name":"v99.0.0","assets":[{{"name":"Chording.apk","browser_download_url":"http://{address}/Chording.apk"}}]}}"#
        );
        let server_apk = apk.clone();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().expect("request");
                let mut request = [0u8; 4096];
                let read = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..read]).to_string();
                seen.lock().expect("requests").push(request.clone());
                if request.starts_with("GET /latest.json") {
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                    .expect("release response");
                } else {
                    let rest = &server_apk[already..];
                    write!(
                        stream,
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {already}-{}/{}\r\nConnection: close\r\n\r\n",
                        rest.len(),
                        server_apk.len() - 1,
                        server_apk.len()
                    )
                    .expect("headers");
                    stream.write_all(rest).expect("body");
                }
            }
        });

        let (sender, receiver) = mpsc::channel();
        run_check(&format!("http://{address}/latest.json"), &root, &sender).expect("resume");
        server.join().expect("server thread");

        let (ready, _) = events(receiver);
        let (_, path) = ready.expect("ready event");
        assert_eq!(fs::read(&path).expect("apk"), apk);
        let requests = requests.lock().expect("requests");
        let apk_request = requests
            .iter()
            .find(|request| request.contains("/Chording.apk"))
            .expect("apk request");
        assert!(
            apk_request.contains("range: bytes=8-"),
            "expected a resuming range request, got:\n{apk_request}"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_release_parses_its_apk_asset() {
        let release: Release = serde_json::from_str(
            r#"{
                "tag_name": "v0.9.0",
                "body": "Notes",
                "assets": [
                    {"name": "notes.txt", "browser_download_url": "https://example.test/notes.txt"},
                    {"name": "Chording.apk", "browser_download_url": "https://example.test/Chording.apk"}
                ]
            }"#,
        )
        .expect("release JSON");
        assert_eq!(release.tag_name, "v0.9.0");
        assert_eq!(release.assets.len(), 2);
        assert_eq!(release.assets[1].name, "Chording.apk");
    }
}
