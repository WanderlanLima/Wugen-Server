//! The program brings itself up to date: it reads which version the release
//! has (`desktop.txt`), fetches the file for this system, checks it, and puts
//! it in its own place once no server runs. The accounts live elsewhere.

use crate::host::{Shared, command};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const RELEASE: &str = "https://github.com/WanderlanLima/Wugen-Server/releases/download/desktop";

/// The file of this system in the release.
const FILE: &str = match (cfg!(windows), cfg!(target_pointer_width = "64")) {
    (true, true) => "Wugen-Server-Windows.zip",
    (true, false) => "Wugen-Server-Windows-32bits.zip",
    (false, true) => "Wugen-Server-Linux.tar.gz",
    (false, false) => "Wugen-Server-Linux-32bits.tar.gz",
};

/// How often it looks, and again after it could not.
const LOOK_EVERY: Duration = Duration::from_secs(6 * 3600);
const LOOK_RETRY: Duration = Duration::from_secs(20 * 60);
/// No release is near these sizes.
const MAX_FILE: u64 = 300 << 20;
const MAX_UNPACKED: u64 = 800 << 20;

/// Beside the program: what was fetched, and what it replaced.
const NEW: &str = ".update";
const OLD: &str = "old";

#[derive(Clone, PartialEq, Debug, Default)]
pub enum State {
    #[default]
    Current,
    /// Version, per cent.
    Fetching(String, u8),
    /// Checked and waiting for its place.
    Ready(String),
    /// A version is out, and why this program cannot put it in place.
    Stuck(String, String),
}

/// This program's version; a test makes it older with `WUGEN_SERVER_VERSION`.
fn version() -> String {
    std::env::var("WUGEN_SERVER_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into())
}

/// The programs' folder and what is known about a newer version.
pub struct Updater {
    exe: PathBuf,
    dir: PathBuf,
    state: Arc<Mutex<State>>,
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.trim().split('.').map(|p| p.parse().ok());
    let v = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(v)
}

fn newer(version: &str, than: &str) -> bool {
    matches!((numbers(version), numbers(than)), (Some(a), Some(b)) if a > b)
}

/// What the release has for one system.
#[derive(Clone, PartialEq, Debug)]
struct Offer {
    version: String,
    size: u64,
    sha256: String,
}

/// `desktop.txt`: `version 0.1.20`, then `<sha256> <size> <file>` lines.
fn offer(text: &str, file: &str) -> Option<Offer> {
    let version = text.lines().find_map(|l| l.strip_prefix("version "))?.trim();
    numbers(version)?;
    text.lines().find_map(|l| {
        let mut words = l.split_whitespace();
        let (sha256, size, name) = (words.next()?, words.next()?, words.next()?);
        let hex = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
        let size = size.parse().ok().filter(|s| (1..=MAX_FILE).contains(s))?;
        (hex && name == file).then(|| Offer { version: version.into(), size, sha256: sha256.to_ascii_lowercase() })
    })
}

fn other(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(30 * 60)))
        .build()
        .into()
}

fn look(base: &str) -> io::Result<Offer> {
    let mut answer = agent().get(format!("{base}/desktop.txt")).call().map_err(other)?;
    let text = answer.body_mut().with_config().limit(16 << 10).read_to_string().map_err(other)?;
    offer(&text, FILE).ok_or_else(|| other("desktop.txt: nothing for this system"))
}

/// Brings the offered file to `to`; only what the release told gets through.
fn fetch(base: &str, o: &Offer, to: &Path, mut told: impl FnMut(u8)) -> io::Result<()> {
    let mut answer = agent().get(format!("{base}/{FILE}")).call().map_err(other)?;
    let mut body = answer.body_mut().with_config().limit(o.size + 1).reader();
    let (mut out, mut sum, mut got) = (File::create(to)?, Sha256::new(), 0);
    let (mut buf, mut last) = (vec![0; 64 << 10], 0);
    loop {
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        got += n as u64;
        sum.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        let pct = (got.min(o.size) * 100 / o.size) as u8;
        if pct != last {
            last = pct;
            told(pct);
        }
    }
    out.sync_all()?;
    let sum: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != o.size || sum != o.sha256 {
        return Err(other(format!("the file is not the one announced ({got} bytes)")));
    }
    Ok(())
}

/// Where an archive's file goes: inside its `Wugen-Server` folder only.
fn inside(name: &Path) -> Option<PathBuf> {
    let rest = name.strip_prefix("Wugen-Server").ok()?;
    let plain = rest.components().all(|c| matches!(c, Component::Normal(_)));
    (plain && rest != Path::new("")).then(|| rest.into())
}

fn put(from: &mut impl Read, to: &Path, left: &mut u64) -> io::Result<()> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    let n = io::copy(&mut from.take(*left + 1), &mut File::create(to)?)?;
    *left = left.checked_sub(n).ok_or_else(|| other("the archive is too big"))?;
    Ok(())
}

fn unpack(archive: &Path, to: &Path) -> io::Result<()> {
    let file = BufReader::new(File::open(archive)?);
    let mut left = MAX_UNPACKED;
    if archive.extension().is_some_and(|e| e == "zip") {
        let mut zip = zip::ZipArchive::new(file).map_err(other)?;
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).map_err(other)?;
            if let Some(name) = f.enclosed_name().filter(|_| f.is_file()).as_deref().and_then(inside) {
                put(&mut f, &to.join(name), &mut left)?;
            }
        }
        return Ok(());
    }
    for f in tar::Archive::new(flate2::read::GzDecoder::new(file)).entries()? {
        let mut f = f?;
        let Some(name) = inside(&f.path()?).filter(|_| f.header().entry_type().is_file()) else { continue };
        let to = to.join(name);
        put(&mut f, &to, &mut left)?;
        #[cfg(unix)]
        if f.header().mode()? & 0o100 != 0 {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&to, fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(())
}

fn files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let (mut all, mut dirs) = (Vec::new(), vec![PathBuf::new()]);
    while let Some(at) = dirs.pop() {
        for e in fs::read_dir(dir.join(&at))? {
            let e = e?;
            let name = at.join(e.file_name());
            if e.file_type()?.is_dir() { dirs.push(name) } else { all.push(name) }
        }
    }
    Ok(all)
}

/// Windows: an antivirus may hold a new file for a moment.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = if cfg!(windows) { 25 } else { 1 };
    loop {
        tries -= 1;
        match fs::rename(from, to) {
            Err(e) if tries > 0 && e.kind() == io::ErrorKind::PermissionDenied => {
                std::thread::sleep(Duration::from_millis(200));
            }
            done => return done,
        }
    }
}

fn old_of(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_os_string();
    name.push(".");
    name.push(OLD);
    name.into()
}

/// Puts every file of `new` in its place in `dir`, all of them or none. A
/// program that runs can be renamed, not replaced: the old ones step aside.
fn swap(new: &Path, dir: &Path) -> io::Result<()> {
    let mut undo: Vec<(PathBuf, bool)> = Vec::new();
    let one = |name: &Path, undo: &mut Vec<(PathBuf, bool)>| -> io::Result<()> {
        let place = dir.join(name);
        if let Some(d) = place.parent() {
            fs::create_dir_all(d)?;
        }
        let had = place.exists();
        if had {
            let _ = fs::remove_file(old_of(&place));
            rename(&place, &old_of(&place))?;
        }
        undo.push((place.clone(), had));
        rename(&new.join(name), &place)
    };
    for name in files(new)? {
        if let Err(e) = one(&name, &mut undo) {
            for (place, had) in undo.into_iter().rev() {
                let _ = fs::remove_file(&place);
                if had {
                    let _ = rename(&old_of(&place), &place);
                }
            }
            return Err(e);
        }
    }
    Ok(())
}

/// Removes what an update left behind.
pub fn tidy(dir: &Path) {
    let _ = fs::remove_dir_all(dir.join(NEW));
    for at in [dir.to_path_buf(), dir.join("licenses")] {
        for e in fs::read_dir(at).into_iter().flatten().flatten() {
            let path = e.path();
            if path.extension().is_some_and(|e| e == OLD) && path.with_extension("").exists() {
                let _ = fs::remove_file(path);
            }
        }
    }
}

struct Look {
    base: String,
    dir: PathBuf,
    state: Arc<Mutex<State>>,
    shared: Arc<Shared>,
}

impl Look {
    fn say(&self, s: State) {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = s;
        self.shared.wake();
    }

    /// The version that waits for its place, if there is a newer one.
    fn once(&self) -> io::Result<Option<String>> {
        let o = look(&self.base)?;
        if !newer(&o.version, &version()) {
            return Ok(None);
        }
        let done = self.bring(&o);
        if let Err(e) = &done {
            let _ = fs::remove_dir_all(self.dir.join(NEW));
            let why = match e.kind() {
                io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                    "O programa não pode gravar na própria pasta. Baixe e troque a pasta à mão, ou mude-a para um lugar seu, como Documentos."
                }
                _ => "Não consegui baixar agora. Vou tentar de novo em 20 minutos.",
            };
            self.say(State::Stuck(o.version.clone(), why.into()));
        }
        done.map(|()| Some(o.version))
    }

    fn bring(&self, o: &Offer) -> io::Result<()> {
        let new = self.dir.join(NEW);
        let _ = fs::remove_dir_all(&new);
        fs::create_dir_all(new.join("files"))?;
        self.say(State::Fetching(o.version.clone(), 0));
        let archive = new.join(FILE);
        fetch(&self.base, o, &archive, |pct| self.say(State::Fetching(o.version.clone(), pct)))?;
        unpack(&archive, &new.join("files"))?;
        fs::remove_file(&archive)?;
        // it has every program, and runs on this computer
        let program = |n: &str| new.join("files").join(format!("{n}{}", std::env::consts::EXE_SUFFIX));
        for n in ["rugen-server", "cloudflared"] {
            fs::metadata(program(n)).map_err(|e| other(format!("{n}: {e}")))?;
        }
        let said = command(&program("wugen-server")).arg("--version").env_remove("WUGEN_SERVER_VERSION").output().map_err(other)?;
        let said = String::from_utf8_lossy(&said.stdout).trim().to_string();
        if said != format!("Wugen Server {}", o.version) {
            return Err(other(format!("the new program says {said:?}")));
        }
        Ok(())
    }

    fn run(self) {
        loop {
            let wait = match self.once() {
                Ok(Some(v)) => {
                    self.shared.log(format!("update: {v} is ready"));
                    return self.say(State::Ready(v));
                }
                Ok(None) => {
                    self.say(State::Current);
                    LOOK_EVERY
                }
                Err(e) => {
                    self.shared.log(format!("update: {e}"));
                    LOOK_RETRY
                }
            };
            std::thread::sleep(wait);
        }
    }
}

impl Updater {
    /// When the programs are beside this one (the way the release ships
    /// them) and not in a developer's build folder.
    fn find() -> Option<Updater> {
        let exe = std::env::current_exe().ok()?;
        let dir = exe.parent()?.to_path_buf();
        let beside = |n: &str| dir.join(format!("{n}{}", std::env::consts::EXE_SUFFIX)).is_file();
        if !beside("rugen-server") || !beside("cloudflared") {
            return None;
        }
        let me = Updater { exe, dir, state: Arc::default() };
        tidy(&me.dir);
        Some(me)
    }

    fn look(&self, shared: &Arc<Shared>) -> Look {
        Look {
            base: std::env::var("WUGEN_SERVER_UPDATES").unwrap_or_else(|_| RELEASE.into()),
            dir: self.dir.clone(),
            state: Arc::clone(&self.state),
            shared: Arc::clone(shared),
        }
    }

    /// Looks for newer versions as long as the program is open.
    pub fn start(shared: &Arc<Shared>) -> Option<Updater> {
        let me = Updater::find()?;
        let look = me.look(shared);
        std::thread::spawn(move || look.run());
        Some(me)
    }

    /// Without a window (`--update`): a newer version goes in now. The
    /// program to open next, if there was one.
    pub fn once() -> io::Result<Option<PathBuf>> {
        let me = Updater::find().ok_or_else(|| other("the programs are not together"))?;
        match me.look(&Shared::new(|| {})).once()? {
            Some(_) => me.install().map(Some),
            None => Ok(None),
        }
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Puts the version that is ready in place; the program to open next.
    /// No server may run.
    pub fn install(&self) -> io::Result<PathBuf> {
        let done = swap(&self.dir.join(NEW).join("files"), &self.dir);
        if done.is_err() {
            let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            if let State::Ready(v) = &*s {
                let why = "Não consegui trocar os arquivos. Feche e abra o programa para tentar de novo, ou baixe e troque a pasta à mão.";
                *s = State::Stuck(v.clone(), why.into());
            }
        }
        done.map(|()| self.exe.clone())
    }

    /// Where a person gets it by hand.
    pub fn link() -> String {
        format!("{RELEASE}/{FILE}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wugen-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(at: &Path, text: &str) {
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, text).unwrap();
    }

    #[test]
    fn only_a_higher_version_is_newer() {
        assert!(newer("0.1.20", "0.1.19") && newer("0.2.0", "0.1.99") && newer("0.1.100", "0.1.20"));
        for v in ["0.1.19", "0.1.9", "0.1", "0.1.20.1", "1.x.0", ""] {
            assert!(!newer(v, "0.1.19"), "{v}");
        }
    }

    #[test]
    fn the_release_tells_the_file_of_each_system() {
        let sum = "AB".repeat(32);
        let text = format!("version 0.1.20\n{sum} 12 a.zip\n{sum} 0 b.zip\nshort 5 c.zip\n");
        let a = offer(&text, "a.zip").unwrap();
        assert_eq!((a.version.as_str(), a.size, a.sha256), ("0.1.20", 12, "ab".repeat(32)));
        for f in ["b.zip", "c.zip", "d.zip"] {
            assert_eq!(offer(&text, f), None, "{f}");
        }
        assert_eq!(offer("<html>", "a.zip"), None);
    }

    #[test]
    fn an_archive_stays_in_its_folder() {
        assert_eq!(inside(Path::new("Wugen-Server/licenses/a")), Some("licenses/a".into()));
        for p in ["Wugen-Server/../x", "Wugen-Server", "Wugen-Server/", "/etc/x", "x", "Wugen-Server-2/x"] {
            assert_eq!(inside(Path::new(p)), None, "{p}");
        }
    }

    #[test]
    fn files_change_places_all_or_none() {
        let dir = place("swap");
        let new = dir.join(NEW).join("files");
        write(&dir.join("a"), "1");
        write(&dir.join("mine"), "kept");
        write(&new.join("a"), "2");
        write(&new.join("licenses/b"), "2");
        swap(&new, &dir).unwrap();
        let read = |n: &str| fs::read_to_string(dir.join(n)).ok();
        assert_eq!((read("a"), read("a.old"), read("licenses/b")), (Some("2".into()), Some("1".into()), Some("2".into())));
        tidy(&dir);
        assert!(!dir.join(NEW).exists() && read("a.old").is_none());
        assert_eq!(read("mine").as_deref(), Some("kept"));

        // `licenses` is a file here: that one cannot go in, so nothing does
        write(&new.join("a"), "3");
        write(&new.join("mine/c"), "3");
        assert!(swap(&new, &dir).is_err());
        assert_eq!((read("a").as_deref(), read("mine").as_deref()), (Some("2"), Some("kept")));
        fs::remove_dir_all(dir).unwrap();
    }
}
