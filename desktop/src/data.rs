//! The server's data on disk: back it up, restore it, delete it.
//!
//! The file is the one the Android app writes (`ServerData.kt`), so a server
//! moves between the phone and the computer. The database is only ever copied
//! by rugen-server's own `--backup`: recent writes live in a side file, and a
//! plain copy of `rugen.db` would lose them.

use crate::settings::{read_properties, write_properties};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use zip::write::SimpleFileOptions;

const FORMAT: u32 = 1;
const ABOUT: &str = "backup.properties";
const DATABASE: &str = "rugen.db";
const SIGNING_KEY: &str = "signing.key";
const SMALL_FILE: u64 = 64 * 1024;

/// What a backup says about itself; `color` and `rules` are missing in old ones.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Info {
    pub name: String,
    pub motd: String,
    pub color: Option<String>,
    pub rules: Option<String>,
    pub created_ms: u64,
}

#[derive(Debug, PartialEq)]
pub enum Problem {
    Empty,
    NotABackup,
    Damaged(String),
    Newer,
    NoSpace,
    Other(String),
}

impl Problem {
    /// Its explanation in the app's words.
    pub fn text(&self) -> &'static str {
        match self {
            Problem::Empty => "problem_empty",
            Problem::NotABackup => "problem_not_a_backup",
            Problem::Damaged(_) => "problem_damaged",
            Problem::Newer => "problem_newer",
            Problem::NoSpace => "problem_no_space",
            Problem::Other(_) => "problem_other",
        }
    }
}

impl From<io::Error> for Problem {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Problem::NoSpace,
            _ => Problem::Other(e.to_string()),
        }
    }
}

type Done<T> = Result<T, Problem>;

pub struct ServerData {
    server: PathBuf,
    dir: PathBuf,
    // next to `dir`, so that swapping them is a rename
    staged: PathBuf,
    replaced: PathBuf,
    work: PathBuf,
}

fn remove(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

impl ServerData {
    pub fn new(server: &Path, dir: &Path) -> ServerData {
        let beside = |end: &str| {
            let mut s = dir.as_os_str().to_os_string();
            s.push(end);
            PathBuf::from(s)
        };
        ServerData {
            server: server.into(),
            dir: dir.into(),
            staged: beside(".new"),
            replaced: beside(".old"),
            work: beside(".work"),
        }
    }

    pub fn exists(&self) -> bool {
        self.dir.join(DATABASE).is_file()
    }

    /// Finishes a restore that was interrupted between its two renames, and
    /// drops one never confirmed.
    pub fn recover(&self) -> io::Result<()> {
        self.discard()?;
        remove(&self.work)?;
        if !self.dir.exists() && self.replaced.exists() {
            fs::rename(&self.replaced, &self.dir)?;
        }
        remove(&self.replaced)
    }

    fn in_work<T>(&self, action: impl FnOnce() -> Done<T>) -> Done<T> {
        remove(&self.work)?;
        fs::create_dir_all(&self.work)?;
        let done = action();
        let _ = remove(&self.work);
        done
    }

    /// Works while the server runs. `to` appears only when it is whole.
    pub fn backup(&self, info: &Info, to: &Path) -> Done<()> {
        self.in_work(|| {
            let key = self.dir.join(SIGNING_KEY);
            if !self.exists() || !key.is_file() {
                return Err(Problem::Empty);
            }
            let copy = self.work.join(DATABASE);
            self.copy_database(&self.dir, &copy)?;
            let mut about = BTreeMap::from([
                ("format".to_string(), FORMAT.to_string()),
                ("name".into(), info.name.clone()),
                ("motd".into(), info.motd.clone()),
                ("created".into(), info.created_ms.to_string()),
            ]);
            about.extend(info.color.clone().map(|c| ("color".into(), c)));
            about.extend(info.rules.clone().map(|r| ("rules".into(), r)));
            let part = to.with_extension("part");
            let write = || -> Done<()> {
                let bad = |e: zip::result::ZipError| Problem::from(io::Error::from(e));
                let mut zip = zip::ZipWriter::new(File::create(&part)?);
                let how = SimpleFileOptions::default().large_file(true);
                zip.start_file(ABOUT, SimpleFileOptions::default()).map_err(bad)?;
                zip.write_all(write_properties(&about).as_bytes())?;
                for (name, file) in [(DATABASE, &copy), (SIGNING_KEY, &key)] {
                    zip.start_file(name, how).map_err(bad)?;
                    io::copy(&mut File::open(file)?, &mut zip)?;
                }
                zip.finish().map_err(bad)?.sync_all()?;
                fs::rename(&part, to)?;
                Ok(())
            };
            let done = write();
            if done.is_err() {
                let _ = fs::remove_file(&part);
            }
            done
        })
    }

    /// Unpacks and checks a backup beside the current data, which stays.
    pub fn stage(&self, from: &Path) -> Done<Info> {
        let done = self.in_work(|| {
            remove(&self.staged)?;
            let unpacked = self.work.join("unpacked");
            fs::create_dir_all(&unpacked)?;
            unpack(File::open(from)?, &unpacked)?;
            let info = about(&unpacked.join(ABOUT))?;
            let (database, key) = (unpacked.join(DATABASE), unpacked.join(SIGNING_KEY));
            if !database.is_file() || !key.is_file() {
                return Err(Problem::NotABackup);
            }
            let text = fs::read_to_string(&key).unwrap_or_default();
            let text = text.trim();
            if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(Problem::Damaged(SIGNING_KEY.into()));
            }
            let version = schema(&database)?;
            if version < 1 {
                return Err(Problem::Damaged(DATABASE.into()));
            }
            // the server opens a database newer than itself without a word
            let fresh = self.work.join("fresh");
            fs::create_dir_all(&fresh)?;
            let empty = self.work.join("fresh.db");
            self.copy_database(&fresh, &empty)?;
            if version > schema(&empty)? {
                return Err(Problem::Newer);
            }
            fs::create_dir_all(&self.staged)?;
            // reads every page, so a broken database is found here
            self.copy_database(&unpacked, &self.staged.join(DATABASE)).map_err(|e| match e {
                Problem::Other(why) => Problem::Damaged(why),
                other => other,
            })?;
            write_private(&self.staged.join(SIGNING_KEY), text.as_bytes())?;
            Ok(info)
        });
        if done.is_err() {
            let _ = self.discard();
        }
        done
    }

    /// Puts the staged backup in place of the current data. The server must
    /// be stopped.
    pub fn install(&self) -> Done<()> {
        if !self.staged.join(DATABASE).is_file() {
            return Err(Problem::Other("nothing staged".into()));
        }
        remove(&self.replaced)?;
        if self.dir.exists() {
            fs::rename(&self.dir, &self.replaced)?;
        }
        if let Err(e) = fs::rename(&self.staged, &self.dir) {
            let _ = fs::rename(&self.replaced, &self.dir);
            return Err(e.into());
        }
        remove(&self.replaced)?;
        Ok(())
    }

    pub fn discard(&self) -> io::Result<()> {
        remove(&self.staged)
    }

    /// Deletes accounts, ranking, history and identity for good. The server
    /// must be stopped.
    pub fn delete(&self) -> Done<()> {
        self.discard()?;
        remove(&self.replaced)?;
        remove(&self.dir)?;
        Ok(())
    }

    /// A temporary password for the account `name`, whose devices are logged
    /// out; `None`: nobody has that name. The server may be running.
    pub fn reset_password(&self, name: &str) -> Done<Option<String>> {
        if !username(name) {
            return Ok(None);
        }
        let done = crate::host::command(&self.server)
            .args(["--reset-password", name])
            .current_dir(&self.dir)
            .env("RUGEN_DATA", &self.dir)
            .env("RUST_LOG", "error")
            .output()?;
        if let Some(temp) = temporary(&String::from_utf8_lossy(&done.stdout)) {
            return Ok(Some(temp));
        }
        let said = String::from_utf8_lossy(&done.stderr).trim().to_string();
        if said.contains("no account named") { Ok(None) } else { Err(Problem::Other(said)) }
    }

    /// Takes the picture off the card of `name`; `None`: nobody has that
    /// name, `false`: there was no picture. The server may be running.
    pub fn remove_image(&self, name: &str) -> Done<Option<bool>> {
        if !username(name) {
            return Ok(None);
        }
        let done = crate::host::command(&self.server)
            .args(["--remove-image", name])
            .current_dir(&self.dir)
            .env("RUGEN_DATA", &self.dir)
            .env("RUST_LOG", "error")
            .output()?;
        let said = String::from_utf8_lossy(&done.stdout);
        if done.status.success() {
            return Ok(Some(said.contains("picture removed")));
        }
        let said = String::from_utf8_lossy(&done.stderr).trim().to_string();
        if said.contains("no account named") { Ok(None) } else { Err(Problem::Other(said)) }
    }

    /// A whole, consistent copy of the database in `from`, made by the server.
    fn copy_database(&self, from: &Path, to: &Path) -> Done<()> {
        let log = self.work.join("backup.log");
        let mut p = crate::host::command(&self.server)
            .arg("--backup")
            .arg(to)
            .current_dir(&self.work)
            .env("RUGEN_DATA", from)
            .stdout(Stdio::null())
            .stderr(File::create(&log)?)
            .spawn()?;
        let until = Instant::now() + Duration::from_secs(300);
        let fine = loop {
            match p.try_wait()? {
                Some(s) => break s.success(),
                None if Instant::now() > until => {
                    let _ = p.kill();
                    let _ = p.wait();
                    return Err(Problem::Other("timeout".into()));
                }
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        if !fine || schema(to)? < 1 {
            let said = fs::read_to_string(&log).unwrap_or_default();
            return Err(Problem::Other(said.trim().to_string()));
        }
        Ok(())
    }
}

fn username(name: &str) -> bool {
    let known = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    !name.is_empty() && !name.starts_with('-') && name.len() <= 64 && name.chars().all(known)
}

/// The password in what `--reset-password` prints.
fn temporary(said: &str) -> Option<String> {
    let temp = said.lines().find_map(|l| l.trim().strip_prefix("temporary password: "))?.trim();
    (!temp.is_empty()).then(|| temp.into())
}

/// The server's identity: for this user only.
fn write_private(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut how = fs::OpenOptions::new();
    how.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
    how.open(file)?.write_all(bytes)
}

fn unpack(from: impl Read + Seek, into: &Path) -> Done<()> {
    let mut zip = zip::ZipArchive::new(from).map_err(|_| Problem::NotABackup)?;
    // only these names, so an entry can never point outside
    for name in [ABOUT, DATABASE, SIGNING_KEY] {
        let mut entry = match zip.by_name(name) {
            Ok(e) => e,
            Err(zip::result::ZipError::FileNotFound) => return Err(Problem::NotABackup),
            Err(e) => return Err(Problem::Damaged(e.to_string())),
        };
        let mut out = File::create(into.join(name))?;
        let limit = if name == DATABASE { u64::MAX } else { SMALL_FILE };
        let mut buf = vec![0; 1 << 16];
        let mut size = 0;
        loop {
            // a cut download or a wrong checksum
            let n = entry.read(&mut buf).map_err(|e| Problem::Damaged(e.to_string()))?;
            if n == 0 {
                break;
            }
            size += n as u64;
            if size > limit {
                return Err(Problem::NotABackup);
            }
            out.write_all(&buf[..n])?;
        }
    }
    Ok(())
}

fn about(file: &Path) -> Done<Info> {
    let text = fs::read(file)?;
    // java writes it in ASCII
    let map = read_properties(&String::from_utf8_lossy(&text))
        .ok_or_else(|| Problem::Damaged(ABOUT.into()))?;
    let format: u32 = map.get("format").and_then(|f| f.parse().ok()).ok_or(Problem::NotABackup)?;
    if format > FORMAT {
        return Err(Problem::Newer);
    }
    let get = |k: &str| map.get(k).cloned();
    Ok(Info {
        name: get("name").unwrap_or_default(),
        motd: get("motd").unwrap_or_default(),
        color: get("color"),
        rules: get("rules"),
        created_ms: get("created").and_then(|c| c.parse().ok()).unwrap_or(0),
    })
}

/// SQLite's `user_version`, from the file header; 0 when it is no database.
fn schema(database: &Path) -> io::Result<u32> {
    let mut head = Vec::new();
    match File::open(database) {
        Ok(f) => f.take(64).read_to_end(&mut head)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    if head.len() < 64 || !head.starts_with(b"SQLite format 3\0") {
        return Ok(0);
    }
    Ok(u32::from_be_bytes([head[60], head[61], head[62], head[63]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_password_is_read_from_what_the_server_says() {
        let said = "password of Axel (account 7) reset; every device was logged out\ntemporary password: c8atgafn9gkb\ngive it";
        assert_eq!(temporary(said).as_deref(), Some("c8atgafn9gkb"));
        assert_eq!(temporary("no account named X"), None);
        assert!(username("Axel_99") && username("a-b"));
        assert!(["", "--yes", "a b", "é"].iter().all(|n| !username(n)));
    }
}
