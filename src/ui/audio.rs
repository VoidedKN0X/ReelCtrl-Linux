// SPDX-License-Identifier: GPL-3.0-only
//! The Audio tab: your music by artist, album, song or genre, with search and "Shuffle all"; and
//! the artist, album and genre pages.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;

use crate::data::settings;
use crate::events::Event;
use crate::i18n::{f, p, t};
use crate::media::library::{self, Album, Group, Media};
use crate::ui::actions;
use crate::ui::cards;
use crate::ui::home::{bottom_space, tab_title};
use crate::ui::near::Near;
use crate::ui::widgets::*;
use crate::ui::window::Window;

fn columns(width: i32) -> i32 {
    match width {
        0..=599 => 2,
        600..=899 => 3,
        _ => 5,
    }
}

pub fn view(win: &Window) -> gtk::Widget {
    let outer = vbox(0);
    let query: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
    let content = vbox(0);
    let build: Rc<dyn Fn()> = {
        let (win, content, query) = (win.clone(), content.clone(), query.clone());
        Rc::new(move || fill(&win, &content, &query.borrow()))
    };
    let (sbar, _) = {
        let (b, q) = (build.clone(), query.clone());
        search_bar(move |s| {
            q.replace(s);
            b();
        })
    };
    let search_btn = gtk::ToggleButton::builder().icon_name("system-search-symbolic").tooltip_text(t("Search")).css_classes(["square-button"]).valign(gtk::Align::Center).build();
    search_btn.bind_property("active", &sbar, "search-mode-enabled").bidirectional().build();
    let w = win.clone();
    let shuffle = square_button("media-playlist-shuffle-symbolic", t("Shuffle all"), move || actions::play_group(&w, &library::audio(), true));
    outer.append(&tab_title(t("Audio"), &[search_btn.upcast(), shuffle.upcast()]));
    outer.append(&sbar);
    let s = settings::load();
    let b = build.clone();
    let parts = chips(vec![("artists".to_string(), t("Artists").to_string()), ("albums".into(), t("Albums").into()), ("songs".into(), t("Songs").into()), ("genres".into(), t("Genres").into())], Some(s.audio_view.clone()), move |v| {
        settings::update(|s| s.audio_view = v);
        b();
    });
    parts.set_margin_start(20);
    parts.set_margin_end(20);
    parts.set_margin_bottom(6);
    outer.append(&parts);
    crate::ui::room::only_with(win.widget(), &parts);
    outer.append(&scrolled(&content));
    build();
    rebuild_on(&content, &[Event::Library], build);
    outer.upcast()
}

fn fill(win: &Window, content: &gtk::Box, query: &str) {
    clear(content);
    let s = settings::load();
    let mut songs = library::audio();
    if !query.is_empty() {
        songs.retain(|m| library::matches(m, query));
    }
    if songs.is_empty() {
        let scanning = library::scanning();
        let w = win.clone();
        content.append(&message_view(
            if query.is_empty() { "folder-music-symbolic" } else { "system-search-symbolic" },
            if scanning {
                t("Looking for music…")
            } else if query.is_empty() {
                t("No music yet")
            } else {
                t("Nothing found")
            },
            if query.is_empty() && !scanning { Some(t("Put music in your Music folder, or add a folder in Settings > Library.")) } else { None },
            if query.is_empty() && !scanning { Some((t("Library folders"), Box::new(move || w.push(&crate::ui::settings::folders_page(&w))))) } else { None },
        ));
        content.append(&bottom_space());
        return;
    }
    let col = column();
    content.append(&col);
    let width = crate::ui::widgets::page_width(win);
    match s.audio_view.as_str() {
        "albums" => album_grid(win, &col, &library::albums(&songs), width),
        "songs" => songs_list(win, &col, songs, true),
        "genres" => groups_list(win, &col, library::genres(&songs), true),
        _ => groups_list(win, &col, library::artists(&songs), false),
    }
    col.append(&bottom_space());
}

/// Artists or genres.
fn groups_list(win: &Window, col: &gtk::Box, groups: Vec<Group>, genres: bool) {
    col.append(&ctrl_label(&if genres { p("{n} genre", "{n} genres", groups.len() as i64) } else { p("{n} artist", "{n} artists", groups.len() as i64) }));
    let (lb, near) = (list(), Near::default());
    for g in groups {
        let sub = format!("{} · {}", p("{n} album", "{n} albums", g.albums as i64), p("{n} song", "{n} songs", g.songs.len() as i64));
        let r = adw::ActionRow::builder().title(gtk::glib::markup_escape_text(&g.name)).subtitle(&sub).activatable(true).build();
        r.set_title_lines(1);
        let art = near.row(|| cards::picture(g.art.as_deref().map(crate::media::thumbs::Source::art), 44, 44, if genres { "tag-symbolic" } else { "avatar-default-symbolic" }));
        art.add_css_class(if genres { "row-art" } else { "artist-art" });
        r.add_prefix(&art);
        let (w, w2, g1, g2) = (win.clone(), win.clone(), g.clone(), g.clone());
        r.add_suffix(&cards::menu_button(move |_| actions::group_menu(&w2, &g2.name, g2.songs.clone())));
        r.connect_activated(move |_| w.push(&group_page(&w, &g1, genres)));
        lb.append(&r);
    }
    near.watch(&lb);
    col.append(&lb);
}

fn album_grid(win: &Window, col: &gtk::Box, albums: &[Album], width: i32) {
    col.append(&ctrl_label(&p("{n} album", "{n} albums", albums.len() as i64)));
    let cols = columns(width);
    let tw = cards::tile_width(width, cols);
    let fb = cards::flow();
    fb.set_min_children_per_line(cols as u32);
    fb.set_max_children_per_line(cols as u32);
    let near = Near::default();
    for a in albums {
        let (w, w2, a1, a2) = (win.clone(), win.clone(), a.clone(), a.clone());
        let sub = match a.year {
            Some(y) => format!("{} · {y}", a.artist),
            None => a.artist.clone(),
        };
        fb.append(&near.row(|| cards::album_card(a.art.as_deref(), &a.name, &sub, tw, move || w.push(&album_page(&w, &a1.key)), move |_| actions::group_menu(&w2, &a2.name, a2.songs.clone()))));
    }
    near.watch(&fb);
    col.append(&fb);
}

/// Songs as rows; tapping one plays the list from there. `sorted`: sorted by the chosen order.
fn songs_list(win: &Window, col: &gtk::Box, mut songs: Vec<Media>, sorted: bool) {
    if sorted {
        let s = settings::load();
        library::sort_songs(&mut songs, &s.song_sort);
        let head = hbox(8);
        head.append(&gtk::Label::builder().label(p("{n} song", "{n} songs", songs.len() as i64)).xalign(0.0).hexpand(true).css_classes(["ctrl-label"]).build());
        let w = win.clone();
        let sort = gtk::Button::builder().label(sort_name(&s.song_sort)).css_classes(["flat", "accent-text"]).build();
        sort.connect_clicked(move |_| {
            let opts = ["name", "artist", "album", "date", "length"].iter().map(|k| (k.to_string(), sort_name(k).to_string())).collect();
            choice_sheet(w.widget(), t("Sort by"), opts, Some(settings::load().song_sort), |v| {
                settings::update(|s| s.song_sort = v);
                crate::events::emit(Event::Library);
            });
        });
        head.append(&sort);
        col.append(&head);
    }
    let all = Rc::new(songs);
    let shown = Rc::new(std::cell::Cell::new(0usize));
    let lb = list();
    col.append(&lb);
    let more = gtk::Button::builder().label(t("Show more")).css_classes(["outline-button"]).visible(false).build();
    col.append(&more);
    let add: Rc<dyn Fn()> = {
        let (win, all, shown, lb, more) = (win.clone(), all.clone(), shown.clone(), lb.clone(), more.clone());
        Rc::new(move || {
            let from = shown.get();
            let to = (from + 300).min(all.len());
            for i in from..to {
                let m = &all[i];
                let sub = [m.meta.artist.clone(), m.meta.album.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                let (w1, w2, a1, a2) = (win.clone(), win.clone(), all.clone(), all.clone());
                lb.append(&cards::media_row(m, &sub, None, move || actions::play_at(&w1, &a1, i), move |_| actions::media_menu(&w2, a2.to_vec(), i)));
            }
            shown.set(to);
            more.set_visible(to < all.len());
        })
    };
    add();
    more.connect_clicked(move |_| add());
}

fn sort_name(k: &str) -> &'static str {
    match k {
        "artist" => t("Artist"),
        "album" => t("Album"),
        "date" => t("Date added"),
        "length" => t("Length"),
        _ => t("Title"),
    }
}

/// Play and shuffle buttons for a page of songs.
fn play_buttons(win: &Window, songs: &[Media]) -> gtk::Box {
    let b = if crate::ui::widgets::large_text() { vbox(10) } else { hbox(10) };
    b.set_homogeneous(true);
    let (w, s) = (win.clone(), songs.to_vec());
    b.append(&wide_button("media-playback-start-symbolic", t("Play"), true, move || actions::play_group(&w, &s, false)));
    let (w, s) = (win.clone(), songs.to_vec());
    b.append(&wide_button("media-playlist-shuffle-symbolic", t("Shuffle"), false, move || actions::play_group(&w, &s, true)));
    b
}

fn sub_page(title: &str, tag: &str, content: &gtk::Box, end: Option<gtk::Widget>) -> adw::NavigationPage {
    let tv = adw::ToolbarView::new();
    let bar = BackBar::new(title, None);
    if let Some(e) = end {
        bar.pack_end(&e);
    }
    tv.add_top_bar(&bar.hb);
    tv.set_content(Some(&scrolled(content)));
    adw::NavigationPage::builder().title(title).tag(tag).child(&tv).build()
}

/// An artist (their albums, then every song) or a genre (its songs).
fn group_page(win: &Window, g: &Group, genre: bool) -> adw::NavigationPage {
    let col = column();
    col.append(&play_buttons(win, &g.songs));
    if !genre {
        let albums = library::albums(&g.songs);
        let width = crate::ui::widgets::page_width(win);
        album_grid(win, &col, &albums, width);
        col.append(&ctrl_label(t("Songs")));
    }
    songs_list(win, &col, g.songs.clone(), false);
    let (w, g2) = (win.clone(), g.clone());
    let menu = cards::menu_button(move |_| actions::group_menu(&w, &g2.name, g2.songs.clone()));
    menu.add_css_class("square-button");
    menu.remove_css_class("flat");
    sub_page(&g.name, if genre { "genre" } else { "artist" }, &col, Some(menu.upcast()))
}

/// An album: its art, name, artist and year, then the songs in order.
pub fn album_page(win: &Window, key: &str) -> adw::NavigationPage {
    let col = column();
    let a = library::albums(&library::audio()).into_iter().find(|a| a.key == key);
    let Some(a) = a else {
        col.append(&message_view("media-optical-cd-audio-symbolic", t("This album isn't in the library any more"), None, None));
        return sub_page(t("Album"), "album", &col, None);
    };
    let head = hbox(16);
    let art = cards::picture(a.art.as_deref().map(crate::media::thumbs::Source::art), 128, 128, "media-optical-cd-audio-symbolic");
    art.add_css_class("album-art");
    head.append(&art);
    let texts = vbox(4);
    texts.set_valign(gtk::Align::Center);
    texts.append(&gtk::Label::builder().label(&a.name).xalign(0.0).wrap(true).css_classes(["title-3"]).build());
    let w = win.clone();
    let artist = gtk::Button::builder().child(&gtk::Label::builder().label(&a.artist).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).build()).css_classes(["flat", "accent-text", "link-button"]).halign(gtk::Align::Start).build();
    let artist_name = a.artist.clone();
    artist.connect_clicked(move |_| {
        if let Some(g) = library::artists(&library::audio()).into_iter().find(|g| g.name == artist_name) {
            w.push(&group_page(&w, &g, false));
        }
    });
    texts.append(&artist);
    let total: i64 = a.songs.iter().map(|s| s.meta.duration_ms).sum();
    let line = [a.year.map(|y| y.to_string()), Some(p("{n} song", "{n} songs", a.songs.len() as i64)), (total > 0).then(|| crate::ui::util::duration(total))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    texts.append(&gtk::Label::builder().label(line).xalign(0.0).css_classes(["mono", "dim-label", "caption"]).build());
    head.append(&texts);
    col.append(&head);
    col.append(&play_buttons(win, &a.songs));
    // Tracks with their numbers.
    let all = Rc::new(a.songs.clone());
    let lb = list();
    for (i, m) in a.songs.iter().enumerate() {
        let r = adw::ActionRow::builder().title(gtk::glib::markup_escape_text(&m.title())).activatable(true).build();
        r.set_title_lines(2);
        if let Some(ar) = m.meta.artist.as_ref().filter(|ar| **ar != a.artist) {
            r.set_subtitle(&gtk::glib::markup_escape_text(ar));
        }
        let num = if m.meta.track > 0 { m.meta.track.to_string() } else { (i + 1).to_string() };
        r.add_prefix(&gtk::Label::builder().label(num).width_chars(3).css_classes(["mono", "dim-label"]).build());
        if m.meta.duration_ms > 0 {
            r.add_suffix(&gtk::Label::builder().label(crate::ui::util::duration(m.meta.duration_ms)).css_classes(["mono", "dim-label"]).build());
        }
        let (w2, a2) = (win.clone(), all.clone());
        r.add_suffix(&cards::menu_button(move |_| actions::media_menu(&w2, a2.to_vec(), i)));
        let (w1, a1) = (win.clone(), all.clone());
        r.connect_activated(move |_| actions::play_at(&w1, &a1, i));
        lb.append(&r);
    }
    col.append(&lb);
    if let Some(g) = a.songs.first().and_then(|s| s.meta.genre.clone()) {
        col.append(&label(&f("Genre: {genre}", &[("genre", &g)]), &["dim-label", "caption"]));
    }
    let (w, a2) = (win.clone(), a.clone());
    let menu = cards::menu_button(move |_| actions::group_menu(&w, &a2.name, a2.songs.clone()));
    menu.add_css_class("square-button");
    menu.remove_css_class("flat");
    sub_page(&a.name, "album", &col, Some(menu.upcast()))
}
