// SPDX-License-Identifier: GPL-3.0-only
//! Translations: English, Dutch (informal "je"), French ("vous") and German ("du"), following the
//! phone's language. ReelCtrl has no Android original: every text is translated in
//! data/i18n/manual-*.json and compiled in (scripts/i18n.py builds the tables).

use std::collections::HashMap;
use std::sync::OnceLock;

static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();

fn language() -> &'static str {
    for name in gtk::glib::language_names() {
        let n = name.as_str();
        for l in ["nl", "fr", "de"] {
            if n == l || n.starts_with(&format!("{l}_")) {
                return l;
            }
        }
        if n.starts_with("en") || n == "C" {
            return "en";
        }
    }
    "en"
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    TABLE.get_or_init(|| {
        let src = match lang() {
            "nl" => include_str!("../data/i18n/nl.json"),
            "fr" => include_str!("../data/i18n/fr.json"),
            "de" => include_str!("../data/i18n/de.json"),
            _ => "{}",
        };
        let map: HashMap<String, String> = serde_json::from_str(src).unwrap_or_default();
        map.into_iter().map(|(k, v)| (&*Box::leak(k.into_boxed_str()), &*Box::leak(v.into_boxed_str()))).collect()
    })
}

/// The text in the phone's language.
pub fn t(s: &'static str) -> &'static str {
    table().get(s).copied().unwrap_or(s)
}

/// A translated sentence with values: `{name}` placeholders, filled by name.
pub fn f(template: &'static str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut out = t(template).to_string();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), &value.to_string());
    }
    out
}

/// A counted text: `one` for 1 (and 0 in French), `other` otherwise; `{n}` is the count.
pub fn p(one: &'static str, other: &'static str, count: i64) -> String {
    let single = count == 1 || (count == 0 && lang() == "fr");
    t(if single { one } else { other }).replace("{n}", &count.to_string())
}

/// The UI language: "en", "nl", "fr" or "de" (REELCTRL_LANG overrides it for checks on a device).
pub fn lang() -> &'static str {
    static L: OnceLock<&'static str> = OnceLock::new();
    L.get_or_init(|| match std::env::var("REELCTRL_LANG").as_deref() {
        Ok("nl") => "nl",
        Ok("fr") => "fr",
        Ok("de") => "de",
        Ok("en") => "en",
        _ => language(),
    })
}
