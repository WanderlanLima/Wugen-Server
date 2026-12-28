//! What the host chose, kept as a Java properties file: the same format as
//! the `backup.properties` the Android app writes.

use std::collections::BTreeMap;
use std::path::Path;

/// `java.util.Properties` text of these pairs.
pub fn write_properties(map: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    for (k, v) in map {
        out.push_str(k);
        out.push('=');
        for (i, unit) in v.encode_utf16().enumerate() {
            match unit {
                0x0a => out.push_str("\\n"),
                0x0d => out.push_str("\\r"),
                0x09 => out.push_str("\\t"),
                0x5c => out.push_str("\\\\"),
                0x20 if i == 0 => out.push_str("\\ "),
                0x20..=0x7e => out.push(char::from(unit as u8)),
                _ => out.push_str(&format!("\\u{unit:04X}")),
            }
        }
        out.push('\n');
    }
    out
}

fn unescape(s: &str) -> Option<String> {
    let mut units: Vec<u16> = Vec::new();
    let mut chars = s.chars();
    let mut buf = [0; 2];
    while let Some(c) = chars.next() {
        let c = if c != '\\' {
            c
        } else {
            match chars.next()? {
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    units.push(u16::from_str_radix(&hex, 16).ok().filter(|_| hex.len() == 4)?);
                    continue;
                }
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                other => other,
            }
        };
        units.extend_from_slice(c.encode_utf16(&mut buf));
    }
    Some(String::from_utf16_lossy(&units))
}

/// The pairs of such a text; `None` when an escape is broken.
pub fn read_properties(text: &str) -> Option<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    for line in text.lines().map(str::trim_start) {
        if line.is_empty() || line.starts_with(['#', '!']) {
            continue;
        }
        let mut escaped = false;
        let cut = line.find(|c: char| {
            let end = !escaped && matches!(c, '=' | ':');
            escaped = c == '\\' && !escaped;
            end
        });
        let (k, v) = cut.map_or((line, ""), |i| (&line[..i], &line[i + 1..]));
        map.insert(unescape(k.trim_end())?, unescape(v.trim_start())?);
    }
    Some(map)
}

/// How players reach the server.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reach {
    /// Cloudflare's quick tunnel: from anywhere, nothing to set up.
    Tunnel,
    /// Straight to this computer over the internet; needs an open port.
    Direct,
    /// As `Direct`, for everybody with the game: found by the server's key,
    /// and the address is on no screen.
    Public,
    /// Only the same Wi-Fi or cable network.
    Lan,
}

impl Reach {
    pub const ALL: [Reach; 4] = [Reach::Tunnel, Reach::Public, Reach::Direct, Reach::Lan];

    pub fn id(self) -> &'static str {
        match self {
            Reach::Tunnel => "tunnel",
            Reach::Direct => "direct",
            Reach::Public => "public",
            Reach::Lan => "lan",
        }
    }
}

pub const COLORS: [(&str, u32); 8] = [
    ("blue", 0x2F6FDE),
    ("cyan", 0x1FA3B8),
    ("green", 0x2E9E5B),
    ("yellow", 0xE0B020),
    ("purple", 0x8A4FD0),
    ("pink", 0xE07AC0),
    ("brown", 0x8C6239),
    ("gray", 0x7A7F87),
];

pub const DEFAULT_PORT: u16 = 7777;

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub name: String,
    pub motd: String,
    pub color: String,
    pub rules: String,
    pub reach: Reach,
    pub port: u16,
    /// The internet address typed by the host; empty: ask the router.
    pub address: String,
}

impl Settings {
    pub fn load(file: &Path) -> Settings {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let map = read_properties(&text).unwrap_or_default();
        let get = |k: &str| map.get(k).cloned().unwrap_or_default();
        let color = get("color");
        let name = get("name");
        Settings {
            name: if name.is_empty() { crate::text::t("default_name").into() } else { name },
            motd: get("motd"),
            color: known_color(&color).into(),
            rules: get("rules"),
            reach: Reach::ALL
                .into_iter()
                .find(|r| r.id() == get("reach"))
                .unwrap_or(Reach::Tunnel),
            port: get("port").parse().ok().filter(|p| *p >= 1024).unwrap_or(DEFAULT_PORT),
            address: get("address"),
        }
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        let map = [
            ("name", self.name.clone()),
            ("motd", self.motd.clone()),
            ("color", self.color.clone()),
            ("rules", self.rules.clone()),
            ("reach", self.reach.id().into()),
            ("port", self.port.to_string()),
            ("address", self.address.clone()),
        ];
        let map = map.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        // whole or not at all
        let new = file.with_extension("new");
        std::fs::write(&new, write_properties(&map))?;
        std::fs::rename(new, file)
    }
}

pub fn known_color(id: &str) -> &'static str {
    COLORS.iter().find(|c| c.0 == id).map_or("blue", |c| c.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_are_the_ones_java_writes() {
        // as `Properties.store` leaves them
        let java = "#Fri Dec 26 10:00:00 BRT 2026\ncreated=1766700000000\nname=Ch\\u00E3o \\uD83D\\uDD25\nrules=custom\\:parry,free\nmotd=\\ a\\=b\n";
        let map = read_properties(java).unwrap();
        assert_eq!(map["name"], "Chão 🔥");
        assert_eq!(map["rules"], "custom:parry,free");
        assert_eq!(map["motd"], " a=b");
        assert_eq!(read_properties(&write_properties(&map)).unwrap(), map);
        assert!(read_properties("a=\\uZZZZ").is_none());
    }

    #[test]
    fn settings_come_back() {
        let file = std::env::temp_dir().join(format!("wugen-set-{}", std::process::id()));
        let mut s = Settings::load(&file);
        assert_eq!((s.reach, s.port, s.color.as_str()), (Reach::Tunnel, 7777, "blue"));
        s.motd = "Olá\nvocê".into();
        s.reach = Reach::Direct;
        s.save(&file).unwrap();
        assert_eq!(Settings::load(&file), s);
        std::fs::remove_file(file).unwrap();
    }
}
