//! One run of the server, and of the tunnel when players come through it
//! (`HostSession.kt` in the Android app). All work happens on one thread,
//! which is also the only one that starts and ends the programs.

use crate::net::{self, Door};
use crate::settings::{Reach, Settings};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Phase {
    #[default]
    Stopped,
    Starting,
    Connecting,
    Online,
    Reconnecting,
    Stopping,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Counts {
    pub online: u32,
    pub rooms: u32,
    pub matches: u32,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Status {
    pub phase: Phase,
    /// The address to invite with.
    pub url: Option<String>,
    /// The one for the same network, when it is another.
    pub lan: Option<String>,
    pub counts: Counts,
    /// What the router said (direct only).
    pub door: Option<Door>,
    pub error: String,
}

impl Status {
    pub fn idle(&self) -> bool {
        matches!(self.phase, Phase::Stopped | Phase::Failed)
    }
}

const LOG_LINES: usize = 400;

/// What the screen reads. `wake` asks it to draw again.
pub struct Shared {
    status: Mutex<Status>,
    log: Mutex<VecDeque<String>>,
    wake: Box<dyn Fn() + Send + Sync>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Shared {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Arc<Shared> {
        Arc::new(Shared {
            status: Mutex::default(),
            log: Mutex::default(),
            wake: Box::new(wake),
        })
    }

    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    fn publish(&self, next: Status) {
        let mut now = lock(&self.status);
        if *now != next {
            *now = next;
            drop(now);
            (self.wake)();
        }
    }

    pub fn wake(&self) {
        (self.wake)();
    }

    pub fn log(&self, line: impl Into<String>) {
        let mut log = lock(&self.log);
        log.push_back(line.into());
        while log.len() > LOG_LINES {
            log.pop_front();
        }
    }

    pub fn log_text(&self) -> String {
        lock(&self.log).iter().cloned().collect::<Vec<_>>().join("\n")
    }
}

/// The programs this one runs.
#[derive(Clone, Debug)]
pub struct Programs {
    pub server: PathBuf,
    pub tunnel: PathBuf,
}

impl Programs {
    /// Beside this program, or in `WUGEN_SERVER_BIN`.
    pub fn find() -> Programs {
        let dir = std::env::var_os("WUGEN_SERVER_BIN").map(PathBuf::from).or_else(|| {
            Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
        });
        let dir = dir.unwrap_or_default();
        let file = |name: &str| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        Programs { server: file("rugen-server"), tunnel: file("cloudflared") }
    }
}

/// `program` without a console window of its own, ended with this one.
pub fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: prctl is async-signal-safe and touches no memory
        unsafe {
            c.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
    }
    c
}

/// The public address in a line of cloudflared's log, if it has one.
fn tunnel_url(line: &str) -> Option<String> {
    let mut rest = line;
    while let Some(i) = rest.find("https://") {
        rest = &rest[i + 8..];
        let name = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        let end = rest.find(|c| !name(c)).unwrap_or(rest.len());
        let host = &rest[..end];
        if !host.is_empty() && host != "api" && rest[end..].starts_with(".trycloudflare.com") {
            return Some(format!("https://{host}.trycloudflare.com"));
        }
    }
    None
}

/// Player counts of rugen-server's `/health`; `None`: something else answered.
fn counts(health: &str) -> Option<Counts> {
    let field = |name: &str| {
        let key = format!("\"{name}\":");
        let rest = &health[health.find(&key)? + key.len()..];
        let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        rest[..end].parse().ok()
    };
    Some(Counts { online: field("online")?, rooms: field("rooms")?, matches: field("matches")? })
}

/// The published address is forgotten after some hours: say it again.
const ANNOUNCE_EVERY: Duration = Duration::from_secs(30 * 60);
const ANNOUNCE_RETRY: Duration = Duration::from_secs(60);

pub struct Session {
    stop: Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Session {
    pub fn start(programs: Programs, data: PathBuf, set: Settings, rules: String, out: Arc<Shared>) -> Session {
        let (stop, stopped) = channel();
        out.publish(Status { phase: Phase::Starting, ..Default::default() });
        let run = Run { programs, data, set, rules, out, stopped };
        Session { stop, thread: Some(std::thread::spawn(move || run.run())) }
    }

    pub fn request_stop(&self) {
        let _ = self.stop.send(());
    }
}

impl Drop for Session {
    /// The programs are gone when this returns.
    fn drop(&mut self) {
        self.request_stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Run {
    programs: Programs,
    data: PathBuf,
    set: Settings,
    rules: String,
    out: Arc<Shared>,
    stopped: Receiver<()>,
}

/// Ends one of our programs: politely where the system can, then for good.
fn end(p: &mut Child) {
    #[cfg(unix)]
    if let Ok(pid) = i32::try_from(p.id())
        && matches!(p.try_wait(), Ok(None))
    {
        // SAFETY: the child was not waited for yet, so the id is still its own
        unsafe { libc::kill(pid, libc::SIGTERM) };
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if !matches!(p.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let _ = p.kill();
    let _ = p.wait();
}

fn code(p: &mut Child) -> Option<String> {
    match p.try_wait() {
        Ok(None) => None,
        Ok(Some(s)) => Some(s.code().map_or_else(|| "?".into(), |c| c.to_string())),
        Err(e) => Some(e.to_string()),
    }
}

impl Run {
    fn run(self) {
        let mut running: Vec<Child> = Vec::new();
        let done = self.serve(&mut running);
        self.out.publish(Status { phase: Phase::Stopping, ..Default::default() });
        // the tunnel first: nobody should reach a server that is closing
        for p in running.iter_mut().rev() {
            end(p);
        }
        self.out.publish(match done {
            Ok(()) => Status::default(),
            Err(error) => {
                self.out.log(format!("host: {error}"));
                Status { phase: Phase::Failed, error, ..Default::default() }
            }
        });
    }

    /// True when the host asked to stop meanwhile.
    fn wait(&self, time: Duration) -> bool {
        !matches!(self.stopped.recv_timeout(time), Err(RecvTimeoutError::Timeout))
    }

    fn serve(&self, running: &mut Vec<Child>) -> Result<(), String> {
        let tunnel = self.set.reach == Reach::Tunnel;
        let port = if tunnel { free_port()? } else { self.set.port };
        // Through the tunnel the server listens to this computer only, and the
        // client address headers it trusts are set by Cloudflare.
        let bind = if tunnel { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
        let bind = SocketAddr::from((bind, port));
        if !tunnel && (TcpListener::bind(bind).is_err() || UdpSocket::bind(bind).is_err()) {
            return Err(format!("outro programa já usa a porta {port}. Escolha outra"));
        }
        let mut server = self.command(&self.programs.server);
        server
            .env("RUGEN_BIND", bind.to_string())
            .env("RUGEN_UDP_BIND", if tunnel { "off".into() } else { bind.to_string() })
            .env("RUGEN_NAME", &self.set.name)
            .env("RUGEN_MOTD", &self.set.motd)
            .env("RUGEN_COLOR", &self.set.color)
            .env("RUGEN_FIGHT_RULES", &self.rules)
            .env("RUGEN_PKG_MAX_TOTAL", "5GB");
        if !tunnel {
            // nobody stands between: such headers would come from the players
            server.env("RUGEN_DIRECT", "1");
        }
        running.push(self.spawn("server", server, None)?);
        let healthy = || net::get(port, "/health").and_then(|h| counts(&h));
        if !self.until(30, &mut running[0], "o servidor", || healthy().is_some())? {
            return Ok(());
        }
        if tunnel { self.tunnel(running, port) } else { self.open(running, port) }
    }

    /// Players come straight here.
    fn open(&self, running: &mut [Child], port: u16) -> Result<(), String> {
        let lan_ip = net::lan_ip();
        let lan = lan_ip.map(|ip| format!("http://{ip}:{port}"));
        let mut now = Status { phase: Phase::Connecting, lan: lan.clone(), ..Default::default() };
        let mut map = None;
        if self.set.reach == Reach::Direct {
            self.out.publish(now.clone());
            let (door, got) = match lan_ip {
                Some(ip) => net::open_port(ip, port),
                None => (Door::Closed("no network".into()), None),
            };
            self.out.log(format!("router: {door:?}"));
            now.url = net::typed_address(&self.set.address, port).or(match door {
                Door::Open(ip) => Some(format!("http://{ip}:{port}")),
                _ => None,
            });
            now.door = Some(door);
            map = got;
        } else {
            now.url = now.lan.take();
            if now.url.is_none() {
                return Err("este computador não está em nenhuma rede".into());
            }
        }
        now.phase = Phase::Online;
        let mut renew = Instant::now() + net::RENEW;
        loop {
            if let Some(code) = code(&mut running[0]) {
                return Err(format!("o servidor encerrou (código {code})"));
            }
            now.counts = net::get(port, "/health").and_then(|h| counts(&h)).unwrap_or_default();
            self.out.publish(now.clone());
            if let Some(map) = &map
                && Instant::now() >= renew
            {
                renew = Instant::now() + net::RENEW;
                if let Err(e) = map.renew() {
                    self.out.log(format!("router: {e}"));
                }
            }
            if self.wait(Duration::from_secs(3)) {
                return Ok(());
            }
        }
    }

    /// Players come through Cloudflare.
    fn tunnel(&self, running: &mut Vec<Child>, port: u16) -> Result<(), String> {
        self.out.publish(Status { phase: Phase::Connecting, ..Default::default() });
        let metrics = free_port()?;
        let mut c = self.command(&self.programs.tunnel);
        c.args(["tunnel", "--no-autoupdate", "--metrics", &format!("127.0.0.1:{metrics}")]);
        c.args(["--url", &format!("http://127.0.0.1:{port}")]);
        let url = Arc::new(Mutex::new(None));
        running.push(self.spawn("tunnel", c, Some(Arc::clone(&url)))?);
        let ready = || net::get(metrics, "/ready").is_some();
        if !self.until(90, &mut running[1], "o túnel", || lock(&url).is_some() && ready())? {
            return Ok(());
        }
        let url = lock(&url).clone().unwrap_or_default();
        // tells the players' games, by this server's key, where it is now
        let mut announce: Option<Child> = None;
        let mut announce_at = Instant::now();
        let end = loop {
            if let Some(code) = code(&mut running[0]) {
                break Err(format!("o servidor encerrou (código {code})"));
            }
            if let Some(code) = code(&mut running[1]) {
                break Err(format!("o túnel encerrou (código {code})"));
            }
            let phase = if ready() { Phase::Online } else { Phase::Reconnecting };
            let counts = net::get(port, "/health").and_then(|h| counts(&h)).unwrap_or_default();
            self.out.publish(Status { phase, url: Some(url.clone()), counts, ..Default::default() });
            if let Some(code) = announce.as_mut().and_then(code) {
                announce = None;
                announce_at = Instant::now() + if code == "0" { ANNOUNCE_EVERY } else { ANNOUNCE_RETRY };
            }
            if phase == Phase::Online && announce.is_none() && Instant::now() >= announce_at {
                let mut c = self.command(&self.programs.server);
                c.args(["--announce", &url]);
                match self.spawn("announce", c, None) {
                    Ok(p) => announce = Some(p),
                    Err(e) => break Err(e),
                }
            }
            if self.wait(Duration::from_secs(3)) {
                break Ok(());
            }
        };
        if let Some(p) = &mut announce {
            self::end(p);
        }
        end
    }

    /// Polls until `ready`; false when the host asked to stop meanwhile.
    fn until(&self, seconds: u64, p: &mut Child, what: &str, ready: impl Fn() -> bool) -> Result<bool, String> {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        while !ready() {
            if let Some(code) = code(p) {
                return Err(format!("{what} encerrou ao iniciar (código {code})"));
            }
            if Instant::now() > deadline {
                return Err(format!("{what} não respondeu em {seconds} segundos"));
            }
            if self.wait(Duration::from_millis(300)) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn command(&self, program: &Path) -> Command {
        let mut c = command(program);
        c.current_dir(&self.data).env("RUGEN_DATA", &self.data).env("RUST_LOG", "info");
        c
    }

    fn spawn(&self, tag: &'static str, mut c: Command, url: Option<Arc<Mutex<Option<String>>>>) -> Result<Child, String> {
        c.stdout(Stdio::piped()).stderr(Stdio::piped());
        let program = Path::new(c.get_program()).file_name().unwrap_or_default().to_os_string();
        let mut child = c.spawn().map_err(|e| format!("{}: {e}", program.to_string_lossy()))?;
        let out = child.stdout.take().map(|o| Box::new(o) as Box<dyn std::io::Read + Send>);
        let err = child.stderr.take().map(|o| Box::new(o) as Box<dyn std::io::Read + Send>);
        for pipe in [out, err].into_iter().flatten() {
            let (shared, url) = (Arc::clone(&self.out), url.clone());
            std::thread::spawn(move || {
                for line in BufReader::new(pipe).split(b'\n').map_while(Result::ok) {
                    let line = String::from_utf8_lossy(&line);
                    let line = line.trim_end();
                    if let Some(url) = &url {
                        let mut url = lock(url);
                        if url.is_none() {
                            *url = tunnel_url(line);
                        }
                    }
                    shared.log(format!("{tag}: {line}"));
                }
            });
        }
        Ok(child)
    }
}

fn free_port() -> Result<u16, String> {
    let l = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    l.local_addr().map(|a| a.port()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tunnels_address_is_found_in_its_log() {
        let line = "INF |  https://blue-cat-9.trycloudflare.com   |";
        assert_eq!(tunnel_url(line).as_deref(), Some("https://blue-cat-9.trycloudflare.com"));
        assert_eq!(tunnel_url("POST https://api.trycloudflare.com/tunnel"), None);
        assert_eq!(tunnel_url("see https://developers.cloudflare.com"), None);
    }

    #[test]
    fn counts_come_from_the_servers_health() {
        let c = counts(r#"{"ok":true,"online":3,"rooms":2,"matches":1}"#).unwrap();
        assert_eq!((c.online, c.rooms, c.matches), (3, 2, 1));
        assert!(counts("<html>").is_none());
    }
}
