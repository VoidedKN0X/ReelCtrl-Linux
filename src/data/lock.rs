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

use std::sync::{LazyLock, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use aes_gcm::aead::{Aead, KeyInit};
use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};

use crate::data::intact::Start;
use crate::data::lockstate::{Counter, LockFile, Record};

pub const PIN_MIN: usize = 6;
pub const PIN_MAX: usize = 12;
const ROUNDS: u32 = 600_000;
const MAX_TRIES: u32 = 5;
const PIN_EVERY_S: i64 = 72 * 3600;

static KEY: Mutex<Option<[u8; 32]>> = Mutex::new(None);
/// The lock screen is showing (or should): requests wait, nothing is sent.
static LOCKED: AtomicBool = AtomicBool::new(false);
static UNLOCKED_ONCE: AtomicBool = AtomicBool::new(false);
/// The keyring knows of the lock (see [reconcile]).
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
    /// The fingers enrolled when that was turned on (fprint::fingers): with others, only the PIN opens the app.
    #[serde(default)]
    fingers: String,
}

/// The lock's own switches (kept with its state, not in the exportable settings file).
struct LockPrefs {
    app_lock_fingerprint: bool,
    /// Seconds away before locking again; -1 = only when the app restarts.
    lock_timeout: i64,
}

fn prefs_load() -> LockPrefs {
    let s = FILE.state();
    LockPrefs { app_lock_fingerprint: s.fingerprint, lock_timeout: crate::data::settings::load().lock_timeout }
}

/// Fingerprint unlock is on.
pub fn fingerprint_enabled() -> bool {
    prefs_load().app_lock_fingerprint
}

/// The fingers that may open the app; empty until the first unlock with this version (a release before didn't note them).
pub fn known_fingers() -> String {
    FILE.state().fingers.clone()
}

impl Record for LockState {
    fn on(&self) -> Option<bool> {
        Some(self.app_lock)
    }
    fn turn_on(&mut self) {
        self.app_lock = true;
    }
    fn counter(&self) -> Counter {
        Counter { failed: self.failed, wait: self.lockout_remaining_s * 1000, base: self.lockout_base_s * 1000, boot: self.lockout_boot.clone() }
    }
    fn set_counter(&mut self, c: Counter) {
        (self.failed, self.lockout_remaining_s, self.lockout_base_s, self.lockout_boot) = (c.failed, (c.wait + 999) / 1000, c.base / 1000, c.boot);
    }
    fn pin_used(&mut self, now: i64, boot: String) {
        (self.pin_used_s, self.pin_used_boot) = (now / 1000, boot);
    }
}

/// lock.json (lockstate.rs).
static FILE: LazyLock<LockFile<LockState>> = LazyLock::new(|| {
    // Data from before: anything else in the app's folders.
    let others = |d: std::fs::ReadDir| d.flatten().any(|e| !e.file_name().to_string_lossy().starts_with("lock.json"));
    let used = [state_path().parent().map(|d| d.to_path_buf()), Some(crate::data::paths::config_dir())].into_iter().flatten().filter_map(|d| std::fs::read_dir(d).ok()).any(others);
    LockFile::new(state_path(), None, used, || gtk::glib::monotonic_time() / 1000, boot_id)
});

/// First of all at the start, before anything is written.
pub fn init() {
    LazyLock::force(&FILE);
}

/// The PIN was right, but that couldn't be written down (a full phone).
static UNSAVED: AtomicBool = AtomicBool::new(false);

/// True once after that, for the window that tells you.
pub fn take_unsaved() -> bool {
    UNSAVED.swap(false, Ordering::SeqCst)
}

/// The lock is off because its file was damaged and the keyring knew of no lock.
pub fn lost() -> bool {
    FILE.lost() && !enabled()
}

/// Which of the lock's two files that is, for the message.
pub fn lost_file() -> std::path::PathBuf {
    let p = state_path();
    if crate::intact::complete(&p) { p.with_file_name("lock.json.copy") } else { p }
}

fn state_path() -> std::path::PathBuf {
    crate::data::paths::files_dir().join("lock.json")
}
/// Writes the keyring's copy of the lock state (that a lock is set, the wrong-PIN count and wait).
async fn save_mark() {
    if kr_put("lock-mark", "App lock state", crate::data::guard::mark_bytes(&FILE.mark())).await {
        MARKED.store(true, Ordering::SeqCst);
    }
}

/// Call at the start, and again while [asking]: brings lock.json and the keyring's copy in line. A lock the
/// keyring knows of is on even when lock.json is gone, and the larger wrong-PIN count and wait win. A lock
/// set by a release before this is written to the keyring here. With a keyring that doesn't answer,
/// lock.json is what counts. True: the lock is on because of the keyring.
pub async fn reconcile() -> bool {
    let asked = asking();
    FILE.take_over();
    let Ok(raw) = kr_get("lock-mark").await else { return false };
    let read = raw.map(|b| crate::data::guard::mark_from(&b).unwrap_or_default());
    let (mark, again) = (read.as_ref().map(|(m, _)| m), read.as_ref().is_some_and(|(_, again)| *again));
    let marked = mark.is_some_and(|m| m.on);
    // Without a mark, what a PIN is checked with says that there is a lock (from before there was a mark).
    let mut pin_kept = false;
    if asked && !marked {
        match kr_get("lock").await {
            Ok(v) => pin_kept = v.is_some(),
            Err(()) => return false,
        }
    }
    let turned_on = FILE.settle(mark, pin_kept);
    if marked && !again {
        MARKED.store(true, Ordering::SeqCst);
    } else if FILE.status() == Start::Locked {
        save_mark().await;
    }
    turned_on
}

// ---------- Public API ----------

/// The lock is on, or it isn't known yet whether it is ([asking]).
pub fn enabled() -> bool {
    FILE.status() != Start::Open
}

/// The files can't say whether there is a lock: nothing of the app shows until the keyring has said it.
pub fn asking() -> bool {
    FILE.status() == Start::AskKeyring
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
    PIN_UNCLEAR.store(false, Ordering::SeqCst);
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let p = pin.to_string();
    let k = tokio::task::spawn_blocking(move || kek(&p, &salt)).await.unwrap_or([0u8; 32]);
    let wrapped = aes_seal(&k, key);
    let file = VaultFile { salt: b64().encode(salt), wrapped: b64().encode(wrapped), pin_len: pin.len() };
    let bytes = serde_json::to_vec(&file).unwrap_or_default();
    let saved = crate::data::keys::save("lock", "ReelCtrl app lock", bytes).await;
    PIN_UNCLEAR.store(saved == crate::data::guard::Saved::Unclear, Ordering::SeqCst);
    saved == crate::data::guard::Saved::Yes
}

/// The last new PIN: the keyring didn't say what came of it, so the old one or the new one may hold.
static PIN_UNCLEAR: AtomicBool = AtomicBool::new(false);

pub fn pin_unclear() -> bool {
    PIN_UNCLEAR.load(Ordering::SeqCst)
}

/// Turns the app lock on with [pin].
pub async fn set_up(pin: String) -> bool {
    // (Never over a lock that is on.)
    if enabled() {
        return false;
    }
    let mut key = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut key);
    if !store_pin(&pin, &key).await {
        return false;
    }
    // (Not written: the lock stays off.)
    if !FILE.by_pin(|_| {}) {
        kr_delete("lock").await;
        return false;
    }
    *KEY.lock().unwrap() = Some(key);
    save_mark().await;
    UNLOCKED_ONCE.store(true, Ordering::SeqCst);
    true
}

/// A new PIN for the same lock key (needs it open).
pub async fn change_pin(pin: String) -> bool {
    let Some(key) = *KEY.lock().unwrap() else { return false };
    let ok = store_pin(&pin, &key).await;
    if ok {
        FILE.by_pin(|_| {});
    }
    ok
}

/// Turns the app lock off (after the PIN was checked). False: the keyring didn't answer, and the lock
/// is still on. The mark goes first and the keys last: ended halfway, the PIN still opens the lock or
/// there is none.
pub async fn disable() -> bool {
    turn_off(|| true).await
}

/// The same for a request made when the app had been locked `at` times: when the lock came on meanwhile, it stays on.
#[must_use]
pub async fn disable_since(at: u32) -> bool {
    turn_off(move || locks() == at).await
}

async fn turn_off(still: impl Fn() -> bool) -> bool {
    if !kr_delete("lock-mark").await {
        return false;
    }
    // Test hook: REELCTRL_TEST_SLOW_OFF=4 makes it take that many seconds.
    #[cfg(feature = "testhooks")]
    slow("REELCTRL_TEST_SLOW_OFF").await;
    // (The keyring can take long to answer.)
    if !still() || !FILE.turn_off() {
        save_mark().await;
        return false;
    }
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
    /// The PIN was right, but the app locked while it was checked.
    Locked,
}

/// One PIN check at a time: a second try (say, Enter on a keyboard while the first is still being
/// checked) waits its turn, and then sees the wait a wrong PIN before it may have started.
static PIN_GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(feature = "testhooks")]
async fn slow(var: &str) {
    if let Some(s) = std::env::var(var).ok().and_then(|v| v.parse().ok()) {
        tokio::time::sleep(std::time::Duration::from_secs(s)).await;
    }
}

/// Checks [pin] (slow on purpose). Every try is counted before it's checked.
pub async fn unlock_with_pin(pin: String) -> PinResult {
    check_pin(pin, || true).await
}

/// The same for a question inside the app, made when it had been locked `at` times: the right PIN opens nothing when the
/// lock came on meanwhile.
pub async fn confirm_with_pin(pin: String, at: u32) -> PinResult {
    check_pin(pin, move || locks() == at).await
}

async fn check_pin(pin: String, still: impl Fn() -> bool) -> PinResult {
    let _gate = PIN_GATE.lock().await;
    if lockout_remaining() > 0 {
        return PinResult::LockedOut;
    }
    // Read first: without it nothing can be checked, so nothing is counted either.
    let t0 = std::time::Instant::now();
    let dbg = hook_os!("REELCTRL_DEBUG").is_some();
    // (Without the 15 s of keys.rs: every step has its own limit in guard.rs, and the question about the keyring's
    // password stays up for two minutes, so there is time to type it.)
    crate::data::guard::ask_again();
    let file = match crate::data::guard::keyring(crate::app_id(), "lock", crate::data::guard::Secret::Get).await {
        Ok(Some(b)) => serde_json::from_slice::<VaultFile>(&b).ok(),
        Ok(None) => None,
        Err(()) => return PinResult::NoKeyring,
    };
    let Some(file) = file else { return PinResult::KeyGone };
    if dbg {
        eprintln!("vault read in {:?}", t0.elapsed());
    }
    let (Ok(salt), Ok(wrapped)) = (b64().decode(&file.salt), b64().decode(&file.wrapped)) else { return PinResult::KeyGone };
    let (fails, counted) = FILE.count();
    let k = tokio::task::spawn_blocking(move || kek(&pin, &salt)).await.unwrap_or([0u8; 32]);
    if dbg {
        eprintln!("key derived after {:?}", t0.elapsed());
    }
    match aes_open(&k, &wrapped).and_then(|v| <[u8; 32]>::try_from(v.as_slice()).ok()) {
        Some(key) => {
            // Test hook: REELCTRL_TEST_SLOW_PIN=3 makes a check take that many seconds.
            #[cfg(feature = "testhooks")]
            slow("REELCTRL_TEST_SLOW_PIN").await;
            // (It opens also when nothing can be written.)
            UNSAVED.store(!FILE.by_pin(|_| {}), Ordering::SeqCst);
            let open = {
                let mut k = KEY.lock().unwrap();
                // (Asked while it is held: locking counts first and then takes the key away.)
                let still = still();
                if still {
                    *k = Some(key);
                }
                still
            };
            if !open {
                save_mark().await;
                return PinResult::Locked;
            }
            // The keyring's copy is written on the first unlock with this version and after wrong tries.
            if fails > 1 || !MARKED.load(Ordering::SeqCst) {
                save_mark().await;
            }
            crate::data::reset::cancel();
            PinResult::Ok
        }
        None => {
            let wait_s = if fails >= MAX_TRIES { (30i64 << ((fails - MAX_TRIES) / MAX_TRIES).min(5)).min(900) } else { 0 };
            FILE.wrong(wait_s * 1000, counted);
            save_mark().await;
            PinResult::Wrong
        }
    }
}

/// The fingerprint may not be used now: after a restart, or 72 hours after the PIN was last used.
pub fn pin_required() -> bool {
    let st = FILE.state();
    st.pin_used_boot != boot_id() || now_s() - st.pin_used_s > PIN_EVERY_S
}

/// Seconds of wrong-PIN wait left (0 when none). After a restart it continues from the last checkpoint.
pub fn lockout_remaining() -> i64 {
    (FILE.wait_left() + 999) / 1000
}

/// Fingerprint unlock on for exactly these `fingers`: a copy of the lock key for fprintd to release. Without an answer
/// about the fingers it stays off (an empty list would turn it off at the next lock).
pub async fn enable_fingerprint(fingers: Option<String>) -> bool {
    let Some(fingers) = fingers.filter(|f| !f.is_empty()) else { return false };
    let Some(key) = *KEY.lock().unwrap() else { return false };
    if !kr_put("lock-bio", "ReelCtrl fingerprint unlock", key.to_vec()).await {
        return false;
    }
    FILE.change(|s| (s.fingerprint, s.fingers) = (true, fingers.clone()))
}

/// Turned on with a release that didn't note the fingers: they are noted after an unlock with the PIN.
pub fn note_fingers(fingers: &str) {
    if fingerprint_enabled() && known_fingers().is_empty() && !fingers.is_empty() {
        FILE.change(|s| s.fingers = fingers.to_string());
    }
}

pub async fn disable_fingerprint() {
    kr_delete("lock-bio").await;
    FILE.change(|s| (s.fingerprint, s.fingers) = (false, String::new()));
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

/// The keyring is open, or its question was answered (it stays up for two minutes).
pub async fn keyring_opens() -> bool {
    crate::data::guard::ask_again();
    crate::data::guard::keyring(crate::app_id(), "lock", crate::data::guard::Secret::Get).await.is_ok()
}

/// "Forgot PIN?": the vault and its copies go (the history, values and settings are removed by the caller).
/// False: the keyring didn't answer, and the lock is still on.
pub async fn reset() -> bool {
    disable().await
}

// ---------- Locking and unlocking the app ----------

/// How often the app was locked: a request from before that has ended.
static LOCKS: AtomicU32 = AtomicU32::new(0);

pub fn locks() -> u32 {
    LOCKS.load(Ordering::SeqCst)
}

/// Locks now: the key leaves memory.
pub fn lock() {
    if !enabled() {
        return;
    }
    LOCKED.store(true, Ordering::SeqCst);
    LOCKS.fetch_add(1, Ordering::SeqCst);
    drop_key();
}

pub fn unlocked() {
    LOCKED.store(false, Ordering::SeqCst);
    super::away::here();
    UNLOCKED_ONCE.store(true, Ordering::SeqCst);
}

pub use super::away::{expect_return, left as left_app};

/// Whether the lock screen should show now (at start, or after the "Lock again" time away).
pub fn needs_unlock() -> bool {
    if !enabled() {
        return false;
    }
    if is_locked() || !UNLOCKED_ONCE.load(Ordering::SeqCst) || !is_open() {
        return true;
    }
    let timeout = prefs_load().lock_timeout;
    super::away::must_lock((timeout >= 0).then_some(timeout * 1000))
}
