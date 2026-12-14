// SPDX-License-Identifier: GPL-3.0-only
//! Your playlists, in ~/.local/share/reelctrl/playlists.json: a name and a list of addresses
//! (files or streams) with what to show for them. They can be saved as and read from M3U files.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::data::paths;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Entry {
    pub uri: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    pub duration_ms: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Playlist {
    pub id: u64,
    pub name: String,
    pub items: Vec<Entry>,
    pub created_ms: i64,
}

static LISTS: Mutex<Option<Vec<Playlist>>> = Mutex::new(None);

fn path() -> std::path::PathBuf {
    paths::files_dir().join("playlists.json")
}

fn with<T>(f: impl FnOnce(&mut Vec<Playlist>) -> T) -> T {
    let mut g = LISTS.lock().unwrap();
    if g.is_none() {
        *g = Some(std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    }
    f(g.as_mut().unwrap())
}

fn changed(lists: &[Playlist]) {
    let _ = paths::write_atomic(&path(), &serde_json::to_vec_pretty(lists).unwrap_or_default());
    crate::events::send(crate::events::Event::Playlists);
}

pub fn all() -> Vec<Playlist> {
    with(|l| l.clone())
}

pub fn get(id: u64) -> Option<Playlist> {
    with(|l| l.iter().find(|p| p.id == id).cloned())
}

/// A new playlist; returns its id.
pub fn create(name: &str, items: Vec<Entry>) -> u64 {
    with(|l| {
        let id = l.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        l.push(Playlist { id, name: name.trim().to_string(), items, created_ms: paths::now_ms() });
        changed(l);
        id
    })
}

pub fn rename(id: u64, name: &str) {
    with(|l| {
        if let Some(p) = l.iter_mut().find(|p| p.id == id) {
            p.name = name.trim().to_string();
        }
        changed(l);
    });
}

pub fn delete(id: u64) {
    with(|l| {
        l.retain(|p| p.id != id);
        changed(l);
    });
}

/// Adds entries at the end; returns how many.
pub fn add(id: u64, items: Vec<Entry>) -> usize {
    with(|l| {
        let n = items.len();
        if let Some(p) = l.iter_mut().find(|p| p.id == id) {
            p.items.extend(items);
        }
        changed(l);
        n
    })
}

pub fn remove_at(id: u64, index: usize) {
    with(|l| {
        if let Some(p) = l.iter_mut().find(|p| p.id == id) {
            if index < p.items.len() {
                p.items.remove(index);
            }
        }
        changed(l);
    });
}

pub fn move_item(id: u64, from: usize, to: usize) {
    with(|l| {
        if let Some(p) = l.iter_mut().find(|p| p.id == id) {
            if from < p.items.len() && to < p.items.len() {
                let e = p.items.remove(from);
                p.items.insert(to, e);
            }
        }
        changed(l);
    });
}

/// Everything goes ("Forgot PIN?").
pub fn reset() {
    with(|l| {
        l.clear();
        changed(l);
    });
}

/// An extended M3U playlist (UTF-8): #EXTINF lines with length and title, then the address.
pub fn to_m3u(p: &Playlist) -> String {
    let mut out = String::from("#EXTM3U\n");
    out.push_str(&format!("#PLAYLIST:{}\n", p.name.replace('\n', " ")));
    for e in &p.items {
        let title = match &e.artist {
            Some(a) if !a.is_empty() => format!("{a} - {}", e.title),
            _ => e.title.clone(),
        };
        out.push_str(&format!("#EXTINF:{},{}\n", if e.duration_ms > 0 { e.duration_ms / 1000 } else { -1 }, title.replace('\n', " ")));
        out.push_str(&e.uri);
        out.push('\n');
    }
    out
}

/// Reads an M3U/M3U8 or PLS playlist. Relative paths are taken from `base` (the playlist's folder URI, ending in /).
pub fn parse_playlist(text: &str, base: Option<&str>) -> (Option<String>, Vec<Entry>) {
    let mut name = None;
    let mut out = vec![];
    let resolve = |s: &str| -> String {
        let s = s.trim();
        if s.contains("://") {
            s.to_string()
        } else if s.starts_with('/') {
            gtk::glib::filename_to_uri(s, None).map(|u| u.to_string()).unwrap_or_else(|_| format!("file://{s}"))
        } else {
            match base {
                Some(b) => format!("{b}{}", s.split('/').map(|p| gtk::glib::Uri::escape_string(p, None, false).to_string()).collect::<Vec<_>>().join("/")),
                None => s.to_string(),
            }
        }
    };
    if text.trim_start().to_ascii_lowercase().starts_with("[playlist]") {
        // PLS: FileN=, TitleN=, LengthN=
        let mut files: std::collections::BTreeMap<u32, Entry> = Default::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let k = k.trim().to_ascii_lowercase();
            let num = |p: &str| k.strip_prefix(p).and_then(|n| n.parse::<u32>().ok());
            if let Some(n) = num("file") {
                files.entry(n).or_default().uri = resolve(v);
            } else if let Some(n) = num("title") {
                files.entry(n).or_default().title = v.trim().to_string();
            } else if let Some(n) = num("length") {
                files.entry(n).or_default().duration_ms = v.trim().parse::<i64>().map(|s| s.max(0).saturating_mul(1000)).unwrap_or(0);
            }
        }
        out = files.into_values().filter(|e| !e.uri.is_empty()).collect();
    } else {
        let mut pending: Option<(i64, String)> = None;
        for line in text.lines() {
            let l = line.trim().trim_start_matches('\u{feff}');
            if l.is_empty() {
                continue;
            }
            if let Some(rest) = l.strip_prefix("#EXTINF:") {
                let (len, title) = rest.split_once(',').unwrap_or((rest, ""));
                let len = len.split_whitespace().next().and_then(|x| x.parse::<i64>().ok()).unwrap_or(-1);
                pending = Some((len, title.trim().to_string()));
            } else if let Some(n) = l.strip_prefix("#PLAYLIST:") {
                name = Some(n.trim().to_string());
            } else if !l.starts_with('#') {
                let uri = resolve(l);
                let (len, title) = pending.take().unwrap_or((-1, String::new()));
                out.push(Entry { uri, title, artist: None, duration_ms: if len > 0 { len.saturating_mul(1000) } else { 0 } });
            }
        }
    }
    for e in out.iter_mut() {
        if e.title.is_empty() {
            e.title = crate::media::title_from_uri(&e.uri);
        } else if let Some((a, t)) = e.title.split_once(" - ") {
            if e.artist.is_none() && !a.is_empty() && !t.is_empty() {
                e.artist = Some(a.to_string());
                e.title = t.to_string();
            }
        }
    }
    (name, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m3u_round_trip() {
        let p = Playlist { id: 1, name: "Road".into(), items: vec![Entry { uri: "file:///m/a%20b.mp3".into(), title: "Song".into(), artist: Some("Band".into()), duration_ms: 61_000 }, Entry { uri: "https://example.org/live".into(), title: "Radio".into(), artist: None, duration_ms: 0 }], created_ms: 0 };
        let text = to_m3u(&p);
        let (name, items) = parse_playlist(&text, None);
        assert_eq!(name.as_deref(), Some("Road"));
        assert_eq!(items, p.items);
        let (_, rel) = parse_playlist("one.mp3\nsub dir/two.ogg\n", Some("file:///music/"));
        assert_eq!(rel[0].uri, "file:///music/one.mp3");
        assert_eq!(rel[1].uri, "file:///music/sub%20dir/two.ogg");
        let (_, pls) = parse_playlist("[playlist]\nFile1=http://x/s\nTitle1=Stream\nLength1=-1\nNumberOfEntries=1\n", None);
        assert_eq!(pls[0].title, "Stream");
        assert_eq!(pls[0].uri, "http://x/s");
    }

    /// Broken and hostile playlist files: a list (maybe empty), never a panic.
    #[test]
    fn hostile_playlists_never_panic() {
        for text in [
            "",
            "\u{feff}",
            "#EXTM3U\n#EXTINF:99999999999999999999,x\nfile.mp3\n#EXTINF:9223372036854775807,Big\nb.mp3",
            "[playlist]\nFile1=a.mp3\nLength1=9223372036854775807\nFile99999999999=b\nTitle1= - \nFile2=",
            "#EXTINF:\n#EXTINF:,\n \n%%%\n../../x\n/abs/path é.mp3\nhttp://h/\u{1F600}",
            "[playlist]\n=\n==\nfile=\nFileX=y",
        ] {
            let _ = parse_playlist(text, Some("file:///m/"));
            let _ = parse_playlist(text, None);
        }
        let (_, e) = parse_playlist("[playlist]\nFile1=a.mp3\nLength1=9223372036854775807", None);
        assert_eq!(e[0].duration_ms, i64::MAX);
    }
}
