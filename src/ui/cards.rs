// SPDX-License-Identifier: GPL-3.0-only
//! Pictures and tiles: video thumbnails with their length and how far you got, album art, and the
//! rows and cards the library screens are made of.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use adw::prelude::*;
use gtk::glib;

use crate::data::resume::Record;
use crate::media::library::Media;
use crate::media::thumbs::{self, Source};
use crate::player::Item;
use crate::ui::util::duration;
use crate::ui::widgets::*;

/// A picture filled from `src` once its thumbnail is made, over a placeholder with `icon_name`.
/// The request is dropped when the widget goes away first.
pub fn picture(src: Option<Source>, w: i32, h: i32, icon_name: &str) -> gtk::Overlay {
    // Exactly w×h: the picture inside never makes it grow.
    let o = gtk::Overlay::builder().css_classes(["art"]).overflow(gtk::Overflow::Hidden).hexpand(false).vexpand(false).halign(gtk::Align::Start).valign(gtk::Align::Start).build();
    o.set_size_request(w, h);
    let ph = gtk::Box::builder().css_classes(["art-placeholder"]).hexpand(true).vexpand(true).build();
    let i = icon(icon_name, (h.min(w) / 3).clamp(16, 72), &["dim-label"]);
    i.set_hexpand(true);
    i.set_valign(gtk::Align::Center);
    ph.append(&i);
    o.set_child(Some(&ph));
    if let Some(src) = src {
        let pic = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).can_shrink(true).build();
        o.add_overlay(&pic);
        o.set_measure_overlay(&pic, false);
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        o.connect_destroy(move |_| c2.store(true, Ordering::Relaxed));
        let p2 = pic.downgrade();
        crate::ui::near::load(move || {
            thumbs::request(&src, w.max(h).max(96) as u32, cancel, move |tex| {
                if let Some(p) = p2.upgrade() {
                    p.set_paintable(Some(&tex));
                }
            })
        });
    }
    o
}

/// The art for a library file: album art for music, a frame for videos.
pub fn media_art(m: &Media, w: i32, h: i32) -> gtk::Overlay {
    if m.is_video() {
        picture(Some(Source::video(&m.path, m.mtime)), w, h, "video-x-generic-symbolic")
    } else {
        picture(m.meta.art.as_deref().map(Source::art), w, h, "audio-x-generic-symbolic")
    }
}

/// The art for a queue item (or nothing playing).
pub fn item_art(item: Option<&Item>, w: i32, h: i32) -> gtk::Overlay {
    let Some(item) = item else { return picture(None, w, h, "audio-x-generic-symbolic") };
    let src = match (&item.art, item.video, item.path()) {
        (Some(a), _, _) => Some(Source::art(a)),
        (None, true, Some(p)) => Some(Source::video(&p, item.mtime)),
        _ => None,
    };
    let icon_name = if item.is_stream() { "network-server-symbolic" } else if item.video { "video-x-generic-symbolic" } else { "audio-x-generic-symbolic" };
    picture(src, w, h, icon_name)
}

/// A video's length in a corner, and a bar of how far you got (or a mark when watched).
fn badges(o: &gtk::Overlay, length_ms: i64, rec: Option<&Record>) {
    if length_ms > 0 {
        let l = gtk::Label::builder().label(duration(length_ms)).css_classes(["tile-duration"]).halign(gtk::Align::End).valign(gtk::Align::End).margin_end(6).margin_bottom(8).can_target(false).build();
        o.add_overlay(&l);
    }
    if let Some(r) = rec {
        if r.played {
            let i = icon("object-select-symbolic", 14, &["tile-played"]);
            i.set_halign(gtk::Align::Start);
            i.set_valign(gtk::Align::Start);
            i.set_margin_start(6);
            i.set_margin_top(6);
            o.add_overlay(&i);
        } else if r.resume_at().is_some() {
            let bar = gtk::ProgressBar::builder().fraction(r.fraction()).css_classes(["tile-progress"]).valign(gtk::Align::End).can_target(false).build();
            o.add_overlay(&bar);
        }
    }
}

/// A video tile for the grid: thumbnail with badges, then the name and a line under it.
pub fn video_tile(m: &Media, rec: Option<&Record>, w: i32, on: impl Fn() + 'static, menu: impl Fn(&gtk::Widget) + 'static) -> gtk::Widget {
    let h = w * 9 / 16;
    let b = vbox(6);
    b.add_css_class("video-tile");
    let art = media_art(m, w, h);
    art.add_css_class("video-thumb");
    badges(&art, m.meta.duration_ms, rec);
    b.append(&art);
    let title = gtk::Label::builder().label(m.title()).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).lines(3).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["tile-title"]).build();
    title.set_max_width_chars(1);
    title.set_width_request(w);
    b.append(&title);
    let sub = if m.meta.height > 0 { format!("{}p · {}", m.meta.height.min(m.meta.width), crate::ui::util::size(m.size)) } else { crate::ui::util::size(m.size) };
    b.append(&gtk::Label::builder().label(sub).xalign(0.0).max_width_chars(1).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["mono", "dim-label", "caption"]).build());
    clickable(b.upcast(), on, menu)
}

/// Taps run `on`; a long press or right click runs `menu`.
pub fn clickable(w: gtk::Widget, on: impl Fn() + 'static, menu: impl Fn(&gtk::Widget) + 'static) -> gtk::Widget {
    let btn = gtk::Button::builder().child(&w).css_classes(["flat", "card-button"]).build();
    btn.connect_clicked(move |_| on());
    let menu = Rc::new(menu);
    let lp = gtk::GestureLongPress::new();
    {
        let (m, b) = (menu.clone(), btn.clone());
        lp.connect_pressed(move |g, _, _| {
            crate::haptic::haptic(crate::app_id(), crate::haptic::FIRM);
            g.set_state(gtk::EventSequenceState::Claimed);
            m(b.upcast_ref());
        });
    }
    btn.add_controller(lp);
    let rc = gtk::GestureClick::builder().button(3).build();
    {
        let (m, b) = (menu.clone(), btn.clone());
        rc.connect_pressed(move |_, _, _, _| m(b.upcast_ref()));
    }
    btn.add_controller(rc);
    btn.upcast()
}

/// A list row for a file: art, title, a line under it, its length, and a menu button.
pub fn media_row(m: &Media, sub: &str, rec: Option<&Record>, on: impl Fn() + 'static, menu: impl Fn(&gtk::Widget) + 'static + Clone) -> adw::ActionRow {
    let r = adw::ActionRow::builder().title(glib::markup_escape_text(&m.title())).activatable(true).build();
    r.set_title_lines(3);
    if !sub.is_empty() {
        r.set_subtitle(&glib::markup_escape_text(sub));
        r.set_subtitle_lines(2);
    }
    let (w, h) = if m.is_video() { (80, 45) } else { (44, 44) };
    let art = media_art(m, w, h);
    art.add_css_class(if m.is_video() { "row-thumb" } else { "row-art" });
    art.set_valign(gtk::Align::Center);
    if m.is_video() {
        badges(&art, 0, rec);
    }
    r.add_prefix(&art);
    if m.meta.duration_ms > 0 {
        r.add_suffix(&gtk::Label::builder().label(duration(m.meta.duration_ms)).css_classes(["mono", "dim-label"]).build());
    }
    r.add_suffix(&menu_button(menu.clone()));
    r.connect_activated(move |_| on());
    let lp = gtk::GestureLongPress::new();
    let r2 = r.clone();
    lp.connect_pressed(move |g, _, _| {
        crate::haptic::haptic(crate::app_id(), crate::haptic::FIRM);
        g.set_state(gtk::EventSequenceState::Claimed);
        menu(r2.upcast_ref());
    });
    r.add_controller(lp);
    r
}

/// The ⋮ button at the end of a row.
pub fn menu_button(menu: impl Fn(&gtk::Widget) + 'static) -> gtk::Button {
    let b = gtk::Button::builder().icon_name("view-more-symbolic").tooltip_text(crate::i18n::t("More")).css_classes(["flat"]).valign(gtk::Align::Center).build();
    b.connect_clicked(move |b| menu(b.upcast_ref()));
    b
}

/// An album (or artist) card for the grid: square art, then two lines.
pub fn album_card(art: Option<&std::path::Path>, title: &str, sub: &str, w: i32, on: impl Fn() + 'static, menu: impl Fn(&gtk::Widget) + 'static) -> gtk::Widget {
    let b = vbox(6);
    let pic = picture(art.map(Source::art), w, w, "media-optical-cd-audio-symbolic");
    pic.add_css_class("album-art");
    b.append(&pic);
    let l = gtk::Label::builder().label(title).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["tile-title"]).build();
    l.set_max_width_chars(1);
    l.set_width_request(w);
    b.append(&l);
    let s = gtk::Label::builder().label(sub).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["dim-label", "caption"]).build();
    s.set_max_width_chars(1);
    b.append(&s);
    clickable(b.upcast(), on, menu)
}

/// A grid that flows tiles in as many columns as fit (Android's adaptive grid).
pub fn flow() -> gtk::FlowBox {
    gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).homogeneous(true).column_spacing(12).row_spacing(16).min_children_per_line(2).max_children_per_line(6).valign(gtk::Align::Start).css_classes(["media-flow"]).build()
}

/// The width of a tile when `cols` fit side by side in the page's column (20 gutters, 12 apart).
fn tile_width(page_width: i32, cols: i32) -> i32 {
    ((page_width.clamp(320, 680) - 40 - 12 * (cols - 1)) / cols).max(96)
}

/// A grid with as many tiles side by side as `columns` says for the page's width, and how wide a tile is. When the phone is
/// turned, the tiles in it follow.
pub fn grid(win: &crate::ui::window::Window, columns: fn(i32) -> i32) -> (gtk::FlowBox, i32) {
    fn fit(fb: &gtk::FlowBox, cols: i32) {
        // (Never fewer at most than at least.)
        fb.set_min_children_per_line(1);
        fb.set_max_children_per_line(cols as u32);
        fb.set_min_children_per_line(cols as u32);
    }
    let fb = flow();
    let width = page_width(win.widget());
    let cols = columns(width);
    let tile = tile_width(width, cols);
    fit(&fb, cols);
    let (weak, w2, before) = (fb.downgrade(), fb.downgrade(), std::cell::Cell::new((cols, tile)));
    on_width(win.widget(), &fb, move || w2.upgrade().and_then(|fb| in_sight(&fb)), move |width, seen| {
        let cols = columns(width);
        let now = (cols, tile_width(width, cols));
        let Some(fb) = weak.upgrade().filter(|_| before.replace(now) != now) else { return };
        fit(&fb, cols);
        let mut c = fb.first_child();
        while let Some(child) = c {
            c = child.next_sibling();
            resize(&child, now.1);
        }
        if let Some((sc, tile, top)) = seen {
            stay_at(&sc, tile, top);
        }
    });
    (fb, tile)
}

/// Where a widget's upper and lower end are in the page.
fn place(w: &gtk::Widget, sc: &gtk::ScrolledWindow) -> Option<(f32, f32)> {
    w.compute_bounds(sc).map(|b| (b.y(), b.y() + b.height()))
}

/// The first tile in sight and how far down it is. (Past the last tile: that one, so what comes after the grid stays too.)
fn in_sight(fb: &gtk::FlowBox) -> Option<(gtk::ScrolledWindow, gtk::Widget, f32)> {
    let sc = fb.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>()?;
    // (A long library is several grids: the first one in sight.)
    let grid = |w: Option<gtk::Widget>| w.filter(|w| w.is::<gtk::FlowBox>());
    if grid(fb.prev_sibling()).and_then(|g| place(&g, &sc)).is_some_and(|(_, end)| end > 0.0) {
        return None;
    }
    let mut c = fb.first_child();
    while let Some(tile) = c {
        c = tile.next_sibling();
        let (top, end) = place(&tile, &sc)?;
        let seen = top + end > 0.0;
        if (seen && top < sc.height() as f32) || (!seen && c.is_none() && grid(fb.next_sibling()).is_none()) {
            return Some((sc, tile, top));
        }
    }
    None
}

/// The page scrolls so that `tile` is as far down as it was, while the tiles get their new places in the next frames.
fn stay_at(sc: &gtk::ScrolledWindow, tile: gtk::Widget, top: f32) {
    let frames = std::cell::Cell::new(0);
    sc.add_tick_callback(move |sc, _| {
        frames.set(frames.get() + 1);
        // (Before the second one nothing has its new place yet.)
        if let (true, Some((now, _))) = (frames.get() > 1, place(&tile, sc)) {
            let adj = sc.vadjustment();
            adj.set_value(adj.value() + f64::from(now - top));
        }
        if frames.get() < 6 { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
    });
}

/// A [video_tile] or [album_card] in a grid gets another width.
fn resize(child: &gtk::Widget, w: i32) {
    let Some(b) = child.first_child().and_downcast::<gtk::Button>().and_then(|b| b.child()) else { return };
    let Some(art) = b.first_child() else { return };
    art.set_size_request(w, if art.has_css_class("album-art") { w } else { w * 9 / 16 });
    if let Some(title) = art.next_sibling() {
        title.set_width_request(w);
    }
}
