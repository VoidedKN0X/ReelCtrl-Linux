// SPDX-License-Identifier: GPL-3.0-only
//! The app lock (LockVault.kt, AppLock.kt): an app PIN of its own, separate from the phone's.
//!
//! - A random 32-byte lock key proves the PIN (AES-256-GCM). It is kept in the keyring wrapped
//!   with a key stretched from the PIN (600,000 rounds of PBKDF2-SHA256), and only exists in memory
//!   while ReelCtrl is unlocked. The PIN itself is never stored.
//! - Fingerprint unlock (fprintd) releases a second copy of the lock key kept in the keyring; the
//!   PIN is still needed after the phone restarts and at least every 72 hours.
//! - Wrong PINs: after 5 tries a wait of 30 seconds, doubling up to 15 minutes. The wait is measured
//!   on the monotonic clock and survives restarting the app or the phone.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use aes_gcm::aead::{Aead, KeyInit};
use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};

pub const PIN_MIN: usize = 6;
pub const PIN_MAX: usize = 12;
const ROUNDS: u32 = 600_000;
const MAX_TRIES: u32 = 5;
const PIN_EVERY_S: i64 = 72 * 3600;

static KEY: Mutex<Option<[u8; 32]>> = Mutex::new(None);
/// The lock screen is showing (or should): requests wait, nothing is sent.
static LOCKED: AtomicBool = AtomicBool::new(false);
static LEFT_AT: AtomicI64 = AtomicI64::new(0);
static EXPECT_RETURN: AtomicI64 = AtomicI64::new(0);
static UNLOCKED_ONCE: AtomicBool = AtomicBool::new(false);
/// The keyring knows of a lock (see [reconcile]): the lock is on even when lock.json is gone.
static MARKED: AtomicBool = AtomicBool::new(false);

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

fn now_s() -> i64 {
    gtk::glib::monotonic_time() / 1_000_000
}

fn boot_id() -> String {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().to_string()
}

async fn kr_get(kind: &str) -> Result<Option<Vec<u8>>, ()> {
    crate::data::keys::get(kind).await
}

async fn kr_put(kind: &str, label: &str, value: Vec<u8>) -> bool {
    crate::data::keys::put(kind, label, value).await
}

async fn kr_delete(kind: &str) -> bool {
    crate::data::keys::delete(kind).await
}

fn aes_seal(key: &[u8; 32], plain: &[u8]) -> Vec<u8> {
    let c = aes_gcm::Aes256Gcm::new_from_slice(key).expect("key");
    let mut iv = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut iv);
    let nonce = aes_gcm::Nonce::try_from(&iv[..]).expect("nonce");
    let mut out = iv.to_vec();
    out.extend(c.encrypt(&nonce, plain).expect("encrypt"));
    out
}

fn aes_open(key: &[u8; 32], data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 28 {
        return None;
    }
    let c = aes_gcm::Aes256Gcm::new_from_slice(key).ok()?;
    let nonce = aes_gcm::Nonce::try_from(&data[..12]).ok()?;
    c.decrypt(&nonce, &data[12..]).ok()
}


fn kek(pin: &str, salt: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(pin.as_bytes(), salt, ROUNDS, &mut out);
    out
}

#[derive(Serialize, Deserialize, Default)]
struct VaultFile {
    salt: String,
    wrapped: String,
    pin_len: usize,
}

// ---------- State on disk (not secret) ----------

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct LockState {
    failed: u32,
    lockout_remaining_s: i64,
    lockout_base_s: i64,
    lockout_boot: String,
    pin_used_s: i64,
    pin_used_boot: String,
    #[serde(default)]
    app_lock: bool,
    #[serde(default)]
    fingerprint: bool,
}

/// The lock's own switches (kept with its state, not in the exportable settings file).
struct LockPrefs {
    app_lock: bool,
    app_lock_fingerprint: bool,
    /// Seconds away before locking again; -1 = only when the app restarts.
    lock_timeout: i64,
}

fn prefs_load() -> LockPrefs {
    let s = load_state();
    LockPrefs { app_lock: s.app_lock, app_lock_fingerprint: s.fingerprint, lock_timeout: crate::data::settings::load().lock_timeout }
}

fn prefs_save(p: &LockPrefs) {
    let mut s = load_state();
    s.app_lock = p.app_lock;
    s.fingerprint = p.app_lock_fingerprint;
    save_state(&s);
}

/// Fingerprint unlock is on.
pub fn fingerprint_enabled() -> bool {
    prefs_load().app_lock_fingerprint
}

fn state_path() -> std::path::PathBuf {
    crate::data::paths::files_dir().join("lock.json")
}
fn load_state() -> LockState {
    std::fs::read(state_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn save_state(s: &LockState) {
    let p = state_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // Only for you (0600), through a temporary file and a rename.
    let _ = crate::data::paths::write_atomic(&p, &serde_json::to_vec(s).unwrap_or_default());
}

/// Writes the keyring's copy of the lock state (that a lock is set, the wrong-PIN count and wait).
async fn save_mark() {
    let st = load_state();
    let m = crate::data::guard::Mark { on: true, failed: st.failed, wait_ms: st.lockout_remaining_s.max(0) * 1000 };
    if kr_put("lock-mark", "App lock state", crate::data::guard::mark_bytes(&m)).await {
        MARKED.store(true, Ordering::SeqCst);
    }
}

/// What [reconcile] takes from the keyring's copy: whether the lock comes back on although the
/// file says off, and the wrong-PIN count and wait (seconds) that hold: the larger of each.
fn merge_mark(file_on: bool, failed: u32, wait_s: i64, m: &crate::data::guard::Mark) -> (bool, u32, i64) {
    (m.on && !file_on, failed.max(m.failed), wait_s.max(m.wait_ms / 1000))
}

/// Call once at start: brings lock.json and the
/// keyring's copy in line. A lock the keyring knows of stays on when lock.json was deleted, and the
/// larger wrong-PIN count and wait win, so deleting the file neither turns the lock off nor resets
/// the wait. A lock set by a release before this is written to the keyring here. With a keyring
/// that doesn't answer, lock.json is what counts, and nothing is written. True when it turned a lock back on.
pub async fn reconcile() -> bool {
    let mut st = load_state();
    let Ok(mark) = kr_get("lock-mark").await else { return false };
    match mark.map(|b| crate::data::guard::mark_from(&b).unwrap_or_default()) {
        Some((m, again)) if m.on => {
            MARKED.store(true, Ordering::SeqCst);
            let (back_on, failed, wait) = merge_mark(st.app_lock, st.failed, st.lockout_remaining_s.max(0), &m);
            if back_on || failed > st.failed || wait > st.lockout_remaining_s.max(0) {
                if wait > st.lockout_remaining_s.max(0) {
                    st.lockout_remaining_s = wait;
                    st.lockout_base_s = now_s();
                    st.lockout_boot = boot_id();
                }
                st.failed = failed;
                st.app_lock = true;
                save_state(&st);
            }
            if again {
                save_mark().await;
            }
            back_on
        }
        None if st.app_lock => {
            save_mark().await;
            false
        }
        _ => false,
    }
}

// ---------- Public API ----------

pub fn enabled() -> bool {
    prefs_load().app_lock || MARKED.load(Ordering::SeqCst)
}

pub fn is_open() -> bool {
    KEY.lock().unwrap().is_some()
}

/// ReelCtrl is locked: the lock screen shows.
pub fn is_locked() -> bool {
    LOCKED.load(Ordering::SeqCst)
}

/// Too obvious PINs (all the same digit, or a run like 123456) are refused.
pub fn too_easy(pin: &str) -> bool {
    let distinct: std::collections::HashSet<char> = pin.chars().collect();
    distinct.len() == 1 || "0123456789012".contains(pin) || "9876543210987".contains(pin)
}

async fn store_pin(pin: &str, key: &[u8; 32]) -> bool {
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let p = pin.to_string();
    let k = tokio::task::spawn_blocking(move || kek(&p, &salt)).await.unwrap_or([0u8; 32]);
    let wrapped = aes_seal(&k, key);
    let file = VaultFile { salt: b64().encode(salt), wrapped: b64().encode(wrapped), pin_len: pin.len() };
    kr_put("lock", "ReelCtrl app lock", serde_json::to_vec(&file).unwrap_or_default()).await
}

/// Turns the app lock on with [pin].
pub async fn set_up(pin: String) -> bool {
    let mut key = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut key);
    if !store_pin(&pin, &key).await {
        return false;
    }
    *KEY.lock().unwrap() = Some(key);
    let mut p = prefs_load();
    p.app_lock = true;
    prefs_save(&p);
    mark_pin_used();
    save_mark().await;
    UNLOCKED_ONCE.store(true, Ordering::SeqCst);
    true
}

/// A new PIN for the same lock key (needs it open).
pub async fn change_pin(pin: String) -> bool {
    let Some(key) = *KEY.lock().unwrap() else { return false };
    let ok = store_pin(&pin, &key).await;
    if ok {
        mark_pin_used();
    }
    ok
}

/// Turns the app lock off (after the PIN was checked). False: the keyring didn't answer, and the lock
/// is still on. The mark goes first and the keys last: ended halfway, the PIN still opens the lock or
/// there is none.
pub async fn disable() -> bool {
    if !kr_delete("lock-mark").await {
        return false;
    }
    let mut p = prefs_load();
    p.app_lock = false;
    p.app_lock_fingerprint = false;
    prefs_save(&p);
    drop_key();
    MARKED.store(false, Ordering::SeqCst);
    LOCKED.store(false, Ordering::SeqCst);
    kr_delete("lock").await;
    kr_delete("lock-bio").await;
    true
}

/// The lock key leaves memory, overwritten first.
fn drop_key() {
    if let Some(mut k) = KEY.lock().unwrap().take() {
        crate::data::guard::wipe(&mut k);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PinResult {
    Ok,
    Wrong,
    LockedOut,
    /// The keyring didn't answer, so nothing was checked: not a wrong PIN, and not counted.
    NoKeyring,
    /// What the PIN is checked with is gone from the keyring: no PIN can be checked.
    KeyGone,
}

/// One PIN check at a time: a second try (say, Enter on a keyboard while the first is still being
/// checked) waits its turn, and then sees the wait a wrong PIN before it may have started.
static PIN_GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Checks [pin] (slow on purpose). Every try is counted before it's checked.
pub async fn unlock_with_pin(pin: String) -> PinResult {
    let _gate = PIN_GATE.lock().await;
    if lockout_remaining() > 0 {
        return PinResult::LockedOut;
    }
    // Read first: without it nothing can be checked, so nothing is counted either.
    let t0 = std::time::Instant::now();
    let dbg = hook_os!("REELCTRL_DEBUG").is_some();
    let file = match kr_get("lock").await {
        Ok(Some(b)) => serde_json::from_slice::<VaultFile>(&b).ok(),
        Ok(None) => None,
        Err(()) => return PinResult::NoKeyring,
    };
    let Some(file) = file else { return PinResult::KeyGone };
    if dbg {
        eprintln!("vault read in {:?}", t0.elapsed());
    }
    let (Ok(salt), Ok(wrapped)) = (b64().decode(&file.salt), b64().decode(&file.wrapped)) else { return PinResult::KeyGone };
    let mut st = load_state();
    st.failed += 1;
    let fails = st.failed;
    save_state(&st);
    let k = tokio::task::spawn_blocking(move || kek(&pin, &salt)).await.unwrap_or([0u8; 32]);
    if dbg {
        eprintln!("key derived after {:?}", t0.elapsed());
    }
    match aes_open(&k, &wrapped).and_then(|v| <[u8; 32]>::try_from(v.as_slice()).ok()) {
        Some(key) => {
            let mut st = load_state();
            let had_failed = st.failed > 1;
            st.failed = 0;
            st.app_lock = true;
            save_state(&st);
            *KEY.lock().unwrap() = Some(key);
            mark_pin_used();
            // The keyring's copy is written on the first unlock with this version and after wrong tries.
            if had_failed || !MARKED.load(Ordering::SeqCst) {
                save_mark().await;
            }
            crate::data::reset::cancel();
            PinResult::Ok
        }
        None => {
            if fails >= MAX_TRIES {
                let shift = ((fails - MAX_TRIES) / MAX_TRIES).min(5);
                start_lockout((30i64 << shift).min(900));
            }
            save_mark().await;
            PinResult::Wrong
        }
    }
}

fn mark_pin_used() {
    let mut st = load_state();
    st.pin_used_s = now_s();
    st.pin_used_boot = boot_id();
    save_state(&st);
}

/// The fingerprint may not be used now: after a restart, or 72 hours after the PIN was last used.
pub fn pin_required() -> bool {
    let st = load_state();
    st.pin_used_boot != boot_id() || now_s() - st.pin_used_s > PIN_EVERY_S
}

fn start_lockout(seconds: i64) {
    let mut st = load_state();
    st.lockout_remaining_s = seconds;
    st.lockout_base_s = now_s();
    st.lockout_boot = boot_id();
    save_state(&st);
}

/// Seconds of wrong-PIN wait left (0 when none). After a restart it continues from the last checkpoint.
pub fn lockout_remaining() -> i64 {
    let mut st = load_state();
    if st.lockout_remaining_s <= 0 {
        return 0;
    }
    let now = now_s();
    let rebooted = st.lockout_boot != boot_id() || now < st.lockout_base_s;
    let left = if rebooted { st.lockout_remaining_s } else { (st.lockout_remaining_s - (now - st.lockout_base_s)).max(0) };
    st.lockout_remaining_s = left;
    st.lockout_base_s = now;
    st.lockout_boot = boot_id();
    save_state(&st);
    left
}

/// Fingerprint unlock on: a copy of the lock key for fprintd to release.
pub async fn enable_fingerprint() -> bool {
    let Some(key) = *KEY.lock().unwrap() else { return false };
    if !kr_put("lock-bio", "ReelCtrl fingerprint unlock", key.to_vec()).await {
        return false;
    }
    let mut p = prefs_load();
    p.app_lock_fingerprint = true;
    prefs_save(&p);
    true
}

pub async fn disable_fingerprint() {
    kr_delete("lock-bio").await;
    let mut p = prefs_load();
    p.app_lock_fingerprint = false;
    prefs_save(&p);
}

/// After fprintd matched: opens the vault with the fingerprint copy.
pub async fn unlock_with_fingerprint() -> bool {
    if pin_required() || lockout_remaining() > 0 {
        return false;
    }
    let Ok(Some(v)) = kr_get("lock-bio").await else { return false };
    let Ok(key) = <[u8; 32]>::try_from(v.as_slice()) else { return false };
    *KEY.lock().unwrap() = Some(key);
    true
}

/// "Forgot PIN?": the vault and its copies go (the history, values and settings are removed by the caller).
/// False: the keyring didn't answer, and the lock is still on.
pub async fn reset() -> bool {
    if !kr_delete("lock-mark").await {
        return false;
    }
    drop_key();
    MARKED.store(false, Ordering::SeqCst);
    let _ = std::fs::remove_file(state_path());
    let mut p = prefs_load();
    p.app_lock = false;
    p.app_lock_fingerprint = false;
    prefs_save(&p);
    LOCKED.store(false, Ordering::SeqCst);
    kr_delete("lock").await;
    kr_delete("lock-bio").await;
    true
}

// ---------- Locking and unlocking the app ----------

/// Locks now: the key leaves memory.
pub fn lock() {
    if !enabled() {
        return;
    }
    LOCKED.store(true, Ordering::SeqCst);
    drop_key();
}

pub fn unlocked() {
    LOCKED.store(false, Ordering::SeqCst);
    LEFT_AT.store(0, Ordering::SeqCst);
    UNLOCKED_ONCE.store(true, Ordering::SeqCst);
}

/// Opening a link in the browser doesn't count as leaving, unless away for more than 5 minutes.
pub fn expect_return() {
    EXPECT_RETURN.store(now_s(), Ordering::SeqCst);
}

pub fn left_app() {
    LEFT_AT.store(now_s(), Ordering::SeqCst);
}

/// Whether the lock screen should show now (at start, or after the "Lock again" time away).
pub fn needs_unlock() -> bool {
    if !enabled() {
        return false;
    }
    if is_locked() || !UNLOCKED_ONCE.load(Ordering::SeqCst) || !is_open() {
        return true;
    }
    let left = LEFT_AT.load(Ordering::SeqCst);
    if left == 0 {
        return false;
    }
    let away = now_s() - left;
    let expected = EXPECT_RETURN.swap(0, Ordering::SeqCst);
    if expected > 0 && left - expected < 5 && away < 300 {
        LEFT_AT.store(0, Ordering::SeqCst);
        return false;
    }
    let timeout = prefs_load().lock_timeout;
    if timeout < 0 {
        return false;
    }
    away >= timeout
}

/// Fingerprint check through fprintd (net.reactivated.Fprint), when the phone has it.
pub async fn verify_fingerprint() -> bool {
    use gtk::gio;
    let Ok(conn) = gio::bus_get_future(gio::BusType::System).await else { return false };
    let Ok(dev) = conn
        .call_future(Some("net.reactivated.Fprint"), "/net/reactivated/Fprint/Manager", "net.reactivated.Fprint.Manager", "GetDefaultDevice", None, None, gio::DBusCallFlags::NONE, 5000)
        .await
    else {
        return false;
    };
    let Some((path,)) = dev.get::<(gtk::glib::variant::ObjectPath,)>() else { return false };
    let path = path.as_str().to_string();
    let iface = "net.reactivated.Fprint.Device";
    let user = gtk::glib::user_name().to_string_lossy().to_string();
    if conn.call_future(Some("net.reactivated.Fprint"), &path, iface, "Claim", Some(&(user,).into()), None, gio::DBusCallFlags::NONE, 5000).await.is_err() {
        return false;
    }
    let (tx, rx) = async_channel::bounded::<bool>(1);
    #[allow(deprecated)]
    let sub = conn.signal_subscribe(Some("net.reactivated.Fprint"), Some(iface), Some("VerifyStatus"), Some(&path), None, gio::DBusSignalFlags::NONE, move |_, _, _, _, _, params| {
        if let Some((result, done)) = params.get::<(String, bool)>() {
            if done || result == "verify-match" {
                let _ = tx.try_send(result == "verify-match");
            }
        }
    });
    let started = conn.call_future(Some("net.reactivated.Fprint"), &path, iface, "VerifyStart", Some(&("any",).into()), None, gio::DBusCallFlags::NONE, 5000).await.is_ok();
    let ok = if started {
        gtk::glib::future_with_timeout(std::time::Duration::from_secs(30), rx.recv()).await.ok().and_then(|r| r.ok()).unwrap_or(false)
    } else {
        false
    };
    #[allow(deprecated)]
    conn.signal_unsubscribe(sub);
    let _ = conn.call_future(Some("net.reactivated.Fprint"), &path, iface, "VerifyStop", None, None, gio::DBusCallFlags::NONE, 5000).await;
    let _ = conn.call_future(Some("net.reactivated.Fprint"), &path, iface, "Release", None, None, gio::DBusCallFlags::NONE, 5000).await;
    ok
}

/// Whether fprintd has a fingerprint reader with an enrolled finger for this user.
pub async fn fingerprint_available() -> bool {
    use gtk::gio;
    let Ok(conn) = gio::bus_get_future(gio::BusType::System).await else { return false };
    let Ok(dev) = conn
        .call_future(Some("net.reactivated.Fprint"), "/net/reactivated/Fprint/Manager", "net.reactivated.Fprint.Manager", "GetDefaultDevice", None, None, gio::DBusCallFlags::NONE, 3000)
        .await
    else {
        return false;
    };
    let Some((path,)) = dev.get::<(gtk::glib::variant::ObjectPath,)>() else { return false };
    let user = gtk::glib::user_name().to_string_lossy().to_string();
    conn.call_future(Some("net.reactivated.Fprint"), path.as_str(), "net.reactivated.Fprint.Device", "ListEnrolledFingers", Some(&(user,).into()), None, gio::DBusCallFlags::NONE, 3000)
        .await
        .ok()
        .and_then(|v| v.get::<(Vec<String>,)>())
        .map(|(f,)| !f.is_empty())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use crate::data::guard::Mark;

    #[test]
    fn the_keyring_copy_keeps_a_lock_and_its_wait() {
        // lock.json deleted: the lock comes back on, with the count and the wait the keyring kept.
        assert_eq!(super::merge_mark(false, 0, 0, &Mark { on: true, failed: 7, wait_ms: 60_000 }), (true, 7, 60));
        // Both there: nothing is turned on again, and the larger count and wait hold.
        assert_eq!(super::merge_mark(true, 3, 30, &Mark { on: true, failed: 1, wait_ms: 0 }), (false, 3, 30));
        // A lock that was turned off has no mark that is "on".
        assert!(!super::merge_mark(false, 0, 0, &Mark::default()).0);
    }
}
