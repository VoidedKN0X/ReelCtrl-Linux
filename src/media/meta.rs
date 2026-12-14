// SPDX-License-Identifier: GPL-3.0-only
//! What a file holds (GstDiscoverer): length, picture size, the tags music players show (title,
//! artist, album, album artist, genre, track and disc number, year) and the album art, embedded or
//! as a cover picture in the folder. Art is kept once per album in ~/.cache/reelctrl/art.

use std::path::{Path, PathBuf};

use gst_pbutils::prelude::*;
use serde::{Deserialize, Serialize};

use super::thumbs::md5_hex;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Meta {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub track: u32,
    pub disc: u32,
    pub year: Option<i32>,
    pub duration_ms: i64,
    pub width: u32,
    pub height: u32,
    /// Has a picture track (an audio file with only cover art doesn't count).
    pub has_video: bool,
    pub art: Option<PathBuf>,
}

pub fn art_dir() -> PathBuf {
    crate::data::paths::cache_dir().join("art")
}

/// A cover picture in the folder (cover.jpg, folder.png, front.jpg, AlbumArt.jpg …).
pub fn folder_cover(dir: &Path) -> Option<PathBuf> {
    let names = ["cover", "folder", "front", "albumart", "album", "albumartsmall"];
    let rd = std::fs::read_dir(dir).ok()?;
    let mut best: Option<(usize, PathBuf)> = None;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_lowercase();
        let Some((stem, ext)) = name.rsplit_once('.') else { continue };
        if !matches!(ext, "jpg" | "jpeg" | "png" | "webp") {
            continue;
        }
        if let Some(rank) = names.iter().position(|n| stem == *n) {
            if best.as_ref().is_none_or(|(r, _)| rank < *r) {
                best = Some((rank, e.path()));
            }
        }
    }
    best.map(|(_, p)| p)
}

fn tag_str<'a, T: gst::tags::Tag<'a, TagType = &'a str>>(tags: &'a gst::TagListRef) -> Option<String> {
    tags.get::<T>().map(|v| v.get().trim().to_string()).filter(|s| !s.is_empty())
}

/// Reads `path` (blocking, up to 10 s; for worker threads).
pub fn read(path: &Path, audio: bool) -> Option<Meta> {
    if !super::video::init() {
        return None;
    }
    let d = gst_pbutils::Discoverer::new(gst::ClockTime::from_seconds(10)).ok()?;
    let info = d.discover_uri(&super::video::uri(path)).ok()?;
    let mut m = Meta { duration_ms: info.duration().map(|d| d.mseconds() as i64).unwrap_or(0), ..Default::default() };
    if let Some(v) = info.video_streams().into_iter().find(|v| !v.is_image()) {
        m.has_video = true;
        m.width = v.width();
        m.height = v.height();
        if let Some(tags) = v.tags() {
            if let Some(o) = tags.get::<gst::tags::ImageOrientation>() {
                if matches!(o.get(), "rotate-90" | "rotate-270" | "flip-rotate-90" | "flip-rotate-270") {
                    std::mem::swap(&mut m.width, &mut m.height);
                }
            }
        }
    }
    // All the tags, merged (the per-stream ones hold what matters for music).
    #[allow(deprecated)]
    let Some(tags) = info.tags() else { return Some(m) };
    let tags = tags.as_ref();
    m.title = tag_str::<gst::tags::Title>(tags);
    m.artist = tag_str::<gst::tags::Artist>(tags);
    m.album = tag_str::<gst::tags::Album>(tags);
    m.album_artist = tag_str::<gst::tags::AlbumArtist>(tags);
    m.genre = tag_str::<gst::tags::Genre>(tags);
    m.track = tags.get::<gst::tags::TrackNumber>().map(|v| v.get()).unwrap_or(0);
    m.disc = tags.get::<gst::tags::AlbumVolumeNumber>().map(|v| v.get()).unwrap_or(0);
    m.year = tags.get::<gst::tags::DateTime>().map(|v| v.get().year()).or_else(|| tags.get::<gst::tags::Date>().map(|v| v.get().year() as i32)).filter(|y| *y > 0);
    if audio {
        let key = format!("{}\u{1}{}", m.album_artist.as_deref().or(m.artist.as_deref()).unwrap_or(""), m.album.as_deref().unwrap_or(""));
        // Songs without an album each get their own picture.
        let key = if m.album.is_none() { path.to_string_lossy().to_string() } else { key };
        let base = art_dir().join(md5_hex(key.as_bytes()));
        for ext in ["jpg", "png"] {
            let p = base.with_extension(ext);
            if p.exists() {
                m.art = Some(p);
            }
        }
        if m.art.is_none() {
            let sample = tags.get::<gst::tags::Image>().map(|v| v.get().clone()).or_else(|| tags.get::<gst::tags::PreviewImage>().map(|v| v.get().clone()));
            if let Some(s) = sample {
                let png = s.caps().and_then(|c| c.structure(0).map(|st| st.name().as_str() == "image/png")).unwrap_or(false);
                if let Some(buf) = s.buffer().and_then(|b| b.map_readable().ok()) {
                    let p = base.with_extension(if png { "png" } else { "jpg" });
                    let _ = std::fs::create_dir_all(art_dir());
                    if std::fs::write(&p, buf.as_slice()).is_ok() {
                        m.art = Some(p);
                    }
                }
            }
        }
        if m.art.is_none() {
            m.art = path.parent().and_then(folder_cover);
        }
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads the synthetic test media (REELCTRL_TEST_MEDIA=folder with Music/ and Videos/).
    #[test]
    fn reads_tags() {
        let Ok(dir) = std::env::var("REELCTRL_TEST_MEDIA") else { return };
        let d = PathBuf::from(dir);
        unsafe { std::env::set_var("REELCTRL_DATA", std::env::temp_dir().join(format!("reelctrl-meta-{}", std::process::id()))) };
        let m = read(&d.join("Music/Aurora Ensemble/First Light/01 Dawn.mp3"), true).unwrap();
        assert_eq!(m.title.as_deref(), Some("Dawn"));
        assert_eq!(m.album.as_deref(), Some("First Light"));
        assert_eq!(m.track, 1);
        assert_eq!(m.year, Some(2024));
        assert!(m.art.as_ref().is_some_and(|a| a.exists()), "embedded art");
        let f = read(&d.join("Music/Aurora Ensemble/Night Songs/01 Moonrise.flac"), true).unwrap();
        assert!(f.art.as_ref().is_some_and(|a| a.ends_with("cover.jpg")), "folder cover");
        let e = read(&d.join("Music/Solo Pianist/Etude in E.m4a"), true).unwrap();
        assert!(e.art.is_some(), "m4a cover");
        let v = read(&d.join("Videos/Nature/Ocean waves.mkv"), false).unwrap();
        assert_eq!((v.width, v.height), (1920, 1080));
        assert!(v.duration_ms > 44_000);
        let _ = std::fs::remove_dir_all(crate::data::paths::cache_dir().parent().unwrap());
    }
}
