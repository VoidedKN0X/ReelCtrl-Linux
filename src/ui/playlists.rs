// SPDX-License-Identifier: GPL-3.0-only
//! The Playlists tab: your playlists (made here, from the queue, or read from an M3U or PLS file),
//! and a playlist's page: play or shuffle it, move and remove items, rename, save as M3U, delete.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::data::playlists::{self, Entry};
use crate::events::Event;
use crate::i18n::{f, p, t};
use crate::player::{self, Item, Options};
use crate::ui::home::{bottom_space, tab_title};
use crate::ui::util::duration;
use crate::ui::widgets::*;
use crate::ui::window::Window;

pub fn view(win: &Window) -> gtk::Widget {
    let outer = vbox(0);
    let w = win.clone();
    let new = square_button("list-add-symbolic", t("New playlist"), move || new_playlist(&w, vec![]));
    let w = win.clone();
    let import = square_button("document-open-symbolic", t("Import a playlist file"), move || import(&w));
    outer.append(&tab_title(t("Playlists"), &[import.upcast(), new.upcast()]));
    let content = vbox(0);
    outer.append(&scrolled(&content));
    let build: Rc<dyn Fn()> = {
        let (win, content) = (win.clone(), content.clone());
        Rc::new(move || fill(&win, &content))
    };
    build();
    rebuild_on(&content, &[Event::Playlists], build);
    outer.upcast()
}

fn total(items: &[Entry]) -> String {
    let ms: i64 = items.iter().map(|e| e.duration_ms).sum();
    let n = p("{n} item", "{n} items", items.len() as i64);
    if ms > 0 { format!("{n} · {}", duration(ms)) } else { n }
}

fn fill(win: &Window, content: &gtk::Box) {
    clear(content);
    let lists = playlists::all();
    if lists.is_empty() {
        let w = win.clone();
        content.append(&message_view("view-list-ordered-symbolic", t("No playlists yet"), Some(t("Make one here, save the queue as one from Now playing, or add videos and songs from their menu.")), Some((t("New playlist"), Box::new(move || new_playlist(&w, vec![]))))));
        return;
    }
    let col = column();
    let lb = list();
    for pl in lists {
        let (w, id) = (win.clone(), pl.id);
        let r = nav_row(&pl.name, Some(&total(&pl.items)), Some("view-list-ordered-symbolic"), move || w.push(&page(&w, id)));
        lb.append(&r);
    }
    col.append(&lb);
    col.append(&bottom_space());
    content.append(&col);
}

/// Asks for a name and makes a playlist with `items`.
pub fn new_playlist(win: &Window, items: Vec<Entry>) {
    let w = win.clone();
    ask_text(win.widget(), t("New playlist"), None, "", t("Name"), t("Make"), move |name| {
        let n = items.len();
        if !playlists::create(&name, items.clone()) {
            return;
        }
        w.toast(&if n > 0 { f("Added to {name}", &[("name", &name)]) } else { f("Made {name}", &[("name", &name)]) });
    });
}

/// "Add to playlist": an existing one or a new one.
pub fn add_to_playlist(win: &Window, items: Vec<Entry>) {
    if items.is_empty() {
        return;
    }
    let mut opts: Vec<(u64, String)> = vec![(0, t("New playlist…").to_string())];
    opts.extend(playlists::all().into_iter().map(|p| (p.id, p.name)));
    let w = win.clone();
    choice_sheet(win.widget(), t("Add to playlist"), opts, None, move |id| {
        if id == 0 {
            new_playlist(&w, items.clone());
        } else {
            let ok = playlists::add(id, items.clone());
            let name = playlists::get(id).map(|p| p.name).unwrap_or_default();
            if ok {
                w.toast(&f("Added to {name}", &[("name", &name)]));
            }
        }
    });
}

/// Reads an M3U or PLS file into a new playlist.
fn import(win: &Window) {
    crate::data::lock::expect_return();
    let filter = gtk::FileFilter::new();
    filter.set_name(Some(t("Playlists (M3U, PLS)")));
    for ext in ["m3u", "m3u8", "pls"] {
        filter.add_suffix(ext);
    }
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let fd = gtk::FileDialog::builder().title(t("Import a playlist file")).filters(&filters).modal(true).build();
    let w = win.clone();
    fd.open(Some(win.widget()), gio::Cancellable::NONE, move |r| {
        let Ok(file) = r else { return };
        let Ok((bytes, _)) = file.load_contents(gio::Cancellable::NONE) else {
            w.toast(t("Couldn't read the file"));
            return;
        };
        let base = file.parent().map(|p| format!("{}/", p.uri().trim_end_matches('/')));
        let (name, items) = playlists::parse_playlist(&String::from_utf8_lossy(&bytes), base.as_deref());
        if items.is_empty() {
            w.toast(t("No items found in that file"));
            return;
        }
        let name = name.unwrap_or_else(|| file.basename().and_then(|b| b.file_stem().map(|s| s.to_string_lossy().to_string())).unwrap_or_else(|| t("Playlist").to_string()));
        if !playlists::create(&name, items.clone()) {
            return;
        }
        w.toast(&f("Imported {name}: {count}", &[("name", &name), ("count", &p("{n} item", "{n} items", items.len() as i64))]));
    });
}

/// Saves a playlist as an M3U file.
fn export(win: &Window, id: u64) {
    let Some(pl) = playlists::get(id) else { return };
    crate::data::lock::expect_return();
    let fd = gtk::FileDialog::builder().initial_name(format!("{}.m3u8", pl.name.replace('/', "-"))).modal(true).build();
    let w = win.clone();
    fd.save(Some(win.widget()), gio::Cancellable::NONE, move |r| {
        let Ok(file) = r else { return };
        let ok = file.replace_contents(playlists::to_m3u(&pl).as_bytes(), None, false, gio::FileCreateFlags::REPLACE_DESTINATION, gio::Cancellable::NONE).is_ok();
        w.toast(if ok { t("Playlist saved") } else { t("Couldn't save the file") });
    });
}

fn play(win: &Window, items: &[Entry], index: usize, shuffle: bool) {
    let list: Vec<Item> = items.iter().map(Item::from_entry).collect();
    if list.is_empty() {
        return;
    }
    let audio = !list[if shuffle { 0 } else { index }].video;
    player::play(list, index, Options { shuffle, ..Default::default() });
    if audio {
        player::open_now_playing(win);
    }
}

/// A playlist's page.
pub fn page(win: &Window, id: u64) -> adw::NavigationPage {
    let content = vbox(0);
    let name = playlists::get(id).map(|p| p.name).unwrap_or_default();
    let bar = BackBar::new(&name, None);
    let build: Rc<dyn Fn()> = {
        let (win, content, title) = (win.clone(), content.clone(), bar.hb.clone());
        Rc::new(move || {
            clear(&content);
            let Some(pl) = playlists::get(id) else {
                if let Some(pg) = win.nav().find_page("playlist") {
                    if win.nav().visible_page().as_ref() == Some(&pg) {
                        win.nav().pop();
                    }
                }
                return;
            };
            let _ = &title;
            let col = column();
            col.append(&label(&total(&pl.items), &["mono", "dim-label"]));
            if !pl.items.is_empty() {
                let b = if crate::ui::widgets::large_text() { vbox(10) } else { hbox(10) };
                b.set_homogeneous(true);
                let (w, it) = (win.clone(), pl.items.clone());
                b.append(&wide_button("media-playback-start-symbolic", t("Play"), true, move || play(&w, &it, 0, false)));
                let (w, it) = (win.clone(), pl.items.clone());
                b.append(&wide_button("media-playlist-shuffle-symbolic", t("Shuffle"), false, move || {
                    use rand::Rng;
                    let i = rand::thread_rng().gen_range(0..it.len());
                    play(&w, &it, i, true)
                }));
                col.append(&b);
            } else {
                col.append(&label(t("Empty. Add videos and songs from their menu (Add to playlist)."), &["dim-label"]));
            }
            let lb = list();
            let len = pl.items.len();
            for (i, e) in pl.items.iter().enumerate() {
                let item = Item::from_entry(e);
                let r = adw::ActionRow::builder().title(glib::markup_escape_text(&item.title)).activatable(true).build();
                r.set_title_lines(3);
                let sub = [item.artist.clone(), (item.duration_ms > 0).then(|| duration(item.duration_ms))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                if !sub.is_empty() {
                    r.set_subtitle(&glib::markup_escape_text(&sub));
                }
                let art = crate::ui::cards::item_art(Some(&item), 44, 44);
                art.add_css_class("row-art");
                art.set_valign(gtk::Align::Center);
                r.add_prefix(&art);
                let (w, items) = (win.clone(), pl.items.clone());
                r.connect_activated(move |_| play(&w, &items, i, false));
                let w = win.clone();
                r.add_suffix(&crate::ui::cards::menu_button(move |_| {
                    let mut opts: Vec<(u8, String)> = vec![(0, t("Play next").into()), (1, t("Add to the queue").into())];
                    if i > 0 {
                        opts.push((2, t("Move up").into()));
                    }
                    if i + 1 < len {
                        opts.push((3, t("Move down").into()));
                    }
                    opts.push((4, t("Remove from the playlist").into()));
                    let it = Item::from_entry(&playlists::get(id).and_then(|p| p.items.get(i).cloned()).unwrap_or_default());
                    choice_sheet(w.widget(), &it.title.clone(), opts, None, move |o| match o {
                        0 => player::enqueue(vec![it.clone()], true),
                        1 => player::enqueue(vec![it.clone()], false),
                        2 => playlists::move_item(id, i, i - 1),
                        3 => playlists::move_item(id, i, i + 1),
                        _ => playlists::remove_at(id, i),
                    });
                }));
                lb.append(&r);
            }
            if len > 0 {
                col.append(&lb);
            }
            content.append(&col);
        })
    };
    build();
    rebuild_on(&content, &[Event::Playlists], build);
    let w = win.clone();
    let hb = bar.hb.clone();
    bar.pack_end(&square_button("view-more-symbolic", t("More"), move || {
        let opts = vec![(0u8, t("Rename").to_string()), (1, t("Save as M3U file").into()), (2, t("Delete playlist").into())];
        let (w2, hb2) = (w.clone(), hb.clone());
        choice_sheet(w.widget(), t("Playlist"), opts, None, move |o| match o {
            0 => {
                let cur = playlists::get(id).map(|p| p.name).unwrap_or_default();
                let hb3 = hb2.clone();
                ask_text(w2.widget(), t("Rename"), None, &cur, t("Name"), t("Save"), move |n| {
                    playlists::rename(id, &n);
                    // The title in the top bar.
                    let mut c = hb3.first_child();
                    while let Some(x) = c {
                        if let Some(l) = find_label(&x, "back-title") {
                            l.set_label(&n);
                            break;
                        }
                        c = x.next_sibling();
                    }
                });
            }
            1 => export(&w2, id),
            _ => {
                let w3 = w2.clone();
                confirm(w2.widget(), t("Delete this playlist?"), t("Only the playlist goes; the files stay where they are."), t("Delete"), true, move || {
                    playlists::delete(id);
                    w3.nav().pop();
                });
            }
        });
    }));
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&bar.hb);
    tv.set_content(Some(&scrolled(&content)));
    adw::NavigationPage::builder().title(&name).tag("playlist").child(&tv).build()
}

/// The first label with `class` inside `w`.
fn find_label(w: &gtk::Widget, class: &str) -> Option<gtk::Label> {
    if let Some(l) = w.downcast_ref::<gtk::Label>() {
        if l.has_css_class(class) {
            return Some(l.clone());
        }
    }
    let mut c = w.first_child();
    while let Some(x) = c {
        if let Some(l) = find_label(&x, class) {
            return Some(l);
        }
        c = x.next_sibling();
    }
    None
}
