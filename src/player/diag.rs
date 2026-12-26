// SPDX-License-Identifier: GPL-3.0-only
//! A small playback diagnostics log (only with "Save playback diagnostics" on, off by default), so a
//! report like "it got stuck" can be looked into:
//! ~/.local/state/reelctrl/playback.log (the previous one in playback.log.1). Only technical facts
//! go in: the decoders GStreamer picked, frames shown and dropped, the buffer, CPU use and what the
//! watchdog did. Never file names, addresses, titles or other user data.

use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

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

/// The parts of GStreamer that talk to the phone's video decoder, and how much of what they say is kept.
const DECODER: [(&str, gst::DebugLevel); 5] = [
    ("v4l2videodec", gst::DebugLevel::Debug),
    ("v4l2", gst::DebugLevel::Info),
    ("v4l2bufferpool", gst::DebugLevel::Info),
    ("v4l2allocator", gst::DebugLevel::Info),
    ("videodecoder", gst::DebugLevel::Warning),
];
const LINES: usize = 60;

/// The last lines, in memory only: they go into the log when a video fails or gets stuck.
static LAST: Mutex<VecDeque<(Instant, String)>> = Mutex::new(VecDeque::new());
static WATCHING: Mutex<Option<gst::log::DebugLogFunction>> = Mutex::new(None);

/// Called before a player is made: listens to the decoder with the diagnostics on, and to nothing with them off.
pub fn watch_decoder() {
    let on = crate::data::settings::load().playback_diagnostics;
    let mut w = WATCHING.lock().unwrap_or_else(|e| e.into_inner());
    if on == w.is_some() {
        return;
    }
    if let Some(f) = w.take() {
        for (name, _) in DECODER {
            gst::log::unset_threshold_for_name(name);
        }
        gst::log::remove_log_function(f);
        LAST.lock().unwrap_or_else(|e| e.into_inner()).clear();
        return;
    }
    // (GStreamer's own would print every line. Whoever asked for that with GST_DEBUG keeps it.)
    if std::env::var_os("GST_DEBUG").is_none() {
        gst::log::remove_default_log_function();
    }
    *w = Some(gst::log::add_log_function(|cat, level, _, function, _, _, msg| {
        if DECODER.iter().any(|(n, l)| *n == cat.name() && level <= *l) {
            if let Some(line) = msg.get().and_then(|m| decoder_line(level.name(), function.as_str(), m.as_str())) {
                let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
                if l.len() >= LINES {
                    l.pop_front();
                }
                l.push_back((Instant::now(), line));
            }
        }
    }));
    for (name, level) in DECODER {
        gst::log::set_threshold_for_name(name, level);
    }
}

/// None: it could name the film (tags, a file or an address), which never goes into the log.
fn decoder_line(level: &str, function: &str, msg: &str) -> Option<String> {
    let low = msg.to_lowercase();
    if ["://", "title", "taglist", "/home", "/media", "/mnt", "file"].iter().any(|w| low.contains(w)) {
        return None;
    }
    Some(format!("{} {function}: {}", level.trim(), msg.replace('\n', " ").chars().take(200).collect::<String>()))
}

/// Writes down what the decoder said last, oldest first, and how long ago.
pub fn decoder_said() {
    let lines = std::mem::take(&mut *LAST.lock().unwrap_or_else(|e| e.into_inner()));
    if lines.is_empty() {
        return;
    }
    let text: String = lines.iter().map(|(t, l)| format!("\n    -{}ms {l}", t.elapsed().as_millis())).collect();
    log("decoder-said", &format!("lines={}{text}", lines.len()));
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
    fn the_decoders_lines_name_no_film() {
        let line = |m: &str| super::decoder_line("DEBUG ", "handle_frame", m);
        assert_eq!(line("Handling frame 7\nagain").as_deref(), Some("DEBUG handle_frame: Handling frame 7 again"));
        assert_eq!(line(&"x".repeat(900)).unwrap().len(), "DEBUG handle_frame: ".len() + 200);
        for m in ["taglist, title=(string)Holiday", "opened /home/alice/a.mkv", "https://example.org/a.m3u8"] {
            assert_eq!(line(m), None, "{m}");
        }
    }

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
