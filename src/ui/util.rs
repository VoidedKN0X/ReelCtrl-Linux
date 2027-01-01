// SPDX-License-Identifier: GPL-3.0-only
//! Dates, sizes and lengths as the Android app shows them, in the app's language.

use gtk::glib;

use crate::i18n::lang;

pub fn month(m: u32, short: bool) -> &'static str {
    let i = (m.clamp(1, 12) - 1) as usize;
    if short {
        match lang() {
            "nl" => ["jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt", "nov", "dec"][i],
            "fr" => ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."][i],
            "de" => ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."][i],
            _ => ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][i],
        }
    } else {
        match lang() {
            "nl" => ["januari", "februari", "maart", "april", "mei", "juni", "juli", "augustus", "september", "oktober", "november", "december"][i],
            "fr" => ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"][i],
            "de" => ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"][i],
            _ => ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][i],
        }
    }
}

pub fn local(ms: i64) -> Option<glib::DateTime> {
    glib::DateTime::from_unix_local(ms.div_euclid(1000)).ok()
}

/// A day (FormatStyle.LONG): "14 December 2026".
pub fn date_long(y: i32, m: u32, d: u32) -> String {
    match lang() {
        "de" => format!("{d}. {} {y}", month(m, false)),
        _ => format!("{d} {} {y}", month(m, false)),
    }
}

/// Date and time (DateFormat MEDIUM + SHORT): "14 Dec 2026, 10:30".
pub fn date_time(ms: i64, long: bool) -> String {
    let Some(d) = local(ms) else { return String::new() };
    let (y, m, day) = (d.year(), d.month() as u32, d.day_of_month());
    let time = format!("{:02}:{:02}", d.hour(), d.minute());
    let date = if long { date_long(y, m, day as u32) } else if lang() == "de" { format!("{day}. {} {y}", month(m, true)) } else { format!("{day} {} {y}", month(m, true)) };
    match lang() {
        "fr" => format!("{date} à {time}"),
        "nl" => format!("{date} {time}"),
        _ => format!("{date}, {time}"),
    }
}

/// "1:05" or "1:02:03".
pub fn duration(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// Formatter.formatShortFileSize: "820 kB", "1.2 MB", with the language's decimal comma.
pub fn size(bytes: u64) -> String {
    let units = ["B", "kB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 900.0 && u < units.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    let s = if u == 0 || v >= 100.0 { format!("{v:.0}") } else if v >= 10.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    let s = if lang() == "en" { s } else { s.replace('.', ",") };
    // (A no-break space: the unit stays with its number.)
    format!("{s}\u{a0}{}", units[u])
}

/// A number with the phone's decimal mark ("1,5" in Dutch, French and German).
pub fn decimal(s: &str) -> String {
    if lang() == "en" { s.to_string() } else { s.replace('.', ",") }
}

/// Today's date as yyyy-mm-dd (file names).
pub fn today_iso() -> String {
    glib::DateTime::now_local().ok().and_then(|d| d.format("%Y-%m-%d").ok()).map(|s| s.to_string()).unwrap_or_default()
}
