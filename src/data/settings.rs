// SPDX-License-Identifier: GPL-3.0-only
//! ReelCtrl's settings, in ~/.config/reelctrl/settings.json. Every field has a default, so a file
//! from an older or newer version loads what it can.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::data::paths;

/// Seconds away before the app lock asks again; -1 = only when the app restarts.
pub const LOCK_TIMEOUTS: [i64; 6] = [0, 60, 300, 900, 3600, -1];
pub const LOCK_NAMES: [&str; 6] = ["IMMEDIATELY", "MINUTE_1", "MINUTES_5", "MINUTES_15", "HOUR_1", "RESTART"];
/// Double-tap and arrow-key jumps, in seconds.
pub const SEEK_STEPS: [u32; 4] = [5, 10, 20, 30];
/// Text subtitle sizes, percent of normal.
pub const SUBTITLE_SIZES: [u32; 6] = [75, 100, 125, 150, 175, 200];
/// Subtitle colours: name and RGB.
pub const SUBTITLE_COLOURS: [(&str, u32); 5] = [("white", 0xFFFFFF), ("yellow", 0xFFEB3B), ("green", 0x69F0AE), ("cyan", 0x80DEEA), ("grey", 0xBDBDBD)];
/// The ten bands of the equalizer (GStreamer's equalizer-10bands), Hz.
pub const EQ_BANDS: [u32; 10] = [29, 59, 119, 237, 474, 947, 1889, 3770, 7523, 15011];

/// A network place in Browse (a GVfs address such as smb://nas/films).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Place {
    pub name: String,
    pub uri: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    // Library
    /// The Videos folder (XDG) is in the library.
    pub use_videos_folder: bool,
    /// The Music folder (XDG) is in the library.
    pub use_music_folder: bool,
    /// More folders, for both videos and music.
    pub extra_folders: Vec<String>,
    /// Videos as a grid of thumbnails or a list.
    pub video_grid: bool,
    /// Videos grouped by folder.
    pub video_folders: bool,
    /// name, date, length or size.
    pub video_sort: String,
    pub video_sort_desc: bool,
    /// name, artist, album, date or length.
    pub song_sort: String,
    /// The Audio tab's part: artists, albums, songs or genres.
    pub audio_view: String,
    // Playback
    pub resume_video: bool,
    /// Audio files of ten minutes and longer (audio books, podcasts) carry on where you left off.
    pub resume_audio: bool,
    pub history: bool,
    /// The next item of the folder, album or playlist plays after this one.
    pub autoplay_next: bool,
    /// Leaving the video player: false stops, true carries on as audio in the background.
    pub background_video: bool,
    pub hardware_decoding: bool,
    /// A small technical playback log in ~/.local/state/reelctrl (for bug reports); off by default.
    pub playback_diagnostics: bool,
    pub keep_screen_on: bool,
    // Gestures
    pub seek_step: u32,
    pub gesture_volume: bool,
    pub gesture_brightness: bool,
    pub gesture_seek: bool,
    pub double_tap_seek: bool,
    pub pinch_zoom: bool,
    /// The volume can go up to 200 %.
    pub volume_boost: bool,
    // Subtitles and languages
    pub subtitle_size: u32,
    pub subtitle_colour: String,
    /// Subtitle files next to a video with the same name load with it.
    pub subtitles_autoload: bool,
    /// Preferred languages (ISO 639 codes, "" = the file's default).
    pub subtitle_language: String,
    pub audio_language: String,
    // Equalizer
    pub eq_on: bool,
    pub eq_preset: String,
    pub eq_bands: Vec<f64>,
    pub eq_preamp: f64,
    // Network
    pub recent_streams: Vec<String>,
    /// What those streams called themselves (by address).
    pub recent_names: std::collections::BTreeMap<String, String>,
    pub places: Vec<Place>,
    // Look and privacy
    /// System, Light, Dark or Black.
    pub theme: String,
    pub wallpaper_colour: bool,
    pub reduce_transparency: bool,
    pub lock_timeout: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            use_videos_folder: true,
            use_music_folder: true,
            extra_folders: vec![],
            video_grid: true,
            video_folders: false,
            video_sort: "date".into(),
            video_sort_desc: true,
            song_sort: "name".into(),
            audio_view: "artists".into(),
            resume_video: true,
            resume_audio: true,
            history: true,
            autoplay_next: true,
            background_video: false,
            hardware_decoding: true,
            playback_diagnostics: false,
            keep_screen_on: true,
            seek_step: 10,
            gesture_volume: true,
            gesture_brightness: true,
            gesture_seek: true,
            double_tap_seek: true,
            pinch_zoom: true,
            volume_boost: false,
            subtitle_size: 100,
            subtitle_colour: "white".into(),
            subtitles_autoload: true,
            subtitle_language: String::new(),
            audio_language: String::new(),
            eq_on: false,
            eq_preset: "flat".into(),
            eq_bands: vec![0.0; 10],
            eq_preamp: 0.0,
            recent_streams: vec![],
            recent_names: Default::default(),
            places: vec![],
            theme: "system".into(),
            wallpaper_colour: true,
            reduce_transparency: false,
            lock_timeout: 0,
        }
    }
}

static CACHE: Mutex<Option<Settings>> = Mutex::new(None);

pub fn path() -> std::path::PathBuf {
    paths::config_dir().join("settings.json")
}

pub fn clean(mut s: Settings) -> Settings {
    if !SEEK_STEPS.contains(&s.seek_step) {
        s.seek_step = 10;
    }
    if !SUBTITLE_SIZES.contains(&s.subtitle_size) {
        s.subtitle_size = 100;
    }
    if !SUBTITLE_COLOURS.iter().any(|(n, _)| *n == s.subtitle_colour) {
        s.subtitle_colour = "white".into();
    }
    if !LOCK_TIMEOUTS.contains(&s.lock_timeout) {
        s.lock_timeout = 0;
    }
    if !["name", "date", "length", "size"].contains(&s.video_sort.as_str()) {
        s.video_sort = "date".into();
    }
    if !["name", "artist", "album", "date", "length"].contains(&s.song_sort.as_str()) {
        s.song_sort = "name".into();
    }
    if !["artists", "albums", "songs", "genres"].contains(&s.audio_view.as_str()) {
        s.audio_view = "artists".into();
    }
    s.eq_bands.resize(10, 0.0);
    for b in s.eq_bands.iter_mut() {
        *b = b.clamp(-24.0, 12.0);
    }
    s.eq_preamp = s.eq_preamp.clamp(-20.0, 20.0);
    s.recent_streams.truncate(20);
    let recent = &s.recent_streams;
    s.recent_names.retain(|u, _| recent.contains(u));
    let mut seen = std::collections::HashSet::new();
    s.extra_folders.retain(|f| seen.insert(f.clone()));
    s
}

pub fn load() -> Settings {
    let mut c = CACHE.lock().unwrap();
    if let Some(s) = c.as_ref() {
        return s.clone();
    }
    let s: Settings = crate::intact::load(&path());
    let s = clean(s);
    *c = Some(s.clone());
    s
}

/// Saves a change; returns the settings after it. A failing disk drops the change from the file (which is said,
/// saved.rs) but never closes the app.
pub fn update(f: impl FnOnce(&mut Settings)) -> Settings {
    change(f).0
}

/// As [update], and whether it was saved.
pub fn change(f: impl FnOnce(&mut Settings)) -> (Settings, bool) {
    let mut s = load();
    f(&mut s);
    let s = clean(s);
    *CACHE.lock().unwrap() = Some(s.clone());
    let ok = crate::saved::json(&s, |b| crate::intact::write(&path(), b));
    (s, ok)
}

/// Remembers what a stream in "Recent streams" calls itself (another one isn't kept: see [clean]).
pub fn name_stream(url: &str, name: &str) {
    let s = load();
    if s.recent_streams.iter().any(|u| u == url) && s.recent_names.get(url).map(String::as_str) != Some(name) {
        update(|s| {
            s.recent_names.insert(url.to_string(), name.to_string());
        });
    }
}

/// Back to the defaults ("Forgot PIN?"). False: the old ones are still there.
pub fn reset() -> bool {
    if !erase(&path()) {
        return false;
    }
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Settings::default());
    true
}

/// [file] and what was set aside of it are off the disk. False: something is still there.
fn erase(file: &std::path::Path) -> bool {
    let gone = std::fs::remove_file(file).is_ok() || file.symlink_metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    gone && file.parent().is_none_or(crate::intact::forget)
}

pub fn lock_name(seconds: i64) -> &'static str {
    LOCK_TIMEOUTS.iter().position(|x| *x == seconds).map(|i| LOCK_NAMES[i]).unwrap_or("IMMEDIATELY")
}

pub fn lock_from_name(n: &str) -> Option<i64> {
    LOCK_NAMES.iter().position(|x| *x == n).map(|i| LOCK_TIMEOUTS[i])
}

pub fn subtitle_rgb(name: &str) -> u32 {
    SUBTITLE_COLOURS.iter().find(|(n, _)| *n == name).map(|(_, c)| *c).unwrap_or(0xFFFFFF)
}

/// Equalizer presets (the same curves as VLC's, capped at +12 dB), in dB per band.
pub const EQ_PRESETS: [(&str, [f64; 10]); 18] = [
    ("flat", [0.0; 10]),
    ("classical", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -7.2, -7.2, -7.2, -9.6]),
    ("club", [0.0, 0.0, 8.0, 5.6, 5.6, 5.6, 3.2, 0.0, 0.0, 0.0]),
    ("dance", [9.6, 7.2, 2.4, 0.0, 0.0, -5.6, -7.2, -7.2, 0.0, 0.0]),
    ("bass", [-8.0, 9.6, 9.6, 5.6, 1.6, -4.0, -8.0, -10.4, -11.2, -11.2]),
    ("bass_treble", [7.2, 5.6, 0.0, -7.2, -4.8, 1.6, 8.0, 11.2, 12.0, 12.0]),
    ("treble", [-9.6, -9.6, -9.6, -4.0, 2.4, 11.2, 12.0, 12.0, 12.0, 12.0]),
    ("headphones", [4.8, 11.2, 5.6, -3.2, -2.4, 1.6, 4.8, 9.6, 12.0, 12.0]),
    ("hall", [10.4, 10.4, 5.6, 5.6, 0.0, -4.8, -4.8, -4.8, 0.0, 0.0]),
    ("live", [-4.8, 0.0, 4.0, 5.6, 5.6, 5.6, 4.0, 2.4, 2.4, 2.4]),
    ("party", [7.2, 7.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 7.2, 7.2]),
    ("pop", [-1.6, 4.8, 7.2, 8.0, 5.6, 0.0, -2.4, -2.4, -1.6, -1.6]),
    ("reggae", [0.0, 0.0, 0.0, -5.6, 0.0, 6.4, 6.4, 0.0, 0.0, 0.0]),
    ("rock", [8.0, 4.8, -5.6, -8.0, -3.2, 4.0, 8.8, 11.2, 11.2, 11.2]),
    ("ska", [-2.4, -4.8, -4.0, 0.0, 4.0, 5.6, 8.8, 9.6, 11.2, 9.6]),
    ("soft", [4.8, 1.6, 0.0, -2.4, 0.0, 4.0, 8.0, 9.6, 11.2, 12.0]),
    ("soft_rock", [4.0, 4.0, 2.4, 0.0, -4.0, -5.6, -3.2, 0.0, 2.4, 8.8]),
    ("techno", [8.0, 5.6, 0.0, -5.6, -4.8, 0.0, 8.0, 9.6, 9.6, 8.8]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_that_cannot_be_deleted_are_told() {
        // (Root may do everything: this thread becomes a user without rights.)
        unsafe extern "C" {
            fn setfsuid(uid: u32) -> i32;
        }
        unsafe { setfsuid(65534) };
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("reset-reel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("settings.json");
        std::fs::write(&f, "{}").unwrap();
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o500)).unwrap();
        assert!(std::fs::write(d.join("x"), "x").is_err(), "the folder can be written, so this proves nothing");
        assert!(!erase(&f));
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(erase(&f) && !f.exists());
        // Nothing there is fine too.
        assert!(erase(&f));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cleans_bad_values() {
        let s = Settings { seek_step: 7, eq_bands: vec![40.0], video_sort: "x".into(), ..Default::default() };
        let s = clean(s);
        assert_eq!(s.seek_step, 10);
        assert_eq!(s.eq_bands.len(), 10);
        assert_eq!(s.eq_bands[0], 12.0);
        assert_eq!(s.video_sort, "date");
        let back: Settings = serde_json::from_str(r#"{"seekStep":20,"unknown":1}"#).unwrap();
        assert_eq!(back.seek_step, 20);
        assert!(back.resume_video);
    }
}
