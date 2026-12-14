// SPDX-License-Identifier: GPL-3.0-only
//! ReelCtrl as the phone's video and music player: the same defaults GNOME Settings' Default Apps
//! reads and sets (the user's mimeapps.list). Video is the default for video/x-ogm+ogg, Music for
//! audio/x-vorbis+ogg; choosing ReelCtrl sets it for every video (or audio) type it plays.

use gtk::gio;
use gtk::prelude::*;

use crate::media::mime::{AUDIO_TYPES, VIDEO_TYPES};

/// An installed app by its desktop entry id.
pub fn app(id: &str) -> Option<gio::AppInfo> {
    gio::AppInfo::all().into_iter().find(|a| a.id().is_some_and(|x| x == id))
}

fn my_id() -> String {
    format!("{}.desktop", crate::APP_ID)
}

fn probes(videos: bool) -> &'static [&'static str] {
    if videos { &["video/x-ogm+ogg", "video/mp4"] } else { &["audio/x-vorbis+ogg", "audio/mpeg"] }
}

/// Whether ReelCtrl opens videos (or music) by default now.
pub fn is_default(videos: bool) -> bool {
    let id = my_id();
    probes(videos).iter().any(|ty| gio::AppInfo::default_for_type(ty, false).and_then(|a| a.id()).is_some_and(|x| x == id))
}

/// Makes ReelCtrl the default for every video (or audio) type. False when its .desktop entry isn't installed.
pub fn make_default(videos: bool) -> bool {
    let Some(app) = app(&my_id()) else { return false };
    let list: &[&str] = if videos { &VIDEO_TYPES } else { &AUDIO_TYPES };
    let mut ok = true;
    for t in list.iter().chain(probes(videos).iter()) {
        ok &= app.set_as_default_for_type(t).is_ok();
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the desktop entry in a test data folder, ReelCtrl becomes the default in a test config
    /// folder (REELCTRL_TEST_LIB runs, which keep their environment to themselves).
    #[test]
    fn becomes_default() {
        if std::env::var("REELCTRL_TEST_LIB").is_err() {
            return;
        }
        let d = std::env::temp_dir().join(format!("reelctrl-mime-{}", std::process::id()));
        let apps = d.join("data/applications");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::create_dir_all(d.join("config")).unwrap();
        let entry = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/data/com.vknxworks.ReelCtrl.desktop")).unwrap().replace("Exec=reelctrl", "Exec=/bin/true");
        std::fs::write(apps.join("com.vknxworks.ReelCtrl.desktop"), entry).unwrap();
        unsafe {
            std::env::set_var("XDG_DATA_HOME", d.join("data"));
            std::env::set_var("XDG_CONFIG_HOME", d.join("config"));
        }
        assert!(!is_default(true));
        assert!(make_default(true));
        assert!(is_default(true));
        assert!(make_default(false));
        assert!(is_default(false));
        let list = std::fs::read_to_string(d.join("config/mimeapps.list")).unwrap();
        assert!(list.contains("video/x-matroska=com.vknxworks.ReelCtrl.desktop"));
        assert!(list.contains("audio/flac=com.vknxworks.ReelCtrl.desktop"));
        std::fs::remove_dir_all(&d).ok();
    }
}
