// SPDX-License-Identifier: GPL-3.0-only
// The shared Ctrl file: not every app uses all of it (set_radius, set_backdrop).
pub mod unreadable;
pub mod fit;
#[allow(dead_code)]
pub mod blurbar;
#[cfg(feature = "testhooks")]
pub mod frametest;
pub mod actions;
pub mod audio;
pub mod browse;
pub mod cards;
pub mod history;
pub mod home;
pub mod cover;
pub mod covered;
pub mod lock;
pub mod playlists;
pub mod release;
pub mod settings;
#[cfg(feature = "testhooks")]
pub mod soak;
pub mod stream;
pub mod util;
pub mod videos;
pub mod widgets;
pub mod window;
pub mod you;
