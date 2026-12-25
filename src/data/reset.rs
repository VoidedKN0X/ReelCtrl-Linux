// SPDX-License-Identifier: GPL-3.0-only
//! "Forgot PIN?": everything behind the lock goes first, the app lock last.
//!
//! That a reset has started is written down first, in a file that survives ReelCtrl being killed, and
//! ReelCtrl starts again: nothing of the old run (a player noting its position) can write
//! anything back. The erasing happens at that start, before a window shows, and is done again at the
//! next one if it was cut off. The lock is only taken off when everything is gone. Only ReelCtrl's
//! own folders are touched, never your videos and music.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::data::{guard, lock, paths, settings};

/// The last try left something behind (the lock screen says so).
static FAILED: AtomicBool = AtomicBool::new(false);

fn marker() -> PathBuf {
    paths::files_dir().join("reset-started")
}

/// Makes a new or removed file in [dir] survive a power cut.
fn sync_dir(dir: &Path) {
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
}

/// Test builds: CTRL_TEST_RESET_KILL=<step> ends the app at that step, with no chance to tidy up.
fn test_kill(step: &str) {
    if hook!("CTRL_TEST_RESET_KILL").as_deref() == Ok(step) {
        std::process::abort();
    }
}

/// Writes down that everything has to go, and starts ReelCtrl again to do it. Only returns when
/// that didn't work; nothing has changed then.
pub fn start() {
    if guard::write_private(&marker(), b"1").is_err() {
        return;
    }
    sync_dir(&paths::files_dir());
    test_kill("started");
    use std::os::unix::process::CommandExt;
    let _ = std::process::Command::new(exe()).exec();
    let _ = std::fs::remove_file(marker());
}

/// The right PIN was given after all: what's left stays.
pub fn cancel() {
    if marker().exists() {
        let _ = std::fs::remove_file(marker());
    }
    FAILED.store(false, Ordering::SeqCst);
}

pub fn failed() -> bool {
    FAILED.load(Ordering::SeqCst)
}

/// At the start, before anything else: finishes a reset that was started. Without one, nothing.
pub fn finish() {
    if !marker().exists() {
        return;
    }
    let ok = crate::rt::rt().block_on(async {
        if !erase().await {
            return false;
        }
        test_kill("erased");
        settings::reset() && lock::reset().await
    });
    if !ok {
        FAILED.store(true, Ordering::SeqCst);
        return;
    }
    crate::intact::forget(&paths::files_dir());
    test_kill("unlocked");
    let _ = std::fs::remove_file(marker());
    sync_dir(&paths::files_dir());
}

/// Deletes what is in [dir] except [keep]. True when nothing else is left.
fn empty(dir: &Path, keep: &[&str]) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else { return !dir.exists() };
    let mut ok = true;
    for e in rd.flatten() {
        if keep.iter().any(|k| e.file_name() == *k) {
            continue;
        }
        // (A link is removed itself, not what it points to.)
        let r = if e.file_type().is_ok_and(|t| t.is_dir()) { std::fs::remove_dir_all(e.path()) } else { std::fs::remove_file(e.path()) };
        ok &= r.is_ok();
    }
    sync_dir(dir);
    ok
}

/// History, positions, playlists, the library's index and its pictures. The lock's own state stays
/// until all of it is gone.
async fn erase() -> bool {
    empty(&paths::files_dir(), &["lock.json", "lock.json.copy", "lock.json.tries", "lock.json.writer", "reset-started"]) & empty(&paths::cache_dir(), &[])
}

/// This program, also while an update is replacing its file.
fn exe() -> String {
    let own = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    own.strip_suffix(" (deleted)").map(str::to_string).unwrap_or(own)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empties_but_keeps() {
        let d = std::env::temp_dir().join(format!("reelctrl-reset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("own/art")).unwrap();
        std::fs::create_dir_all(d.join("other")).unwrap();
        for f in ["own/lock.json", "own/art/a.bin", "own/x.json", "other/kept.txt"] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        std::os::unix::fs::symlink(d.join("other"), d.join("own/link")).unwrap();
        assert!(empty(&d.join("own"), &["lock.json"]));
        assert_eq!(std::fs::read_dir(d.join("own")).unwrap().count(), 1);
        assert!(d.join("other/kept.txt").exists(), "what a link points to stays");
        assert!(empty(&d.join("not-there"), &[]));
        let _ = std::fs::remove_dir_all(&d);
    }
}
