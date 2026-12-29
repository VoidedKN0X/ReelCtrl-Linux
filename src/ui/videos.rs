// SPDX-License-Identifier: GPL-3.0-only
//! The Videos tab: "Continue watching", then every video as a grid of thumbnails or a list, or
//! grouped by folder; sorted by name, date, length or size; with search.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;

use crate::data::{resume, settings};
use crate::events::Event;
use crate::i18n::{f, p, t};
use crate::media::library::{self, Media};
use crate::ui::cards;
use crate::ui::home::{bottom_space, tab_title};
use crate::ui::widgets::*;
use crate::ui::window::Window;

fn columns(width: i32) -> i32 {
    match width {
        0..=599 => 2,
        600..=899 => 3,
        _ => 4,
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
    let (sbar, entry) = {
        let b = build.clone();
        let q = query.clone();
        search_bar(move |s| {
            q.replace(s);
            b();
        })
    };
    let search_btn = gtk::ToggleButton::builder().icon_name("system-search-symbolic").tooltip_text(t("Search")).css_classes(["square-button"]).valign(gtk::Align::Center).build();
    search_btn.bind_property("active", &sbar, "search-mode-enabled").bidirectional().build();
    let w = win.clone();
    let stream = square_button("network-server-symbolic", t("Open a network stream"), move || w.push(&crate::ui::stream::page(&w, None)));
    let w = win.clone();
    let b2 = build.clone();
    let sort = square_button("view-sort-descending-symbolic", t("View and sort"), move || view_sheet(&w, b2.clone()));
    outer.append(&tab_title(t("Videos"), &[search_btn.upcast(), stream.upcast(), sort.upcast()]));
    outer.append(&sbar);
    let _ = entry;
    outer.append(&scrolled(&content));
    build();
    rebuild_on(&content, &[Event::Library, Event::Progress, Event::Settings], build);
    outer.upcast()
}

/// View and sort: grid or list, by folder, and the order.
fn view_sheet(win: &Window, rebuild: Rc<dyn Fn()>) {
    let (_, body) = sheet(win.widget(), t("View and sort"));
    let s = settings::load();
    body.append(&sheet_label(t("Show as")));
    let r = rebuild.clone();
    body.append(&chips(vec![(true, t("Grid").to_string()), (false, t("List").to_string())], Some(s.video_grid), move |v| {
        settings::update(|s| s.video_grid = v);
        r();
    }));
    let lb = list();
    let r = rebuild.clone();
    lb.append(&switch_row(t("Group by folder"), None, Some("folder-symbolic"), s.video_folders, move |on| {
        settings::update(|s| s.video_folders = on);
        r();
    }));
    body.append(&lb);
    body.append(&sheet_label(t("Sort by")));
    let r = rebuild.clone();
    body.append(&chips(vec![("name".to_string(), t("Name").to_string()), ("date".into(), t("Date").into()), ("length".into(), t("Length").into()), ("size".into(), t("Size").into())], Some(s.video_sort.clone()), move |v| {
        settings::update(|s| s.video_sort = v);
        r();
    }));
    let lb = list();
    lb.set_margin_top(6);
    lb.append(&switch_row(t("Reverse order"), Some(t("Newest, longest, largest or Z first")), Some("view-sort-descending-symbolic"), s.video_sort_desc, move |on| {
        settings::update(|s| s.video_sort_desc = on);
        rebuild();
    }));
    body.append(&lb);
}

fn fill(win: &Window, content: &gtk::Box, query: &str) {
    clear(content);
    let s = settings::load();
    let mut videos = library::videos();
    if !query.is_empty() {
        videos.retain(|m| library::matches(m, query));
    }
    library::sort_videos(&mut videos, &s.video_sort, s.video_sort_desc);
    let records = resume::all();
    let width = crate::ui::widgets::page_width(win);
    if videos.is_empty() {
        let scanning = library::scanning();
        let w = win.clone();
        content.append(&message_view(
            if query.is_empty() { "folder-videos-symbolic" } else { "system-search-symbolic" },
            if scanning {
                t("Looking for videos…")
            } else if query.is_empty() {
                t("No videos yet")
            } else {
                t("Nothing found")
            },
            if query.is_empty() && !scanning { Some(t("Put videos in your Videos folder, or add a folder in Settings > Library. Network streams and shares open from Browse.")) } else { None },
            if query.is_empty() && !scanning { Some((t("Library folders"), Box::new(move || w.push(&crate::ui::settings::folders_page(&w))))) } else { None },
        ));
        content.append(&bottom_space());
        return;
    }
    let col = column();
    col.set_margin_start(0);
    col.set_margin_end(0);
    content.append(&col);
    // Continue watching (files still there, and streams).
    if query.is_empty() {
        let cont: Vec<_> = resume::continue_watching().into_iter().filter(|r| !r.uri.starts_with("file:") || library::by_uri(&r.uri).is_some()).take(12).collect();
        if !cont.is_empty() {
            let l = ctrl_label(t("Continue watching"));
            l.set_margin_start(20);
            col.append(&l);
            let row = hbox(12);
            row.set_margin_start(20);
            row.set_margin_end(20);
            for r in cont {
                let tile_w = 200;
                let card = match library::by_uri(&r.uri) {
                    Some(m) => {
                        let (w2, w3, m2) = (win.clone(), win.clone(), m.clone());
                        let menu_list = vec![m.clone()];
                        cards::video_tile(&m, Some(&r), tile_w, move || crate::ui::actions::play_at(&w2, std::slice::from_ref(&m2), 0), move |_| crate::ui::actions::media_menu(&w3, menu_list.clone(), 0))
                    }
                    None => {
                        let item = crate::player::Item::from_uri(&r.uri);
                        let uri = r.uri.clone();
                        let b = vbox(6);
                        let art = cards::item_art(Some(&item), tile_w, tile_w * 9 / 16);
                        art.add_css_class("video-thumb");
                        b.append(&art);
                        b.append(&gtk::Label::builder().label(&r.title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["tile-title"]).max_width_chars(1).width_request(tile_w).build());
                        cards::clickable(b.upcast(), move || crate::player::play(vec![crate::player::Item::from_uri(&uri)], 0, Default::default()), |_| {})
                    }
                };
                row.append(&card);
            }
            col.append(&gtk::ScrolledWindow::builder().vscrollbar_policy(gtk::PolicyType::Never).hscrollbar_policy(gtk::PolicyType::External).child(&row).build());
        }
    }
    let count = gtk::Label::builder().label(p("{n} video", "{n} videos", videos.len() as i64)).xalign(0.0).css_classes(["ctrl-label"]).margin_start(20).margin_top(8).build();
    col.append(&count);
    if s.video_folders && query.is_empty() {
        let lb = list();
        lb.set_margin_start(20);
        lb.set_margin_end(20);
        for (folder, items) in library::video_folders(&videos) {
            let name = folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| folder.to_string_lossy().to_string());
            let (w, fo) = (win.clone(), folder.clone());
            let r = nav_row(&name, Some(&p("{n} video", "{n} videos", items.len() as i64)), Some("folder-videos-symbolic"), move || w.push(&folder_page(&w, &fo)));
            lb.append(&r);
        }
        col.append(&lb);
    } else {
        grid_or_list(win, &col, &videos, &records, s.video_grid, width);
    }
    col.append(&bottom_space());
}

/// The videos as tiles (or rows), every one playing the list from there.
fn grid_or_list(win: &Window, col: &gtk::Box, videos: &[Media], records: &std::collections::HashMap<String, resume::Record>, grid: bool, width: i32) {
    let all: Rc<Vec<Media>> = Rc::new(videos.to_vec());
    // Long libraries come in pages, so the tab opens quickly.
    let shown = Rc::new(std::cell::Cell::new(0usize));
    let holder = vbox(12);
    col.append(&holder);
    let more = gtk::Button::builder().label(t("Show more")).css_classes(["outline-button"]).margin_start(20).margin_end(20).visible(false).build();
    col.append(&more);
    let add_page: Rc<dyn Fn()> = {
        let (win, all, shown, holder, more, records) = (win.clone(), all.clone(), shown.clone(), holder.clone(), more.clone(), records.clone());
        Rc::new(move || {
            let from = shown.get();
            let to = (from + 120).min(all.len());
            if grid {
                let cols = columns(width);
                let tw = cards::tile_width(width, cols);
                let fb = cards::flow();
                fb.set_min_children_per_line(cols as u32);
                fb.set_max_children_per_line(cols as u32);
                fb.set_margin_start(20);
                fb.set_margin_end(20);
                for i in from..to {
                    let m = &all[i];
                    let (w1, w2, a1, a2) = (win.clone(), win.clone(), all.clone(), all.clone());
                    fb.append(&cards::video_tile(m, records.get(&m.uri), tw, move || crate::ui::actions::play_at(&w1, &a1, i), move |_| crate::ui::actions::media_menu(&w2, a2.to_vec(), i)));
                }
                holder.append(&fb);
            } else {
                let lb = list();
                lb.set_margin_start(20);
                lb.set_margin_end(20);
                for i in from..to {
                    let m = &all[i];
                    let folder = m.folder().file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    let sub = format!("{folder} · {}", crate::ui::util::size(m.size));
                    let (w1, w2, a1, a2) = (win.clone(), win.clone(), all.clone(), all.clone());
                    lb.append(&cards::media_row(m, &sub, records.get(&m.uri), move || crate::ui::actions::play_at(&w1, &a1, i), move |_| crate::ui::actions::media_menu(&w2, a2.to_vec(), i)));
                }
                holder.append(&lb);
            }
            shown.set(to);
            more.set_visible(to < all.len());
        })
    };
    add_page();
    let ap = add_page.clone();
    more.connect_clicked(move |_| ap());
}

/// One folder's videos.
pub fn folder_page(win: &Window, folder: &PathBuf) -> adw::NavigationPage {
    let name = folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let content = vbox(0);
    let build: Rc<dyn Fn()> = {
        let (win, content, folder) = (win.clone(), content.clone(), folder.clone());
        Rc::new(move || {
            clear(&content);
            let s = settings::load();
            let mut v: Vec<Media> = library::videos().into_iter().filter(|m| m.folder() == folder).collect();
            library::sort_videos(&mut v, &s.video_sort, s.video_sort_desc);
            let col = column();
            col.set_margin_start(0);
            col.set_margin_end(0);
            let head = hbox(8);
            head.set_margin_start(20);
            head.set_margin_end(20);
            head.append(&gtk::Label::builder().label(f("{n} in {folder}", &[("n", &p("{n} video", "{n} videos", v.len() as i64)), ("folder", &folder.to_string_lossy())])).xalign(0.0).wrap(true).hexpand(true).css_classes(["dim-label", "caption"]).build());
            let (w, v2) = (win.clone(), v.clone());
            head.append(&pill_button(t("Play all"), move || crate::ui::actions::play_group(&w, &v2, false)));
            col.append(&head);
            grid_or_list(&win, &col, &v, &resume::all(), s.video_grid, crate::ui::widgets::page_width(&win));
            content.append(&col);
        })
    };
    build();
    rebuild_on(&content, &[Event::Library, Event::Progress], build);
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&BackBar::new(&name, None).hb);
    tv.set_content(Some(&scrolled(&content)));
    adw::NavigationPage::builder().title(&name).child(&tv).build()
}
