use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use chordai_core::library::Library;
use chordai_core::theory::{Analysis, ChordSegment};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "chordai-library-{}-{unique}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn reopen_keeps_imports() {
    let dir = TempDir::new("reopen");
    let root = dir.path().join("library");
    let source = dir.path().join("song.mp3");
    std::fs::write(&source, b"audio bytes").unwrap();

    let id = {
        let mut library = Library::open(&root).unwrap();
        let id = library.add("Song", &source, "local").unwrap();
        library.save().unwrap();
        id
    };

    let library = Library::open(&root).unwrap();
    let entry = library
        .entries()
        .iter()
        .find(|entry| entry.id == id)
        .expect("entry survives reopen");
    assert_eq!(entry.title, "Song");
    assert!(root.join(&entry.audio_file).is_file());
}

#[test]
fn unicode_title_roundtrip() {
    let dir = TempDir::new("unicode");
    let root = dir.path().join("library");
    let source = dir.path().join("track.mp3");
    std::fs::write(&source, b"audio").unwrap();

    {
        let mut library = Library::open(&root).unwrap();
        library.add("東京 — ライブ", &source, "url").unwrap();
    }

    let library = Library::open(&root).unwrap();
    assert!(
        library
            .entries()
            .iter()
            .any(|entry| entry.title == "東京 — ライブ")
    );
}

#[test]
fn duplicate_import_and_delete() {
    let dir = TempDir::new("duplicate");
    let root = dir.path().join("library");
    let source = dir.path().join("song.mp3");
    std::fs::write(&source, b"audio").unwrap();

    let mut library = Library::open(&root).unwrap();
    let first = library.add("Same", &source, "local").unwrap();
    let second = library.add("Same", &source, "local").unwrap();
    assert_ne!(first, second);

    let analysis = Analysis {
        segments: vec![ChordSegment {
            start: 0.0,
            end: 2.0,
            chord: "C".into(),
            confidence: 1.0,
        }],
        key: Some("C".into()),
        bpm: Some(120.0),
        duration: 2.0,
    };
    library.set_analysis(&first, &analysis).unwrap();

    let first_entry = library.entry(&first).unwrap().clone();
    let second_entry = library.entry(&second).unwrap().clone();
    let first_analysis = first_entry.analysis_file.clone().unwrap();
    assert!(root.join(&first_analysis).is_file());

    library.remove(&first).unwrap();
    assert!(!root.join(&first_entry.audio_file).exists());
    assert!(!root.join(&first_analysis).exists());
    assert!(root.join(&second_entry.audio_file).is_file());
    assert!(library.entry(&first).is_none());
    assert!(library.entry(&second).is_some());

    // Persisted state agrees with the in-memory state.
    drop(library);
    let reopened = Library::open(&root).unwrap();
    assert!(reopened.entry(&first).is_none());
    assert!(reopened.entry(&second).is_some());
}

#[test]
fn inbox_scan_imports_once() {
    let dir = TempDir::new("inbox");
    let root = dir.path().join("library");
    let inbox = dir.path().join("inbox");
    std::fs::create_dir_all(&inbox).unwrap();
    std::fs::write(inbox.join("Track One.mp3"), b"audio").unwrap();

    let mut library = Library::open(&root).unwrap();
    assert_eq!(library.scan_inbox(&inbox).unwrap(), 1);
    assert_eq!(library.scan_inbox(&inbox).unwrap(), 0);
    assert_eq!(library.entries().len(), 1);
    assert!(library.entries()[0].title.contains("Track One"));
}
