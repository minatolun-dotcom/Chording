//! A JSON-backed library of imported tracks and their analyses.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::source;
use crate::theory::Analysis;

const INDEX_FILE: &str = "library.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryEntry {
    pub id: String,
    pub title: String,
    /// Path relative to the library root, e.g. `audio/<id>.mp3`.
    pub audio_file: String,
    /// Path relative to the library root, e.g. `analyses/<id>.json`.
    pub analysis_file: Option<String>,
    pub origin: String,
    pub created: u64,
}

#[derive(Debug)]
pub enum LibraryError {
    Io(std::io::Error),
    Json(serde_json::Error),
    Message(String),
}

impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LibraryError::Io(err) => write!(f, "{err}"),
            LibraryError::Json(err) => write!(f, "{err}"),
            LibraryError::Message(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for LibraryError {}

impl From<std::io::Error> for LibraryError {
    fn from(err: std::io::Error) -> Self {
        LibraryError::Io(err)
    }
}

impl From<serde_json::Error> for LibraryError {
    fn from(err: serde_json::Error) -> Self {
        LibraryError::Json(err)
    }
}

#[derive(Debug)]
pub struct Library {
    root: PathBuf,
    entries: Vec<LibraryEntry>,
    /// Set when an unreadable `library.json` was moved aside during `open`.
    recovered_from: Option<PathBuf>,
}

fn write_atomic(path: &Path, data: &[u8]) -> Result<(), LibraryError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "index".to_string());
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let temporary = path.with_file_name(format!("{file_name}.{stamp}.tmp"));
    std::fs::write(&temporary, data)?;
    std::fs::rename(&temporary, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })?;
    Ok(())
}

/// Recover the user-visible title from an inbox file stem.
///
/// The Android picker stores files as `<display name>__<uuid>`, so strip the
/// UUID suffix when it is present.
pub fn title_from_inbox_stem(stem: &str) -> String {
    if let Some((base, suffix)) = stem.rsplit_once("__")
        && !base.trim().is_empty()
        && Uuid::parse_str(suffix).is_ok()
    {
        return base.to_string();
    }
    stem.to_string()
}

impl Library {
    pub fn open(root: &Path) -> Result<Self, LibraryError> {
        std::fs::create_dir_all(root.join("audio"))?;
        std::fs::create_dir_all(root.join("analyses"))?;
        let index = root.join(INDEX_FILE);
        let mut recovered_from = None;
        let entries = if index.is_file() {
            let text = std::fs::read_to_string(&index)?;
            match serde_json::from_str::<Vec<LibraryEntry>>(&text) {
                Ok(entries) => entries,
                Err(_) => {
                    // Keep the unreadable index for forensics and start clean rather
                    // than leaving the app without a library forever.
                    let stamp = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|duration| duration.as_secs())
                        .unwrap_or(0);
                    let backup = root.join(format!("{INDEX_FILE}.corrupt-{stamp}"));
                    let _ = std::fs::rename(&index, &backup);
                    recovered_from = Some(backup);
                    Vec::new()
                }
            }
        } else {
            Vec::new()
        };
        Ok(Self {
            root: root.to_path_buf(),
            entries,
            recovered_from,
        })
    }

    /// The bad index that was moved aside, if this library was recovered.
    pub fn recovered_from(&self) -> Option<&Path> {
        self.recovered_from.as_deref()
    }

    pub fn entries(&self) -> &[LibraryEntry] {
        &self.entries
    }

    pub fn entry(&self, id: &str) -> Option<&LibraryEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn index_path(&self) -> PathBuf {
        self.root.join(INDEX_FILE)
    }

    /// Copy `source_path` into the library and record it. Returns the new id.
    pub fn add(
        &mut self,
        title: &str,
        source_path: &Path,
        origin: &str,
    ) -> Result<String, LibraryError> {
        let id = Uuid::new_v4().to_string();
        let extension = source_path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("bin")
            .to_ascii_lowercase();
        let audio_file = format!("audio/{id}.{extension}");
        source::copy_local(source_path, &self.root.join(&audio_file))
            .map_err(|err| LibraryError::Message(err.to_string()))?;

        let created = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        self.entries.push(LibraryEntry {
            id: id.clone(),
            title: title.to_string(),
            audio_file: audio_file.clone(),
            analysis_file: None,
            origin: origin.to_string(),
            created,
        });
        if let Err(err) = self.save() {
            self.entries.pop();
            let _ = remove_if_present(&self.root.join(&audio_file));
            return Err(err);
        }
        Ok(id)
    }

    pub fn set_analysis(&mut self, id: &str, analysis: &Analysis) -> Result<(), LibraryError> {
        let position = self
            .entries
            .iter()
            .position(|entry| entry.id == id)
            .ok_or_else(|| LibraryError::Message(format!("no library entry with id {id}")))?;
        let analysis_file = format!("analyses/{id}.json");
        let json = serde_json::to_vec_pretty(analysis)?;
        write_atomic(&self.root.join(&analysis_file), &json)?;
        self.entries[position].analysis_file = Some(analysis_file);
        self.save()
    }

    pub fn remove(&mut self, id: &str) -> Result<(), LibraryError> {
        let Some(position) = self.entries.iter().position(|entry| entry.id == id) else {
            return Err(LibraryError::Message(format!(
                "no library entry with id {id}"
            )));
        };
        let entry = self.entries.remove(position);
        // Persist the removal first: a crash afterwards leaves orphan files, which
        // is recoverable, instead of an index pointing at deleted files.
        if let Err(err) = self.save() {
            self.entries.insert(position, entry);
            return Err(err);
        }
        remove_if_present(&self.root.join(&entry.audio_file))?;
        if let Some(analysis_file) = &entry.analysis_file {
            remove_if_present(&self.root.join(analysis_file))?;
        }
        let stems_dir = self.root.join("stems").join(&entry.id);
        if stems_dir.is_dir() {
            std::fs::remove_dir_all(&stems_dir)?;
        }
        Ok(())
    }

    /// Import every regular file currently in `inbox`, moving it out afterwards.
    ///
    /// Temporary files (`.part`) and hidden files are ignored so an in-progress
    /// picker copy or download is never imported half-written.
    pub fn scan_inbox(&mut self, inbox: &Path) -> Result<usize, LibraryError> {
        if !inbox.is_dir() {
            return Ok(0);
        }
        let mut imported = 0;
        for entry in std::fs::read_dir(inbox)? {
            let path = entry?.path();
            if !path.is_file() {
                continue;
            }
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            if name.starts_with('.') || name.ends_with(".part") {
                continue;
            }
            let title = path
                .file_stem()
                .map(|stem| title_from_inbox_stem(&stem.to_string_lossy()))
                .unwrap_or_else(|| "Untitled".to_string());
            self.add(&title, &path, "inbox")?;
            std::fs::remove_file(&path)?;
            imported += 1;
        }
        Ok(imported)
    }

    pub fn save(&self) -> Result<(), LibraryError> {
        let json = serde_json::to_vec_pretty(&self.entries)?;
        write_atomic(&self.index_path(), &json)
    }
}

fn remove_if_present(path: &Path) -> Result<(), LibraryError> {
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}
