// SPDX-License-Identifier: GPL-3.0-only
//! A small playback diagnostics log (only with "Save playback diagnostics" on, off by default), so a
//! report like "it got stuck" can be looked into:
//! ~/.local/state/reelctrl/playback.log (the previous one in playback.log.1). Only technical facts
//! go in: the decoders GStreamer picked, frames shown and dropped, the buffer, CPU use and what the
//! watchdog did. Never file names, addresses, titles or other user data.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

const MAX_BYTES: u64 = 256 * 1024;

static LOCK: Mutex<()> = Mutex::new(());

pub fn path() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| gtk::glib::home_dir().join(".local").join("state"));
    base.join("reelctrl").join("playback.log")
}

/// Appends one line (`event` and `key=value` pairs), starting a new file when this one is full.
pub fn log(event: &str, fields: &str) {
    if crate::debug_on() {
        eprintln!("reelctrl: diag {event} {fields}");
    }
    if !crate::data::settings::load().playback_diagnostics {
        return;
    }
    let _g = LOCK.lock();
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(&p).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
        let _ = std::fs::rename(&p, p.with_extension("log.1"));
    }
    let now = gtk::glib::DateTime::now_local().ok().and_then(|d| d.format("%Y-%m-%d %H:%M:%S").ok()).map(|s| s.to_string()).unwrap_or_default();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "{now} {event} {fields}");
    }
}

/// The whole log (the previous file first), to save next to a bug report.
pub fn text() -> String {
    let _g = LOCK.lock();
    text_of(&path())
}

fn text_of(p: &std::path::Path) -> String {
    let mut s = format!("ReelCtrl {} for Linux\n", env!("CARGO_PKG_VERSION"));
    for f in [p.with_extension("log.1"), p.to_path_buf()] {
        s.push_str(&String::from_utf8_lossy(&std::fs::read(f).unwrap_or_default()));
    }
    s
}

/// Forgets the log (when it's turned off).
pub fn clear() {
    let _g = LOCK.lock();
    clear_of(&path());
}

fn clear_of(p: &std::path::Path) {
    let _ = std::fs::remove_file(p.with_extension("log.1"));
    let _ = std::fs::remove_file(p);
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_whole_log_in_order_and_gone_when_turned_off() {
        let dir = std::env::temp_dir().join(format!("reelctrl-diag-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("playback.log");
        assert_eq!(super::text_of(&p).lines().count(), 1, "no log yet: only the heading");
        std::fs::write(p.with_extension("log.1"), "older\n").unwrap();
        std::fs::write(&p, "newer\n").unwrap();
        let t = super::text_of(&p);
        assert!(t.starts_with("ReelCtrl ") && t.ends_with("older\nnewer\n"), "{t}");
        super::clear_of(&p);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir(&dir).unwrap();
    }
}
