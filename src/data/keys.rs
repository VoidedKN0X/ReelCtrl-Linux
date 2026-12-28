// SPDX-License-Identifier: GPL-3.0-only
//! The keyring (gnome-keyring through org.freedesktop.secrets): the only place ReelCtrl keeps
//! secrets. Today that is the app lock's wrapped key and its fingerprint copy. Items carry the app id
//! as their "application" attribute, so a test instance (REELCTRL_TEST=1, app id
//! com.vknxworks.ReelCtrl.Test) has items of its own and never touches the real ones. Passwords for
//! network shares are kept by GVfs in the same keyring when you ask it to remember them.

use super::guard::{self, keyring, Secret};

/// A keyring service that never answers (or waits on a prompt nobody sees) must not hang the app:
/// 15 seconds, then an error. That is never "there is none": nothing is counted, replaced or
/// turned off after it.
async fn ask(kind: &str, what: Secret) -> Result<Option<Vec<u8>>, ()> {
    tokio::time::timeout(std::time::Duration::from_secs(15), keyring(crate::app_id(), kind, what)).await.map_err(|_| ())?.map_err(|_| ())
}

/// The secret stored as `kind`, if any. Err: the keyring didn't answer.
pub async fn get(kind: &str) -> Result<Option<Vec<u8>>, ()> {
    ask(kind, Secret::Get).await
}

/// Stores (or replaces) the secret `kind`.
pub async fn put(kind: &str, label: &str, value: Vec<u8>) -> bool {
    ask(kind, Secret::Put { label: label.to_string(), value }).await.is_ok()
}

/// Stores (or replaces) the secret `kind` and says what came of it.
pub async fn save(kind: &str, label: &str, value: Vec<u8>) -> guard::Saved {
    guard::ask_again();
    guard::keyring_save(crate::app_id(), kind, None, label, value, std::time::Duration::from_secs(15)).await
}

/// Deletes the secret `kind` (only ever this app id's own items). False: no answer.
pub async fn delete(kind: &str) -> bool {
    ask(kind, Secret::Delete).await.is_ok()
}
