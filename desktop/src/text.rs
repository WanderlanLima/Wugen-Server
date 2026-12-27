//! The words of the Android app (`strings.xml`), read once: both programs say
//! the same thing and a rule's explanation is written in one place.

use std::collections::HashMap;
use std::sync::OnceLock;

const XML: &str = include_str!("../../app/src/main/res/values/strings.xml");

fn parse(xml: &str) -> HashMap<&str, String> {
    let mut all = HashMap::new();
    for part in xml.split("<string name=\"").skip(1) {
        let Some((name, rest)) = part.split_once('"') else { continue };
        let Some((_, rest)) = rest.split_once('>') else { continue };
        let Some((raw, _)) = rest.split_once("</string>") else { continue };
        let text = raw
            .replace("\\n", "\n")
            .replace("\\'", "'")
            .replace("\\\"", "\"")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&");
        all.insert(name, text);
    }
    all
}

/// The text called `name` in the app; empty when there is none.
pub fn t(name: &str) -> &'static str {
    static ALL: OnceLock<HashMap<&'static str, String>> = OnceLock::new();
    ALL.get_or_init(|| parse(XML)).get(name).map_or("", String::as_str)
}

/// The same with `%1$s`, `%1$d`... filled in.
pub fn tf(name: &str, args: &[&str]) -> String {
    let mut s = t(name).to_string();
    for (i, a) in args.iter().enumerate() {
        for kind in ["s", "d"] {
            s = s.replace(&format!("%{}${kind}", i + 1), a);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_apps_words_are_read() {
        assert_eq!(t("start"), "Iniciar servidor");
        assert_eq!(tf("limit_seconds", &["1,5"]), "1,5 s");
        assert!(t("share_text").contains('\n'));
    }
}
