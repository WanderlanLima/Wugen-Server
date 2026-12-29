//! The program that ships brings itself up to date, on the system it is for.

use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const EXE: &str = std::env::consts::EXE_SUFFIX;
const FILE: &str = match (cfg!(windows), cfg!(target_pointer_width = "64")) {
    (true, true) => "Wugen-Server-Windows.zip",
    (true, false) => "Wugen-Server-Windows-32bits.zip",
    (false, true) => "Wugen-Server-Linux.tar.gz",
    (false, false) => "Wugen-Server-Linux-32bits.tar.gz",
};

fn pack(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut out));
        for (name, bytes) in files {
            zip.start_file(format!("Wugen-Server/{name}"), zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }
    #[cfg(unix)]
    {
        let gz = flate2::write::GzEncoder::new(&mut out, flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        for (name, bytes) in files {
            let mut h = tar::Header::new_gnu();
            h.set_size(bytes.len() as u64);
            h.set_mode(0o755);
            tar.append_data(&mut h, format!("Wugen-Server/{name}"), &bytes[..]).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
    }
    out
}

/// Serves `/desktop.txt` and the archive on a port of its own.
fn release(text: String, archive: Vec<u8>) -> String {
    let at = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", at.local_addr().unwrap());
    std::thread::spawn(move || {
        for s in at.incoming() {
            let mut s = s.unwrap();
            let (mut asked, mut buf) = (Vec::new(), [0; 1024]);
            while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
                match s.read(&mut buf) {
                    Ok(n) if n > 0 => asked.extend(&buf[..n]),
                    _ => break,
                }
            }
            let body = if asked.starts_with(b"GET /desktop.txt ") { text.as_bytes() } else { &archive[..] };
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(head.as_bytes()).and_then(|()| s.write_all(body));
        }
    });
    base
}

fn update(dir: &Path, home: &Path, base: &str) -> bool {
    Command::new(dir.join(format!("wugen-server{EXE}")))
        .arg("--update")
        .env("WUGEN_SERVER_HOME", home)
        .env("WUGEN_SERVER_UPDATES", base)
        .env("WUGEN_SERVER_VERSION", "0.0.1")
        .env("NO_PROXY", "127.0.0.1")
        .status()
        .unwrap()
        .success()
}

#[test]
fn the_program_takes_a_newer_version() {
    let root: PathBuf = std::env::temp_dir().join(format!("wugen-self-{}", std::process::id()));
    let (dir, home) = (root.join("Wugen-Server"), root.join("home"));
    fs::create_dir_all(&dir).unwrap();
    let me = fs::read(env!("CARGO_BIN_EXE_wugen-server")).unwrap();
    let (main, server, tunnel) =
        (format!("wugen-server{EXE}"), format!("rugen-server{EXE}"), format!("cloudflared{EXE}"));
    fs::copy(env!("CARGO_BIN_EXE_wugen-server"), dir.join(&main)).unwrap();
    fs::write(dir.join(&server), "old").unwrap();
    fs::write(dir.join(&tunnel), "old").unwrap();
    let archive = pack(&[
        (server.clone(), b"new".to_vec()),
        (main, me),
        (tunnel, b"new".to_vec()),
        ("licenses/A".into(), b"new".to_vec()),
    ]);
    let sum: String = Sha256::digest(&archive).iter().map(|b| format!("{b:02x}")).collect();
    let text = |sum: &str| format!("version {}\n{sum} {} {FILE}\n", env!("CARGO_PKG_VERSION"), archive.len());
    let read = |n: &str| fs::read_to_string(dir.join(n)).unwrap_or_default();

    // not the file that was announced: nothing changes
    assert!(!update(&dir, &home, &release(text(&"0".repeat(64)), archive.clone())));
    assert_eq!(read(&server), "old");
    assert!(!dir.join(".update").exists());

    assert!(update(&dir, &home, &release(text(&sum), archive.clone())));
    assert_eq!((read(&server), read("licenses/A")), ("new".into(), "new".into()));
    // the new program outlives the old one and clears up after it
    let end = Instant::now() + Duration::from_secs(30);
    let left = || fs::read_dir(&dir).unwrap().flatten().any(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        name.ends_with(".old") || name == ".update"
    });
    while left() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(!left(), "the old files stayed");
    let _ = fs::remove_dir_all(root);
}
