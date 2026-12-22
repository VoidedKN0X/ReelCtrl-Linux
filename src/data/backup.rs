// SPDX-License-Identifier: GPL-3.0-only
//! A ReelCtrl settings file: every switch and choice, the equalizer, library folders and network
//! places, never the PIN, the history, positions or recent streams. A file from an older or newer
//! version restores what it knows; "Lock again" only gets stricter.

use serde::{Deserialize, Serialize};

use crate::data::settings::{self, LOCK_TIMEOUTS, Settings};

pub const FORMAT: &str = "reelctrl-settings";
pub const VERSION: i32 = 1;
pub const MAX_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Backup {
    pub format: String,
    pub version: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock_timeout: Option<String>,
    /// The rest of the settings, as the settings file has them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<serde_json::Value>,
}

impl Default for Backup {
    fn default() -> Self {
        Backup { format: FORMAT.into(), version: VERSION, app_version: None, created_at: None, lock_timeout: None, settings: None }
    }
}

#[derive(Debug, PartialEq)]
pub enum BackupError {
    NotValid,
    TooNew,
}

pub fn export(s: &Settings, now: &str) -> String {
    let mut v = serde_json::to_value(s).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        // Not settings: what you streamed, and the lock's own timing (stored apart).
        o.remove("recentStreams");
        o.remove("recentNames");
        o.remove("lockTimeout");
    }
    let b = Backup { app_version: Some(env!("CARGO_PKG_VERSION").into()), created_at: Some(now.into()), lock_timeout: Some(settings::lock_name(s.lock_timeout).into()), settings: Some(v), ..Backup::default() };
    serde_json::to_string_pretty(&b).unwrap_or_default()
}

pub fn parse(text: &str) -> Result<Backup, BackupError> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|_| BackupError::NotValid)?;
    if v.get("format").and_then(|f| f.as_str()) != Some(FORMAT) {
        return Err(BackupError::NotValid);
    }
    let b: Backup = serde_json::from_value(v).map_err(|_| BackupError::NotValid)?;
    if b.version > VERSION {
        return Err(BackupError::TooNew);
    }
    Ok(b)
}

/// Whether `a` asks again at least as soon as `b` ("only after a restart" is the longest).
fn stricter(a: i64, b: i64) -> bool {
    let rank = |x: i64| LOCK_TIMEOUTS.iter().position(|y| *y == x).unwrap_or(0);
    rank(a) <= rank(b)
}

/// `b` restored over `cur`.
pub fn apply(b: &Backup, cur: &Settings) -> Settings {
    let mut base = serde_json::to_value(cur).unwrap_or_default();
    if let (Some(o), Some(serde_json::Value::Object(new))) = (base.as_object_mut(), &b.settings) {
        for (k, v) in new {
            if k != "recentStreams" && k != "recentNames" && k != "lockTimeout" {
                o.insert(k.clone(), v.clone());
            }
        }
    }
    let mut s: Settings = serde_json::from_value(base).unwrap_or_else(|_| cur.clone());
    s.recent_streams = cur.recent_streams.clone();
    s.recent_names = cur.recent_names.clone();
    s.lock_timeout = cur.lock_timeout;
    if let Some(t) = b.lock_timeout.as_deref().and_then(settings::lock_from_name) {
        if stricter(t, cur.lock_timeout) {
            s.lock_timeout = t;
        }
    }
    settings::clean(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_stricter_only() {
        let s = Settings { seek_step: 20, eq_on: true, lock_timeout: 300, recent_streams: vec!["http://x".into()], recent_names: [("http://x".to_string(), "Radio Example".to_string())].into(), ..Default::default() };
        let text = export(&s, "2026-01-02T10:00:00+01:00");
        assert!(!text.contains("http://x") && !text.contains("Radio Example"));
        let b = parse(&text).unwrap();
        let cur = Settings { lock_timeout: 60, ..Default::default() };
        let back = apply(&b, &cur);
        assert_eq!(back.seek_step, 20);
        assert!(back.eq_on);
        assert_eq!(back.lock_timeout, 60);
        assert_eq!(parse("{}"), Err(BackupError::NotValid));
        assert_eq!(parse(r#"{"format":"reelctrl-settings","version":2}"#), Err(BackupError::TooNew));
        let partial = parse(r#"{"format":"reelctrl-settings","version":1,"settings":{"seekStep":5,"bogus":3}}"#).unwrap();
        assert_eq!(apply(&partial, &Settings::default()).seek_step, 5);
    }
}
