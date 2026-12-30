//! The rules of the fights (`FightRules.kt` in the Android app). The game
//! holds the same names (`fightrules.rs`): one it does not know keeps the
//! player out, so a new one needs a new game first.

use crate::text::{t, tf};
use std::collections::{BTreeMap, BTreeSet};

/// Every mechanic, in the order of the list; the last three are not part of
/// the offline fights.
pub const RULES: [&str; 36] = [
    "dizzy", "guard_break", "just_defend", "burst", "clash", "wall_hit", "critical", "dash_cancel",
    "roman_cancel", "heat_drive", "fury", "dramatic_zoom", "duel", "parry", "throw_escape", "limbs",
    "power_break", "shadow", "items", "meta", "seasons", "chain_limit", "chain_beat", "reverse_beat",
    "chain_link", "wild_counter", "recovery", "super_cancel", "rush_chain", "lethal_hit",
    "dramatic_dodge", "break_system", "critical_blow", "air_jumps", "air_dash", "fast_fall",
];
const OFFLINE: usize = 33;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Official,
    Offline,
    Custom,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Official, Mode::Offline, Mode::Custom];

    pub fn id(self) -> &'static str {
        match self {
            Mode::Official => "official",
            Mode::Offline => "offline",
            Mode::Custom => "custom",
        }
    }
}

/// How fighters come to a fight.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Balance {
    Free,
    Official,
    Balanced,
}

impl Balance {
    pub const ALL: [Balance; 3] = [Balance::Free, Balance::Official, Balance::Balanced];

    pub fn id(self) -> &'static str {
        match self {
            Balance::Free => "free",
            Balance::Official => "official",
            Balance::Balanced => "balanced",
        }
    }
}

/// A limit of the balanced copies: `hit_300`, or `hit_off`.
pub struct Limit {
    pub id: &'static str,
    pub usual: i32,
    pub min: i32,
    pub max: i32,
    pub step: i32,
}

pub const LIMITS: [Limit; 4] = [
    Limit { id: "hit", usual: 350, min: 100, max: 1000, step: 50 },
    Limit { id: "combo", usual: 250, min: 100, max: 1000, step: 50 },
    Limit { id: "scene", usual: 450, min: 150, max: 1000, step: 50 },
    // in ticks, 60 a second
    Limit { id: "stop", usual: 180, min: 30, max: 900, step: 30 },
];

impl Limit {
    pub fn shown(&self, value: i32) -> String {
        if self.id != "stop" {
            return value.to_string();
        }
        let s = format!("{:.1}", f64::from(value) / 60.0);
        tf("limit_seconds", &[&s.trim_end_matches(".0").replace('.', ",")])
    }
}

/// Life of the fighters in ranked matches, as the server takes it.
pub const LIFE: Limit = Limit { id: "life", usual: 1000, min: 1000, max: 10000, step: 500 };

/// A limit as the host left it; the value stays while it is off.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LimitSet {
    pub value: i32,
    pub on: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Rules {
    pub mode: Mode,
    pub custom: BTreeSet<usize>,
    pub balance: Balance,
    /// Fighters that are not of the game's catalogue may play too.
    pub any_fighter: bool,
    /// Not a name the game knows: the server gets it apart ([`LIFE`]).
    pub ranked_life: i32,
    /// Only those the host changed, by place in [`LIMITS`].
    limits: BTreeMap<usize, LimitSet>,
}

impl Rules {
    /// As `RUGEN_FIGHT_RULES` takes them.
    pub fn names(&self) -> String {
        let mut out: Vec<String> = match self.mode {
            Mode::Official => vec![],
            Mode::Offline => RULES[..OFFLINE].iter().map(|r| r.to_string()).collect(),
            Mode::Custom => self.custom.iter().map(|&i| RULES[i].to_string()).collect(),
        };
        out.push(self.balance.id().into());
        if !self.any_fighter {
            out.push("catalog".into());
        }
        if self.balance == Balance::Balanced {
            for (&i, set) in &self.limits {
                let value = if set.on { set.value.to_string() } else { "off".into() };
                out.push(format!("{}_{value}", LIMITS[i].id));
            }
        }
        out.join(",")
    }

    pub fn limit(&self, i: usize) -> LimitSet {
        let usual = LimitSet { value: LIMITS[i].usual, on: true };
        self.limits.get(&i).copied().unwrap_or(usual)
    }

    pub fn set_limit(&mut self, i: usize, set: LimitSet) {
        self.limits.remove(&i);
        if set != self.limit(i) {
            self.limits.insert(i, set);
        }
    }

    pub fn usual_limits(&mut self) {
        self.limits.clear();
    }

    pub fn set_rule(&mut self, rule: usize, on: bool) {
        // the Critical Blow only exists on a rival the Break System broke
        let at = |id: &str| RULES.iter().position(|r| *r == id).unwrap_or(0);
        let (system, blow) = (at("break_system"), at("critical_blow"));
        if on {
            self.custom.insert(rule);
            if rule == blow {
                self.custom.insert(system);
            }
        } else {
            self.custom.remove(&rule);
            if rule == system {
                self.custom.remove(&blow);
            }
        }
    }

    pub fn title(&self) -> String {
        let rules = match self.mode {
            Mode::Custom => tf("rules_custom_count", &[&self.custom.len().to_string()]),
            m => t(&format!("rules_{}", m.id())).to_string(),
        };
        let balance = t(&format!("balance_{}", self.balance.id()));
        let text = tf("rules_with_balance", &[balance, &rules]);
        if self.any_fighter { text } else { tf("rules_with_catalog", &[&text]) }
    }

    /// One line for the settings and for a backup, as the Android app's.
    pub fn write(&self) -> String {
        let mut out: Vec<String> = self.custom.iter().map(|&i| RULES[i].to_string()).collect();
        out.push(self.balance.id().into());
        if !self.any_fighter {
            out.push("catalog".into());
        }
        if self.ranked_life != LIFE.usual {
            out.push(format!("{}_{}", LIFE.id, self.ranked_life));
        }
        for (&i, set) in &self.limits {
            out.push(format!("{}_{}", LIMITS[i].id, set.value));
            if !set.on {
                out.push(format!("{}_off", LIMITS[i].id));
            }
        }
        format!("{}:{}", self.mode.id(), out.join(","))
    }

    pub fn read(text: &str) -> Rules {
        let (mode, list) = text.split_once(':').unwrap_or((text, ""));
        let ids: Vec<&str> = list.split(',').collect();
        let value = |l: &Limit| {
            ids.iter()
                .filter_map(|id| id.strip_prefix(l.id)?.strip_prefix('_')?.parse().ok())
                .find(|v| (l.min..=l.max).contains(v))
                .unwrap_or(l.usual)
        };
        let mut rules = Rules {
            mode: Mode::ALL.into_iter().find(|m| m.id() == mode).unwrap_or(Mode::Official),
            custom: (0..RULES.len()).filter(|&i| ids.contains(&RULES[i])).collect(),
            balance: Balance::ALL
                .into_iter()
                .find(|b| ids.contains(&b.id()))
                .unwrap_or(Balance::Free),
            any_fighter: !ids.contains(&"catalog"),
            ranked_life: value(&LIFE),
            limits: BTreeMap::new(),
        };
        for (i, l) in LIMITS.iter().enumerate() {
            let value = value(l);
            let on = !ids.contains(&format!("{}_off", l.id).as_str());
            rules.set_limit(i, LimitSet { value, on });
        }
        rules
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_comes_back_the_same() {
        let line = "custom:burst,parry,balanced,catalog,hit_300,stop_60,stop_off";
        let r = Rules::read(line);
        assert_eq!(r.write(), line);
        assert_eq!(r.names(), "burst,parry,balanced,catalog,hit_300,stop_off");
        assert_eq!(Rules::read("").names(), "free");
        // the life goes to the server apart: the game does not know the name
        let r = Rules::read("official:free,life_2500");
        assert_eq!((r.ranked_life, r.names().as_str()), (2500, "free"));
        assert_eq!(r.write(), "official:free,life_2500");
        assert_eq!(Rules::read("official:free,life_90").ranked_life, 1000);
        // out of range: the usual one
        assert_eq!(Rules::read("official:balanced,hit_5").names(), "balanced");
    }

    #[test]
    fn the_critical_blow_brings_the_break_system() {
        let mut r = Rules::read("custom:");
        r.set_rule(32, true);
        assert_eq!(r.names(), "break_system,critical_blow,free");
        r.set_rule(31, false);
        assert_eq!(r.names(), "free");
    }

    /// The Android list, read from its source: the two may not part ways.
    #[test]
    fn the_same_rules_as_the_android_app() {
        let kt = include_str!("../../app/src/main/java/dev/ksnexus/rugenhost/FightRules.kt");
        let ids: Vec<String> = kt
            .lines()
            .filter(|l| l.contains("(R.string.rule_"))
            .filter_map(|l| Some(l.trim().split_once('(')?.0.to_lowercase()))
            .collect();
        assert_eq!(ids, RULES);
        for r in RULES {
            assert!(!t(&format!("rule_{r}")).is_empty() && !t(&format!("rule_{r}_note")).is_empty());
        }
        for l in &LIMITS {
            let line = format!("{}, {}..{}, {})", l.usual, l.min, l.max, l.step);
            assert!(kt.contains(&line), "{line}");
        }
    }
}
