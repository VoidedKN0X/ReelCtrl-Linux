// SPDX-License-Identifier: GPL-3.0-only
//! The library: every video and audio file in your Videos and Music folders and the folders you
//! added, with what its tags say. Reading the folders is quick (names, sizes and dates); the tags
//! are read afterwards in the background, one file at a time, and kept in ~/.cache/reelctrl so the
//! next start only reads new and changed files.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::data::{paths, settings};
use crate::events::{self, Event};
use crate::i18n::t;
use crate::media::meta::{self, Meta};
use crate::media::mime::{self, Kind};

#[derive(Clone, Debug)]
pub struct Media {
    pub uri: String,
    pub path: PathBuf,
    pub kind: Kind,
    pub size: u64,
    /// Seconds since 1970.
    pub mtime: i64,
    pub meta: Meta,
    /// The tags were read.
    pub read: bool,
}

fn file_stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

impl Media {
    /// Videos show their file name (as most players do); music its title tag.
    pub fn title(&self) -> String {
        match (self.kind, &self.meta.title) {
            (Kind::Audio, Some(t)) => t.clone(),
            _ => file_stem(&self.path),
        }
    }
    pub fn artist(&self) -> Option<String> {
        self.meta.artist.clone()
    }
    /// The artist the music is filed under (the album artist when there is one).
    pub fn artist_name(&self) -> String {
        self.meta.album_artist.clone().or(self.meta.artist.clone()).unwrap_or_else(|| t("Unknown artist").to_string())
    }
    pub fn album_name(&self) -> String {
        self.meta.album.clone().unwrap_or_else(|| t("Unknown album").to_string())
    }
    pub fn album_key(&self) -> String {
        format!("{}\u{1}{}", self.artist_name().to_lowercase(), self.album_name().to_lowercase())
    }
    pub fn genre_name(&self) -> String {
        self.meta.genre.clone().unwrap_or_else(|| t("Unknown genre").to_string())
    }
    pub fn folder(&self) -> PathBuf {
        self.path.parent().map(Path::to_path_buf).unwrap_or_default()
    }
    pub fn is_video(&self) -> bool {
        self.kind == Kind::Video
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct CacheEntry {
    path: PathBuf,
    size: u64,
    mtime: i64,
    meta: Meta,
}

static LIB: Mutex<Option<Arc<Vec<Media>>>> = Mutex::new(None);
static SCANNING: AtomicBool = AtomicBool::new(false);
static AGAIN: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Everything found so far.
pub fn items() -> Arc<Vec<Media>> {
    LIB.lock().unwrap().clone().unwrap_or_default()
}

pub fn videos() -> Vec<Media> {
    items().iter().filter(|m| m.kind == Kind::Video).cloned().collect()
}

pub fn audio() -> Vec<Media> {
    items().iter().filter(|m| m.kind == Kind::Audio).cloned().collect()
}

pub fn by_uri(uri: &str) -> Option<Media> {
    items().iter().find(|m| m.uri == uri).cloned()
}

/// The folders being read, and whether a scan is busy.
pub fn scanning() -> bool {
    SCANNING.load(Ordering::SeqCst)
}

fn special(dir: gtk::glib::UserDirectory, fallback: &str) -> PathBuf {
    gtk::glib::user_special_dir(dir).unwrap_or_else(|| gtk::glib::home_dir().join(fallback))
}

pub fn videos_dir() -> PathBuf {
    special(gtk::glib::UserDirectory::Videos, "Videos")
}

pub fn music_dir() -> PathBuf {
    special(gtk::glib::UserDirectory::Music, "Music")
}

pub fn pictures_dir() -> PathBuf {
    special(gtk::glib::UserDirectory::Pictures, "Pictures")
}

/// The folders the library is read from.
pub fn roots() -> Vec<PathBuf> {
    let s = settings::load();
    let mut v = vec![];
    if s.use_videos_folder {
        v.push(videos_dir());
    }
    if s.use_music_folder {
        v.push(music_dir());
    }
    v.extend(s.extra_folders.iter().map(PathBuf::from));
    v
}

fn cache_path() -> PathBuf {
    paths::cache_dir().join("library.json")
}

fn publish(list: Vec<Media>) {
    *LIB.lock().unwrap() = Some(Arc::new(list));
    events::send(Event::Library);
}

/// Every media file under `roots` (not inside hidden folders), with size and date.
pub fn walk(roots: &[PathBuf]) -> Vec<(PathBuf, Kind, u64, i64)> {
    let mut out = vec![];
    let mut seen_dirs: HashSet<PathBuf> = HashSet::new();
    let mut stack: Vec<(PathBuf, u32)> = roots.iter().map(|r| (r.clone(), 0)).collect();
    while let Some((dir, depth)) = stack.pop() {
        if depth > 16 || out.len() > 50_000 {
            continue;
        }
        let Ok(canon) = std::fs::canonicalize(&dir) else { continue };
        if !seen_dirs.insert(canon) {
            continue;
        }
        // A folder with a .nomedia file stays out (as on Android).
        if dir.join(".nomedia").exists() {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            let p = e.path();
            if ft.is_dir() {
                stack.push((p, depth + 1));
                continue;
            }
            let Some((_, kind)) = mime::of_name(&name) else { continue };
            let Ok(md) = std::fs::metadata(&p) else { continue };
            if !md.is_file() {
                continue;
            }
            let mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
            out.push((p, kind, md.len(), mtime));
        }
    }
    out
}

/// Reads the library again in the background (at start, coming back to the app, after a setting changed).
pub fn reload() {
    if SCANNING.swap(true, Ordering::SeqCst) {
        AGAIN.store(true, Ordering::SeqCst);
        return;
    }
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::Builder::new()
        .name("reelctrl-scan".into())
        .spawn(move || {
            loop {
                scan(generation);
                if !AGAIN.swap(false, Ordering::SeqCst) {
                    break;
                }
            }
            SCANNING.store(false, Ordering::SeqCst);
            events::send(Event::Library);
        })
        .ok();
}

fn scan(generation: u64) {
    let cache: HashMap<PathBuf, CacheEntry> = std::fs::read(cache_path()).ok().and_then(|b| serde_json::from_slice::<Vec<CacheEntry>>(&b).ok()).unwrap_or_default().into_iter().map(|e| (e.path.clone(), e)).collect();
    let files = walk(&roots());
    let mut list: Vec<Media> = files
        .into_iter()
        .map(|(path, kind, size, mtime)| {
            let uri = crate::media::video::uri(&path);
            match cache.get(&path).filter(|c| c.size == size && c.mtime == mtime) {
                Some(c) => Media { uri, path, kind, size, mtime, meta: c.meta.clone(), read: true },
                None => Media { uri, path, kind, size, mtime, meta: Meta::default(), read: false },
            }
        })
        .collect();
    // Album art that was cleaned away is read again.
    for m in list.iter_mut() {
        if m.meta.art.as_ref().is_some_and(|a| !a.exists()) {
            m.read = false;
        }
    }
    publish(list.clone());
    let todo: Vec<usize> = (0..list.len()).filter(|i| !list[*i].read).collect();
    let mut last = std::time::Instant::now();
    for (n, i) in todo.iter().enumerate() {
        if GENERATION.load(Ordering::SeqCst) != generation && AGAIN.load(Ordering::SeqCst) {
            break;
        }
        let audio = list[*i].kind == Kind::Audio;
        list[*i].meta = meta::read(&list[*i].path, audio).unwrap_or_default();
        list[*i].read = true;
        if last.elapsed().as_millis() > 1500 || n + 1 == todo.len() {
            last = std::time::Instant::now();
            publish(list.clone());
        }
    }
    let entries: Vec<CacheEntry> = list.iter().filter(|m| m.read).map(|m| CacheEntry { path: m.path.clone(), size: m.size, mtime: m.mtime, meta: m.meta.clone() }).collect();
    let _ = paths::write_atomic(&cache_path(), &serde_json::to_vec(&entries).unwrap_or_default());
}

/// The cached tags and art go ("Forgot PIN?", or Settings > Library > Read again).
pub fn forget_cache() {
    let _ = std::fs::remove_file(cache_path());
    let _ = std::fs::remove_dir_all(meta::art_dir());
}

// ---------------------------------------------------------------- grouping for the screens

#[derive(Clone, Debug)]
pub struct Album {
    pub key: String,
    pub name: String,
    pub artist: String,
    pub year: Option<i32>,
    pub art: Option<PathBuf>,
    pub songs: Vec<Media>,
}

#[derive(Clone, Debug)]
pub struct Group {
    pub name: String,
    pub albums: usize,
    pub songs: Vec<Media>,
    pub art: Option<PathBuf>,
}

/// Lower-case, with "The " left off, for sorting names.
pub fn sort_key(s: &str) -> String {
    let l = s.to_lowercase();
    l.strip_prefix("the ").map(str::to_string).unwrap_or(l)
}

/// An album's songs in order: disc, track, then name.
pub fn album_order(a: &Media, b: &Media) -> std::cmp::Ordering {
    (a.meta.disc, a.meta.track, sort_key(&a.title())).cmp(&(b.meta.disc, b.meta.track, sort_key(&b.title())))
}

pub fn albums(songs: &[Media]) -> Vec<Album> {
    let mut map: BTreeMap<String, Album> = BTreeMap::new();
    for s in songs {
        let a = map.entry(s.album_key()).or_insert_with(|| Album { key: s.album_key(), name: s.album_name(), artist: s.artist_name(), year: None, art: None, songs: vec![] });
        if a.art.is_none() {
            a.art = s.meta.art.clone();
        }
        if a.year.is_none() {
            a.year = s.meta.year;
        }
        a.songs.push(s.clone());
    }
    let mut v: Vec<Album> = map.into_values().collect();
    for a in v.iter_mut() {
        a.songs.sort_by(album_order);
    }
    v.sort_by_key(|a| (sort_key(&a.name), sort_key(&a.artist)));
    v
}

fn groups(songs: &[Media], name: impl Fn(&Media) -> String) -> Vec<Group> {
    let mut map: BTreeMap<String, Group> = BTreeMap::new();
    for s in songs {
        let n = name(s);
        let g = map.entry(sort_key(&n)).or_insert_with(|| Group { name: n, albums: 0, songs: vec![], art: None });
        if g.art.is_none() {
            g.art = s.meta.art.clone();
        }
        g.songs.push(s.clone());
    }
    let mut v: Vec<Group> = map.into_values().collect();
    for g in v.iter_mut() {
        g.songs.sort_by(|a, b| (sort_key(&a.album_name()), a.meta.disc, a.meta.track).cmp(&(sort_key(&b.album_name()), b.meta.disc, b.meta.track)));
        g.albums = g.songs.iter().map(|s| s.album_key()).collect::<HashSet<_>>().len();
    }
    v
}

pub fn artists(songs: &[Media]) -> Vec<Group> {
    groups(songs, Media::artist_name)
}

pub fn genres(songs: &[Media]) -> Vec<Group> {
    groups(songs, Media::genre_name)
}

/// Videos by folder: (folder, its videos), folders by name.
pub fn video_folders(videos: &[Media]) -> Vec<(PathBuf, Vec<Media>)> {
    let mut map: BTreeMap<PathBuf, Vec<Media>> = BTreeMap::new();
    for v in videos {
        map.entry(v.folder()).or_default().push(v.clone());
    }
    let mut out: Vec<(PathBuf, Vec<Media>)> = map.into_iter().collect();
    out.sort_by_key(|(p, _)| sort_key(&p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
    out
}

/// Sorts videos as chosen in the Videos tab.
pub fn sort_videos(v: &mut [Media], by: &str, desc: bool) {
    match by {
        "name" => v.sort_by_key(|m| sort_key(&m.title())),
        "length" => v.sort_by_key(|m| m.meta.duration_ms),
        "size" => v.sort_by_key(|m| m.size),
        _ => v.sort_by_key(|m| m.mtime),
    }
    if desc {
        v.reverse();
    }
}

pub fn sort_songs(v: &mut [Media], by: &str) {
    match by {
        "artist" => v.sort_by_key(|m| (sort_key(&m.artist_name()), sort_key(&m.album_name()), m.meta.disc, m.meta.track)),
        "album" => v.sort_by(|a, b| sort_key(&a.album_name()).cmp(&sort_key(&b.album_name())).then(album_order(a, b))),
        "date" => v.sort_by_key(|m| std::cmp::Reverse(m.mtime)),
        "length" => v.sort_by_key(|m| m.meta.duration_ms),
        _ => v.sort_by_key(|m| sort_key(&m.title())),
    }
}

/// Matches a search: every word somewhere in the title, artist, album or file name.
pub fn matches(m: &Media, query: &str) -> bool {
    let hay = format!("{} {} {} {} {}", m.title(), m.meta.artist.as_deref().unwrap_or(""), m.meta.album_artist.as_deref().unwrap_or(""), m.meta.album.as_deref().unwrap_or(""), m.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| hay.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_and_groups() {
        let d = std::env::temp_dir().join(format!("reelctrl-lib-{}", std::process::id()));
        std::fs::create_dir_all(d.join("A/.hidden")).unwrap();
        std::fs::create_dir_all(d.join("B")).unwrap();
        std::fs::create_dir_all(d.join("C")).unwrap();
        for f in ["A/one.mkv", "A/two.MP3", "A/.hidden/x.mp4", "A/notes.txt", "B/three.flac", "C/four.mp4", "C/.nomedia"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let mut found: Vec<String> = walk(&[d.clone(), d.join("A")]).into_iter().map(|(p, _, _, _)| p.file_name().unwrap().to_string_lossy().to_string()).collect();
        found.sort();
        assert_eq!(found, vec!["one.mkv", "three.flac", "two.MP3"]);
        std::fs::remove_dir_all(&d).ok();
        let song = |title: &str, artist: &str, album: &str, track: u32| Media {
            uri: format!("file:///{title}"),
            path: PathBuf::from(format!("/m/{title}.mp3")),
            kind: Kind::Audio,
            size: 1,
            mtime: 0,
            meta: Meta { title: Some(title.into()), artist: Some(artist.into()), album: Some(album.into()), track, ..Default::default() },
            read: true,
        };
        let songs = vec![song("b", "The Band", "First", 2), song("a", "The Band", "First", 1), song("c", "Solo", "Other", 1)];
        let al = albums(&songs);
        assert_eq!(al.len(), 2);
        assert_eq!(al[0].name, "First");
        assert_eq!(al[0].songs[0].title(), "a");
        let ar = artists(&songs);
        assert_eq!(ar[0].name, "The Band");
        assert_eq!(ar[0].albums, 1);
        assert!(matches(&songs[2], "solo oth"));
    }
}
