use std::path::PathBuf;

use chordai_core::source::{UrlKind, classify_url, copy_local, download, download_with_progress};

fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("chordai-source-{}-{name}", std::process::id()))
}

#[test]
fn classifies_supported_url_kinds() {
    assert_eq!(
        classify_url("https://example.com/song.mp3"),
        UrlKind::Direct
    );
    assert_eq!(
        classify_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
        UrlKind::YouTube
    );
    assert_eq!(
        classify_url("https://youtu.be/dQw4w9WgXcQ"),
        UrlKind::YouTube
    );
    assert_eq!(
        classify_url("https://soundcloud.com/artist/track"),
        UrlKind::SoundCloud
    );
    assert_eq!(
        classify_url("ftp://example.com/song.mp3"),
        UrlKind::Unsupported
    );
    assert_eq!(classify_url("not a url"), UrlKind::Unsupported);
}

#[test]
fn corrupt_and_bad_url_are_errors() {
    assert!(download("not a url", &temp_path("bad.mp3")).is_err());
    assert!(copy_local(&temp_path("missing.mp3"), &temp_path("copy.mp3")).is_err());
}

#[test]
fn downloads_direct_url() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = server.server_addr().to_ip().unwrap();
    let body = b"audio-bytes".to_vec();
    let expected = body.clone();
    let handle = std::thread::spawn(move || {
        let request = server.recv().unwrap();
        request
            .respond(tiny_http::Response::from_data(body))
            .unwrap();
    });

    let dest = temp_path("downloaded.mp3");
    download(&format!("http://{address}/song.mp3"), &dest).unwrap();
    handle.join().unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), expected);
    std::fs::remove_file(dest).unwrap();
}

#[test]
fn reports_download_progress() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = server.server_addr().to_ip().unwrap();
    let body = b"audio-bytes".to_vec();
    let expected = body.clone();
    let handle = std::thread::spawn(move || {
        let request = server.recv().unwrap();
        request
            .respond(tiny_http::Response::from_data(body))
            .unwrap();
    });

    let dest = temp_path("progress.mp3");
    let mut updates = Vec::new();
    download_with_progress(
        &format!("http://{address}/song.mp3"),
        &dest,
        |received, total| updates.push((received, total)),
    )
    .unwrap();
    handle.join().unwrap();
    assert_eq!(
        updates.last(),
        Some(&(expected.len() as u64, Some(expected.len() as u64)))
    );
    std::fs::remove_file(dest).unwrap();
}

#[test]
fn copies_local_file() {
    let from = temp_path("from.bin");
    let to = temp_path("nested/into.bin");
    std::fs::write(&from, b"hello").unwrap();
    copy_local(&from, &to).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"hello");
    std::fs::remove_file(from).unwrap();
    std::fs::remove_file(to).unwrap();
}

#[test]
fn interrupted_download_leaves_no_partial_file() {
    use std::io::{Read as _, Write as _};

    // Raw socket: declare a longer body than we send, then close. This proves a
    // mid-stream failure is cleaned up without waiting for the client timeout.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 1024];
        let _ = stream.read(&mut buffer);
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nshort");
    });

    let dest = temp_path("interrupted.mp3");
    let result = download(&format!("http://{address}/song.mp3"), &dest);
    handle.join().unwrap();
    assert!(result.is_err());
    assert!(!dest.exists());
    let part = dest.with_file_name(format!(
        "{}.part",
        dest.file_name().unwrap().to_string_lossy()
    ));
    assert!(!part.exists());
}
