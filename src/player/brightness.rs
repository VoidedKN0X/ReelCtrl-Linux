// SPDX-License-Identifier: GPL-3.0-only
//! Screen brightness for the player's left-side swipe, through logind (the session may set its own
//! backlight: org.freedesktop.login1.Session.SetBrightness, no root needed). The brightness from
//! before is put back when the player closes. Without a backlight (or logind), the player dims the
//! picture instead.

use std::cell::Cell;
use std::path::PathBuf;

use gtk::gio;

thread_local! {
    /// The brightness before the first swipe, to put back.
    static SAVED: Cell<Option<u32>> = const { Cell::new(None) };
}

fn device() -> Option<(String, PathBuf)> {
    let rd = std::fs::read_dir("/sys/class/backlight").ok()?;
    let mut list: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    list.sort();
    let p = list.into_iter().next()?;
    Some((p.file_name()?.to_string_lossy().to_string(), p))
}

fn read(p: &PathBuf, name: &str) -> Option<u32> {
    std::fs::read_to_string(p.join(name)).ok()?.trim().parse().ok()
}

/// The brightness now, 0..1, if there is a backlight.
pub fn get() -> Option<f64> {
    let (_, p) = device()?;
    let (cur, max) = (read(&p, "brightness")?, read(&p, "max_brightness")?);
    (max > 0).then(|| cur as f64 / max as f64)
}

fn set_raw(name: &str, value: u32) {
    let Ok(conn) = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE) else { return };
    conn.call(Some("org.freedesktop.login1"), "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session", "SetBrightness", Some(&("backlight", name, value).into()), None, gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE, |r| {
        if let Err(e) = r {
            if crate::debug_on() {
                eprintln!("reelctrl: brightness: {e}");
            }
        }
    });
}

/// Sets the brightness (0..1; never fully dark). False when there is no backlight to set.
pub fn set(level: f64) -> bool {
    let Some((name, p)) = device() else { return false };
    let Some(max) = read(&p, "max_brightness").filter(|m| *m > 0) else { return false };
    if SAVED.with(|s| s.get()).is_none() {
        SAVED.with(|s| s.set(read(&p, "brightness")));
    }
    let v = ((level.clamp(0.01, 1.0) * max as f64).round() as u32).max(1);
    set_raw(&name, v);
    true
}

/// Puts back the brightness from before the first swipe.
pub fn restore() {
    if let Some(v) = SAVED.with(|s| s.take()) {
        if let Some((name, _)) = device() {
            set_raw(&name, v);
        }
    }
}

