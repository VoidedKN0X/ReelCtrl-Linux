// SPDX-License-Identifier: GPL-3.0-only
//! The keyring (gnome-keyring through org.freedesktop.secrets): the only place ReelCtrl keeps
//! secrets. Today that is the app lock's wrapped key and its fingerprint copy. Items carry the app id
//! as their "application" attribute, so a test instance (REELCTRL_TEST=1, app id
//! com.vknxworks.ReelCtrl.Test) has items of its own and never touches the real ones. Passwords for
//! network shares are kept by GVfs in the same keyring when you ask it to remember them.

use std::collections::HashMap;

fn attrs(kind: &str) -> HashMap<&'static str, String> {
    HashMap::from([("application", crate::app_id().to_string()), ("kind", kind.to_string())])
}

async fn keyring() -> Option<oo7::Keyring> {
    // A keyring service that never answers (or waits on a prompt nobody sees) must not hang the
    // app: 15 seconds, then without it.
    let wait = std::time::Duration::from_secs(15);
    let kr = tokio::time::timeout(wait, oo7::Keyring::new()).await.ok()?.ok()?;
    let _ = tokio::time::timeout(wait, kr.unlock()).await;
    Some(kr)
}

/// The secret stored as `kind`, if any.
pub async fn get(kind: &str) -> Option<Vec<u8>> {
    let kr = keyring().await?;
    let items = kr.search_items(&attrs(kind)).await.ok()?;
    Some(items.first()?.secret().await.ok()?.to_vec())
}

/// Stores (or replaces) the secret `kind`.
pub async fn put(kind: &str, label: &str, value: Vec<u8>) -> bool {
    let Some(kr) = keyring().await else { return false };
    kr.create_item(label, &attrs(kind), value, true).await.is_ok()
}

/// Deletes the secret `kind` (only ever this app id's own items).
pub async fn delete(kind: &str) {
    if let Some(kr) = keyring().await {
        let _ = kr.delete(&attrs(kind)).await;
    }
}
