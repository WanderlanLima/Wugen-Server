//! Addresses: this computer's on its network, and the port asked of the router.

use igd_next::{AddPortError, Gateway, PortMappingProtocol, SearchOptions};
use std::hash::{BuildHasher, RandomState};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::Duration;

/// Body of a 200 answer of a program on this computer, else `None`.
pub fn get(port: u16, path: &str) -> Option<String> {
    let wait = Duration::from_secs(2);
    let to = SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&to, wait).ok()?;
    s.set_read_timeout(Some(wait)).ok()?;
    s.set_write_timeout(Some(wait)).ok()?;
    write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").ok()?;
    let mut all = Vec::new();
    s.take(1 << 20).read_to_end(&mut all).ok()?;
    let text = String::from_utf8_lossy(&all);
    let (head, body) = text.split_once("\r\n\r\n")?;
    (head.split(' ').nth(1) == Some("200")).then(|| body.to_string())
}

/// This computer's address on its own network. Nothing is sent: a UDP socket
/// only asks the system which way out it would take.
pub fn lan_ip() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() && !ip.is_loopback() => Some(ip),
        _ => None,
    }
}

/// An address the whole internet can reach. A router that has none is behind
/// another one, usually the provider's (CGNAT).
pub fn is_public(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || a == 0
        || (a == 100 && (64..128).contains(&b)))
}

const STUN: &str = "stun.cloudflare.com:3478";

/// The address the internet sees this computer at (STUN, RFC 8489): what the
/// router cannot say when it refuses to open the port. Blocks up to 3 s.
pub fn seen_ip() -> Option<Ipv4Addr> {
    let to = STUN.to_socket_addrs().ok()?.find(SocketAddr::is_ipv4)?;
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect(to).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(1500))).ok()?;
    // binding request: no attributes, the magic cookie and a random number
    let mut ask = vec![0, 1, 0, 0, 0x21, 0x12, 0xA4, 0x42];
    for _ in 0..2 {
        ask.extend(RandomState::new().hash_one(0).to_be_bytes());
    }
    ask.truncate(20);
    let mut buf = [0; 512];
    for _ in 0..2 {
        s.send(&ask).ok()?;
        if let Ok(n) = s.recv(&mut buf) {
            return mapped(&buf[..n], &ask[8..]).filter(|ip| is_public(*ip));
        }
    }
    None
}

/// XOR-MAPPED-ADDRESS of the success answer to request `id`.
fn mapped(answer: &[u8], id: &[u8]) -> Option<Ipv4Addr> {
    let (head, mut rest) = answer.split_at_checked(20)?;
    if head[..2] != [1, 1] || head[8..] != *id {
        return None;
    }
    loop {
        let (h, more) = rest.split_at_checked(4)?;
        let len = usize::from(u16::from_be_bytes([h[2], h[3]]));
        let value = more.get(..len)?;
        if h[..2] == [0, 0x20] && len == 8 && value[1] == 1 {
            return Some(Ipv4Addr::new(value[4] ^ 0x21, value[5] ^ 0x12, value[6] ^ 0xA4, value[7] ^ 0x42));
        }
        rest = more.get(len.next_multiple_of(4)..)?;
    }
}

/// What the host typed as the server's internet address, as `host` or
/// `host:port`: a scheme and a path are dropped. `None`: not an address.
pub fn typed_address(text: &str, port: u16) -> Option<String> {
    let text = text.trim();
    let text = text.split_once("://").map_or(text, |(_, r)| r);
    let host = text.split(['/', '?', '#']).next()?.to_ascii_lowercase();
    let (name, port) = match host.split_once(':') {
        Some((n, p)) => (n.to_string(), p.parse::<u16>().ok().filter(|p| *p > 0)?),
        None => (host, port),
    };
    let fine = !name.is_empty()
        && name.len() <= 253
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        && name.contains('.');
    fine.then(|| format!("http://{name}:{port}"))
}

/// The answer of the router when asked for the port.
#[derive(Clone, PartialEq, Debug)]
pub enum Door {
    /// It sends the port here; its own internet address.
    Open(Ipv4Addr),
    /// It has no internet address of its own.
    Shared,
    /// No router answered, or it refused.
    Closed(String),
}

const LEASE: u32 = 3600;
/// Asked again well before the lease ends.
pub const RENEW: Duration = Duration::from_secs(20 * 60);
const KINDS: [PortMappingProtocol; 2] = [PortMappingProtocol::TCP, PortMappingProtocol::UDP];

/// The router's port, given back when dropped.
pub struct PortMap {
    router: Gateway,
    to: SocketAddr,
}

impl PortMap {
    fn add(&self) -> Result<(), AddPortError> {
        for kind in KINDS {
            let ask = |lease| {
                self.router.add_port(kind, self.to.port(), self.to, lease, "Wugen Server")
            };
            match ask(LEASE) {
                Err(AddPortError::OnlyPermanentLeasesSupported) => ask(0)?,
                other => other?,
            }
        }
        Ok(())
    }

    pub fn renew(&self) -> Result<(), String> {
        self.add().map_err(|e| e.to_string())
    }
}

impl Drop for PortMap {
    fn drop(&mut self) {
        for kind in KINDS {
            let _ = self.router.remove_port(kind, self.to.port());
        }
    }
}

/// Ask the router (UPnP) to send `port` to this computer. Blocks some seconds
/// when no router answers.
pub fn open_port(lan: Ipv4Addr, port: u16) -> (Door, Option<PortMap>) {
    let mut options = SearchOptions::default();
    options.bind_addr = SocketAddr::from((lan, 0));
    options.timeout = Some(Duration::from_secs(5));
    options.single_search_timeout = Some(Duration::from_secs(3));
    let router = match igd_next::search_gateway(options) {
        Ok(r) => r,
        Err(e) => return (Door::Closed(e.to_string()), None),
    };
    let ip = match router.get_external_ip() {
        Ok(IpAddr::V4(ip)) => ip,
        Ok(ip) => return (Door::Closed(format!("the router answered {ip}")), None),
        Err(e) => return (Door::Closed(e.to_string()), None),
    };
    if !is_public(ip) {
        return (Door::Shared, None);
    }
    let map = PortMap { router, to: SocketAddr::from((lan, port)) };
    match map.add() {
        Ok(()) => (Door::Open(ip), Some(map)),
        // somebody else's mapping of this port is not ours to remove
        Err(e) => {
            let said = e.to_string();
            if matches!(e, AddPortError::PortInUse) {
                std::mem::forget(map);
            }
            (Door::Closed(said), None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_addresses_are_told_apart() {
        let public = |s: &str| is_public(s.parse().unwrap());
        assert!(public("177.10.20.30") && public("100.128.0.1") && public("172.32.0.1"));
        for ip in ["100.64.0.1", "100.127.9.9", "10.0.0.1", "192.168.0.1", "172.16.0.1", "0.0.0.0"] {
            assert!(!public(ip), "{ip}");
        }
    }

    #[test]
    fn the_internet_says_where_we_are() {
        let id = [7; 12];
        let mut a = vec![1, 1, 0, 20, 0x21, 0x12, 0xA4, 0x42];
        a.extend(id);
        // another attribute first, padded to 4 bytes
        a.extend([0x80, 0x22, 0, 3, b'a', b'b', b'c', 0]);
        a.extend([0, 0x20, 0, 8, 0, 1, 9, 9, 177 ^ 0x21, 10 ^ 0x12, 20 ^ 0xA4, 30 ^ 0x42]);
        assert_eq!(mapped(&a, &id), Some(Ipv4Addr::new(177, 10, 20, 30)));
        assert_eq!(mapped(&a, &[8; 12]), None, "not our question");
        for n in 0..a.len() {
            assert_eq!(mapped(&a[..n], &id), None, "cut at {n}");
        }
    }

    #[test]
    fn typed_addresses_are_tidied() {
        let at = |s: &str| typed_address(s, 7777);
        assert_eq!(at("177.10.20.30").as_deref(), Some("http://177.10.20.30:7777"));
        assert_eq!(at(" http://Casa.DDNS.net:9000/x ").as_deref(), Some("http://casa.ddns.net:9000"));
        for bad in ["", "casa", "a b.com", "x.com:0", "x.com:99999", "user@x.com"] {
            assert_eq!(at(bad), None, "{bad:?}");
        }
    }
}
