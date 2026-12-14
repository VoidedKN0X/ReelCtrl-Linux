// SPDX-License-Identifier: GPL-3.0-only
//! The menus of files, albums, artists and folders (long press or the ⋮ button): play, play from
//! the start, play as audio, play next, add to the queue or a playlist, mark as played, information
//! and move to the wastebasket.

use adw::prelude::*;
use gtk::gio;

use crate::data::resume;
use crate::i18n::{f, t};
use crate::media::library::{self, Media};
use crate::player::{self, Item, Options};
use crate::ui::widgets::*;
use crate::ui::window::Window;

#[derive(Clone, Copy, PartialEq)]
enum A {
    Play,
    FromStart,
    AsAudio,
    Shuffle,
    Next,
    Queue,
    Playlist,
    Played,
    Unplayed,
    Info,
    Trash,
}

/// The menu of the file at `index` of `list` (what plays after it when "Play" is chosen).
pub fn media_menu(win: &Window, list: Vec<Media>, index: usize) {
    let Some(m) = list.get(index).cloned() else { return };
    let rec = resume::get(&m.uri);
    let mut opts = vec![(A::Play, t("Play").to_string())];
    if rec.as_ref().and_then(|r| r.resume_at()).is_some() {
        opts.push((A::FromStart, t("Play from the start").into()));
    }
    if m.is_video() {
        opts.push((A::AsAudio, t("Play as audio").into()));
    }
    opts.push((A::Next, t("Play next").into()));
    opts.push((A::Queue, t("Add to the queue").into()));
    opts.push((A::Playlist, t("Add to playlist").into()));
    if rec.as_ref().is_some_and(|r| r.played) {
        opts.push((A::Unplayed, t("Mark as unplayed").into()));
    } else {
        opts.push((A::Played, t("Mark as played").into()));
    }
    opts.push((A::Info, t("Information").into()));
    opts.push((A::Trash, t("Move to the wastebasket").into()));
    let w = win.clone();
    choice_sheet(win.widget(), &m.title(), opts, None, move |a| match a {
        A::Play => player::play_media(&list, index, Options::default()),
        A::FromStart => player::play_media(&list, index, Options { start_ms: Some(0), ..Default::default() }),
        A::AsAudio => {
            player::play_media(&list, index, Options { audio_only: true, ..Default::default() });
            player::open_now_playing(&w);
        }
        A::Next => player::enqueue(vec![Item::from_media(&m)], true),
        A::Queue => player::enqueue(vec![Item::from_media(&m)], false),
        A::Playlist => crate::ui::playlists::add_to_playlist(&w, vec![Item::from_media(&m).to_entry()]),
        A::Played => resume::mark(&m.uri, &m.title(), m.is_video(), true),
        A::Unplayed => resume::mark(&m.uri, &m.title(), m.is_video(), false),
        A::Info => player::info_sheet(&Item::from_media(&m)),
        A::Trash => trash(&w, &m),
        A::Shuffle => {}
    });
}

/// The menu of a group of songs or videos (an album, artist, genre or folder).
pub fn group_menu(win: &Window, title: &str, items: Vec<Media>) {
    if items.is_empty() {
        return;
    }
    let opts = vec![(A::Play, t("Play").to_string()), (A::Shuffle, t("Shuffle").into()), (A::Next, t("Play next").into()), (A::Queue, t("Add to the queue").into()), (A::Playlist, t("Add to playlist").into())];
    let w = win.clone();
    choice_sheet(win.widget(), title, opts, None, move |a| {
        let list: Vec<Item> = items.iter().map(Item::from_media).collect();
        match a {
            A::Play => play_group(&w, &items, false),
            A::Shuffle => play_group(&w, &items, true),
            A::Next => player::enqueue(list, true),
            A::Queue => player::enqueue(list, false),
            A::Playlist => crate::ui::playlists::add_to_playlist(&w, list.iter().map(Item::to_entry).collect()),
            _ => {}
        }
    });
}

/// Plays songs (Now playing opens) or videos (the player opens).
pub fn play_group(win: &Window, items: &[Media], shuffle: bool) {
    if items.is_empty() {
        return;
    }
    let index = if shuffle {
        use rand::Rng;
        rand::thread_rng().gen_range(0..items.len())
    } else {
        0
    };
    player::play_media(items, index, Options { shuffle, ..Default::default() });
    if !items[index].is_video() {
        player::open_now_playing(win);
    }
}

/// Plays the file at `index`; music opens Now playing.
pub fn play_at(win: &Window, list: &[Media], index: usize) {
    let Some(m) = list.get(index) else { return };
    // Videos play the ones after it when "Play the next one" is on; music the whole list.
    player::play_media(list, index, Options::default());
    if !m.is_video() {
        player::open_now_playing(win);
    }
}

fn trash(win: &Window, m: &Media) {
    let (w, m) = (win.clone(), m.clone());
    confirm(win.widget(), t("Move to the wastebasket?"), &f("{name} goes to the wastebasket. You can put it back from there with a file manager.", &[("name", &m.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())]), t("Move to the wastebasket"), true, move || {
        if player::active().is_some_and(|p| p.current().is_some_and(|c| c.uri == m.uri)) {
            if let Some(p) = player::active() {
                p.stop();
            }
        }
        match gio::File::for_path(&m.path).trash(gio::Cancellable::NONE) {
            Ok(()) => {
                resume::forget(&m.uri);
                w.toast(t("Moved to the wastebasket"));
                library::reload();
            }
            Err(e) => w.toast(&f("Couldn't move it: {error}", &[("error", &e.message())])),
        }
    });
}
