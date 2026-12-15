// SPDX-License-Identifier: GPL-3.0-only
//! Where ReelCtrl keeps things. Positions, history, playlists and the app lock's state live in
//! ~/.local/share/reelctrl (readable only by you); settings in ~/.config/reelctrl; thumbnails of
//! album art and the library's index in ~/.cache/reelctrl. REELCTRL_DATA points all of them
//! elsewhere (tests and checks on a device).

use std::path::{Path, PathBuf};

fn ensure(p: PathBuf) -> PathBuf {
    let _ = std::fs::create_dir_all(&p);
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700));
    p
}

/// Private app storage.
pub fn files_dir() -> PathBuf {
    if let Ok(d) = hook!("REELCTRL_DATA") {
        return ensure(PathBuf::from(d));
    }
    ensure(gtk::glib::user_data_dir().join("reelctrl"))
}

pub fn cache_dir() -> PathBuf {
    if let Ok(d) = hook!("REELCTRL_DATA") {
        return ensure(PathBuf::from(d).join("cache"));
    }
    ensure(gtk::glib::user_cache_dir().join("reelctrl"))
}

pub fn config_dir() -> PathBuf {
    if let Ok(d) = hook!("REELCTRL_DATA") {
        return ensure(PathBuf::from(d).join("config"));
    }
    ensure(gtk::glib::user_config_dir().join("reelctrl"))
}

/// Writes through a temporary file, a sync and a rename, so a crash never leaves half a file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_file_name(format!("{}.tmp", path.file_name().and_then(|n| n.to_str()).unwrap_or("file")));
    {
        // Only for you (the recents, places and history say what you read and watch).
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}
