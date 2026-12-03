//! Launch-time update check and background APK download.
//!
//! The check is deliberately small: read the latest GitHub release, compare its
//! tag with this build, and download the APK next to the library. The installer
//! is only opened when the user taps Install; Android still shows its own
//! confirmation. Nothing is installed silently.

use std::fs::{self, File};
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
    Failed(String),
}

impl Status {
    fn is_visible(&self) -> bool {
        matches!(self, Self::Downloading { .. } | Self::Ready { .. })
    }
}

pub(crate) enum Event {
    Downloading { version: String, total: Option<u64> },
    Progress { received: u64, total: Option<u64> },
    Ready { version: String, path: PathBuf },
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
    notice: Option<String>,
    dismissed: bool,
}

impl Default for Updater {
    fn default() -> Self {
        Self {
            status: Status::Idle,
            rx: None,
            apk: None,
            prepare: None,
            version: None,
            notice: None,
            dismissed: false,
        }
    }
}

impl Updater {
    /// Start the launch check. `updates` is an app-private directory.
    pub fn check(updates: PathBuf) -> Self {
        let mut updater = Self {
            status: Status::Checking,
            ..Self::default()
        };
        updater.spawn(updates);
        updater
    }

    fn spawn(&mut self, updates: PathBuf) {
        let (sender, receiver) = mpsc::channel();
        self.rx = Some(receiver);
        std::thread::spawn(move || {
            if let Err(error) = run_check(&endpoint(), &updates, &sender) {
                let _ = sender.send(Event::Failed(error));
            }
        });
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
                        Event::Downloading { version, total } => {
                            self.version = Some(version.clone());
                            self.status = Status::Downloading {
                                version,
                                received: 0,
                                total,
                            };
                        }
                        Event::Progress { received, total } => {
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
                        Event::Ready { version, path } => {
                            self.prepare = Some(path.clone());
                            self.apk = Some(path);
                            self.version = Some(version.clone());
                            self.status = Status::Ready { version };
                            self.dismissed = false;
                            self.notice = None;
                        }
                        Event::Failed(error) => {
                            log::warn!("update check failed: {error}");
                            self.status = Status::Failed(error);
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

    /// The APK that just finished downloading, if the installer should stage
    /// it. Returns it only once.
    pub fn take_prepare_request(&mut self) -> Option<PathBuf> {
        self.prepare.take()
    }

    pub fn should_show(&self) -> bool {
        !self.dismissed && self.status.is_visible()
    }

    pub fn dismiss(&mut self) {
        self.dismissed = true;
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
    pub(crate) fn preview_ready(version: &str, path: PathBuf) -> Self {
        Self {
            status: Status::Ready {
                version: version.to_string(),
            },
            apk: Some(path),
            version: Some(version.to_string()),
            ..Self::default()
        }
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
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
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|error| format!("could not create the update client: {error}"))?;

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
    let release: Release = response
        .json()
        .map_err(|error| format!("could not read the release: {error}"))?;
    let version = release.tag_name.trim().trim_start_matches(['v', 'V']);
    if !is_newer(version, CURRENT_VERSION) {
        log::info!("Chording {CURRENT_VERSION} is up to date");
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
    // A stale partial download from a killed process is useless.
    if let Ok(entries) = fs::read_dir(updates) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().ends_with(".part") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    let mut response = client
        .get(&asset.browser_download_url)
        .send()
        .map_err(|error| format!("could not download the update: {error}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "update download returned HTTP {}",
            response.status()
        ));
    }
    let total = response.content_length();
    let _ = events.send(Event::Downloading {
        version: version.to_string(),
        total,
    });

    let final_path = updates.join(format!("Chording-{version}.apk"));
    let partial = updates.join(format!(".Chording-{version}.apk.part"));
    let mut file =
        File::create(&partial).map_err(|error| format!("could not save the update: {error}"))?;
    let mut buffer = [0u8; 64 * 1024];
    let mut received = 0u64;
    let mut last_report = Instant::now();
    loop {
        let read = response
            .read(&mut buffer)
            .map_err(|error| format!("update download interrupted: {error}"))?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .map_err(|error| format!("could not write the update: {error}"))?;
        received += read as u64;
        if last_report.elapsed() >= Duration::from_millis(180) {
            let _ = events.send(Event::Progress { received, total });
            last_report = Instant::now();
        }
    }
    file.flush()
        .map_err(|error| format!("could not finish the update: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("could not finish the update: {error}"))?;
    drop(file);
    if received == 0 {
        let _ = fs::remove_file(&partial);
        return Err("the update download was empty".to_string());
    }
    fs::rename(&partial, &final_path)
        .map_err(|error| format!("could not store the update: {error}"))?;

    // Older downloaded versions are no longer useful.
    if let Ok(entries) = fs::read_dir(updates) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path != final_path && path.extension().is_some_and(|extension| extension == "apk") {
                let _ = fs::remove_file(path);
            }
        }
    }

    let _ = events.send(Event::Ready {
        version: version.to_string(),
        path: final_path,
    });
    Ok(())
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

    use super::*;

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
        let apk = b"fake-apk-bytes".to_vec();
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

        let root = std::env::temp_dir().join(format!(
            "chordai-update-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        let (sender, receiver) = mpsc::channel();
        run_check(&format!("http://{address}/latest.json"), &root, &sender).expect("download");
        server.join().expect("server thread");

        let mut ready = None;
        let mut saw_progress = false;
        for event in receiver.try_iter() {
            match event {
                Event::Ready { version, path } => ready = Some((version, path)),
                Event::Downloading { .. } | Event::Progress { .. } => saw_progress = true,
                Event::Failed(error) => panic!("update failed: {error}"),
            }
        }
        let (version, path) = ready.expect("ready event");
        assert_eq!(version, "99.0.0");
        assert_eq!(fs::read(&path).expect("downloaded file"), apk);
        assert!(saw_progress, "the UI needs at least one progress event");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_release_parses_its_apk_asset() {
        let release: Release = serde_json::from_str(
            r#"{
                "tag_name": "v0.9.0",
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
