// SPDX-License-Identifier: GPL-3.0-only
//! Where you left off and what you played: one record per address (file or stream) with the
//! position, the length, whether it was played to the end and when it last played. The history is
//! the same records, newest first. Kept in ~/.local/share/reelctrl/progress.json.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::data::paths;

/// Positions closer than this to the start or the end aren't worth resuming from.
const NEAR_START_MS: i64 = 5_000;
/// Played to here (share of the length) counts as played.
const PLAYED_SHARE: f64 = 0.95;
const KEEP: usize = 500;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Record {
    pub uri: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    pub video: bool,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub played: bool,
    /// Last played (ms since 1970); 0 = never (only marked).
    pub last_ms: i64,
}

impl Record {
    /// The position to start from, if it's worth resuming.
    pub fn resume_at(&self) -> Option<i64> {
        (!self.played && self.position_ms > NEAR_START_MS && (self.duration_ms <= 0 || self.position_ms < self.duration_ms - NEAR_START_MS)).then_some(self.position_ms)
    }
    /// How far through (0..1), for progress bars.
    pub fn fraction(&self) -> f64 {
        if self.played {
            return 1.0;
        }
        if self.duration_ms <= 0 { 0.0 } else { (self.position_ms as f64 / self.duration_ms as f64).clamp(0.0, 1.0) }
    }
}

static DB: Mutex<Option<HashMap<String, Record>>> = Mutex::new(None);

fn path() -> std::path::PathBuf {
    paths::files_dir().join("progress.json")
}

fn with<T>(f: impl FnOnce(&mut HashMap<String, Record>) -> T) -> T {
    let mut g = DB.lock().unwrap();
    if g.is_none() {
        let list: Vec<Record> = std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        *g = Some(list.into_iter().map(|r| (r.uri.clone(), r)).collect());
    }
    f(g.as_mut().unwrap())
}

fn save(map: &HashMap<String, Record>) {
    let mut list: Vec<&Record> = map.values().collect();
    list.sort_by_key(|r| std::cmp::Reverse(r.last_ms));
    list.truncate(KEEP);
    let _ = paths::write_atomic(&path(), &serde_json::to_vec(&list).unwrap_or_default());
}

pub fn get(uri: &str) -> Option<Record> {
    with(|m| m.get(uri).cloned())
}

/// All records (for the library's progress bars and played marks).
pub fn all() -> HashMap<String, Record> {
    with(|m| m.clone())
}

/// Notes the position of something playing. `remember`: keep the position (else only the history).
pub fn note(uri: &str, title: &str, artist: Option<String>, video: bool, position_ms: i64, duration_ms: i64, remember: bool, history: bool) {
    if !remember && !history {
        return;
    }
    let tell = with(|m| {
        let new = !m.contains_key(uri);
        let r = m.entry(uri.to_string()).or_insert_with(|| Record { uri: uri.to_string(), ..Default::default() });
        let (was_played, was_resumable) = (r.played, r.resume_at().is_some());
        r.title = title.to_string();
        r.artist = artist;
        r.video = video;
        if duration_ms > 0 {
            r.duration_ms = duration_ms;
        }
        if remember {
            r.position_ms = position_ms.max(0);
            if r.duration_ms > 0 && position_ms as f64 >= r.duration_ms as f64 * PLAYED_SHARE {
                r.played = true;
                r.position_ms = 0;
            } else if position_ms > NEAR_START_MS {
                r.played = false;
            }
        }
        if history {
            r.last_ms = paths::now_ms();
        }
        // Screens only hear of it when it shows differently (not every few seconds of music).
        let tell = new || r.played != was_played || r.resume_at().is_some() != was_resumable || remember;
        save(m);
        tell
    });
    if tell {
        crate::events::send(crate::events::Event::Progress);
    }
}

/// Played to the end.
pub fn finished(uri: &str) {
    with(|m| {
        if let Some(r) = m.get_mut(uri) {
            r.played = true;
            r.position_ms = 0;
            save(m);
        }
    });
    crate::events::send(crate::events::Event::Progress);
}

/// "Mark as played" / "Mark as unplayed".
pub fn mark(uri: &str, title: &str, video: bool, played: bool) {
    with(|m| {
        let r = m.entry(uri.to_string()).or_insert_with(|| Record { uri: uri.to_string(), title: title.to_string(), video, ..Default::default() });
        r.played = played;
        r.position_ms = 0;
        save(m);
    });
    crate::events::send(crate::events::Event::Progress);
}

/// What was played, newest first.
pub fn history() -> Vec<Record> {
    let mut v: Vec<Record> = with(|m| m.values().filter(|r| r.last_ms > 0).cloned().collect());
    v.sort_by_key(|r| std::cmp::Reverse(r.last_ms));
    v
}

/// Videos with a position to carry on from, newest first.
pub fn continue_watching() -> Vec<Record> {
    history().into_iter().filter(|r| r.video && r.resume_at().is_some()).collect()
}

/// Forgets one entry of the history (and its position).
pub fn forget(uri: &str) {
    with(|m| {
        m.remove(uri);
        save(m);
    });
    crate::events::send(crate::events::Event::Progress);
}

/// "Clear history": the history and positions go, played marks stay.
pub fn clear_history() {
    with(|m| {
        m.retain(|_, r| r.played);
        for r in m.values_mut() {
            r.last_ms = 0;
            r.position_ms = 0;
        }
        save(m);
    });
    crate::events::send(crate::events::Event::Progress);
}

/// Everything goes ("Forgot PIN?").
pub fn reset() {
    with(|m| {
        m.clear();
        save(m);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_rules() {
        let mut r = Record { position_ms: 60_000, duration_ms: 600_000, ..Default::default() };
        assert_eq!(r.resume_at(), Some(60_000));
        r.position_ms = 3_000;
        assert_eq!(r.resume_at(), None);
        r.position_ms = 597_000;
        assert_eq!(r.resume_at(), None);
        r.position_ms = 100_000;
        r.played = true;
        assert_eq!(r.resume_at(), None);
        assert_eq!(r.fraction(), 1.0);
    }
}
