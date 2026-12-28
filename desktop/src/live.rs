//! With the real programs: `WUGEN_SERVER_BIN=<their folder> cargo test -- --ignored`.

use crate::data::{Info, Problem, ServerData};
use crate::host::{Phase, Programs, Session, Shared, Status};
use crate::net;
use crate::settings::{Reach, Settings};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let dir = std::env::temp_dir().join(format!("wugen-live-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("rugen")).unwrap();
        Home(dir)
    }

    fn data(&self) -> PathBuf {
        self.0.join("rugen")
    }

    fn start(&self, reach: Reach, port: u16) -> (Session, Arc<Shared>) {
        let mut set = Settings::load(&self.0.join("none"));
        (set.reach, set.port, set.name) = (reach, port, "Teste ção".into());
        let shared = Shared::new(|| ());
        let rules = "parry,balanced,hit_300".to_string();
        (Session::start(Programs::find(), self.data(), set, rules, Arc::clone(&shared)), shared)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn until(shared: &Shared, seconds: u64, fine: impl Fn(&Status) -> bool) -> Status {
    let end = Instant::now() + Duration::from_secs(seconds);
    loop {
        let s = shared.status();
        if fine(&s) {
            return s;
        }
        assert!(s.phase != Phase::Failed && Instant::now() < end, "{s:?}\n{}", shared.log_text());
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "needs rugen-server"]
fn a_server_on_the_network_starts_saves_and_moves() {
    let home = Home::new("lan");
    let port = 17_771;
    let (session, shared) = home.start(Reach::Lan, port);
    let s = until(&shared, 40, |s| s.phase == Phase::Online);
    assert!(s.url.unwrap().ends_with(":17771"));
    let health = net::get(port, "/health").unwrap();
    assert!(health.contains("Teste ção") && health.contains("hit_300"), "{health}");

    // the port is taken: said so, and the first one goes on
    let other = Home::new("other");
    let (second, told) = other.start(Reach::Lan, port);
    let end = Instant::now() + Duration::from_secs(10);
    while !told.status().idle() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(told.status().error.contains("17771"), "{:?}", told.status());
    drop(second);

    // saved while it runs, then put into an empty place
    let info = Info { name: "Teste ção".into(), rules: Some("custom:parry,free".into()), created_ms: 5, ..Default::default() };
    let file = home.0.join("b.zip");
    let data = ServerData::new(&Programs::find().server, &home.data());
    data.backup(&info, &file).unwrap();
    drop(session);
    assert_eq!(shared.status(), Status::default());
    assert!(net::get(port, "/health").is_none(), "the server is gone");

    let key = std::fs::read_to_string(home.data().join("signing.key")).unwrap();
    let there = ServerData::new(&Programs::find().server, &other.data());
    assert_eq!(there.stage(&file).unwrap(), info);
    there.install().unwrap();
    let moved = std::fs::read_to_string(other.data().join("signing.key")).unwrap();
    assert_eq!(moved.trim(), key.trim());
    assert!(there.exists());

    // a cut file changes nothing
    let bytes = std::fs::read(&file).unwrap();
    std::fs::write(&file, &bytes[..bytes.len() / 2]).unwrap();
    assert!(matches!(there.stage(&file), Err(Problem::NotABackup | Problem::Damaged(_))));
    assert!(there.exists());
    there.delete().unwrap();
    assert!(!there.exists());
}

/// Told to a relay of ours: nothing leaves this computer.
#[test]
#[ignore = "needs rugen-server"]
fn a_server_on_the_network_is_found_by_its_key_and_hides_its_address() {
    use std::io::{Read, Write};
    let relay = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = relay.local_addr().unwrap();
    // SAFETY: read only by the programs this test starts
    unsafe {
        std::env::set_var("WUGEN_SERVER_IP", "203.0.113.7");
        std::env::set_var("RUGEN_ANNOUNCE_RELAYS", format!("http://{at}"));
    }
    let told = std::thread::spawn(move || {
        let (mut s, _) = relay.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let (mut all, mut buf) = (Vec::new(), [0; 2048]);
        let text = b"u=http://203.0.113.7:17773";
        while !all.windows(text.len()).any(|w| w == text) {
            let n = s.read(&mut buf).unwrap();
            assert!(n > 0, "{:?}", String::from_utf8_lossy(&all));
            all.extend(&buf[..n]);
        }
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        all.starts_with(b"PUT /")
    });
    let home = Home::new("public");
    let (session, shared) = home.start(Reach::Public, 17_773);
    let s = until(&shared, 60, |s| s.listed.is_some());
    assert_eq!((s.phase, s.listed), (Phase::Online, Some(true)), "{}", shared.log_text());
    assert!(told.join().unwrap());
    assert_eq!(s.key.map(|k| k.len()), Some(64));
    assert_eq!((s.url, s.lan), (None, None));
    assert!(!shared.log_text().contains("203.0.113.7"), "{}", shared.log_text());
    drop(session);
    assert!(net::get(17_773, "/health").is_none(), "the server is gone");
}

#[test]
#[ignore = "needs rugen-server, cloudflared and the internet"]
fn a_tunnel_gives_a_public_address() {
    let home = Home::new("tunnel");
    let (session, shared) = home.start(Reach::Tunnel, 0);
    let s = until(&shared, 120, |s| s.phase == Phase::Online);
    assert!(s.url.unwrap().ends_with(".trycloudflare.com"));
    drop(session);
    assert_eq!(shared.status(), Status::default());
}
