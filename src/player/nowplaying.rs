// SPDX-License-Identifier: GPL-3.0-only
//! Music (and videos played as audio): the mini player above the tabs, the Now playing screen and
//! the queue.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use super::{Item, Repeat};
use crate::i18n::{f, t};
use crate::ui::cards;
use crate::ui::util::duration;
use crate::ui::widgets::*;
use crate::ui::window::Window;

fn play_icon(playing: bool) -> &'static str {
    if playing { "media-playback-pause-symbolic" } else { "media-playback-start-symbolic" }
}

fn icon_button(icon: &str, tooltip: &str, css: &[&str], on: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).valign(gtk::Align::Center).build();
    b.update_property(&[gtk::accessible::Property::Label(tooltip)]);
    for c in css {
        b.add_css_class(c);
    }
    b.connect_clicked(move |_| {
        crate::app::haptic("button-pressed");
        on()
    });
    b
}

fn with(f: impl Fn(&Rc<super::Player>) + 'static) -> impl Fn() + 'static {
    move || {
        if let Some(p) = super::active() {
            f(&p)
        }
    }
}

/// A square that shows the current item's art (album art, or a video's thumbnail).
fn art_slot(size: i32, css: &str) -> (gtk::Box, Rc<dyn Fn(Option<&Item>)>) {
    let slot = gtk::Box::builder().css_classes([css]).halign(gtk::Align::Center).valign(gtk::Align::Center).overflow(gtk::Overflow::Hidden).build();
    slot.set_size_request(size, size);
    let last: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let s2 = slot.clone();
    let set: Rc<dyn Fn(Option<&Item>)> = Rc::new(move |item: Option<&Item>| {
        let key = item.map(|i| format!("{}{:?}", i.uri, i.art));
        if *last.borrow() == key && key.is_some() {
            return;
        }
        last.replace(key);
        clear(&s2);
        s2.append(&cards::item_art(item, size, size));
    });
    (slot, set)
}

/// The mini player: a floating card while something plays in the background. Tap it for Now playing.
pub fn mini_player(win: &Window) -> gtk::Widget {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
    card.add_css_class("mini-player");
    card.set_visible(false);
    let row = hbox(12);
    row.set_margin_start(8);
    row.set_margin_end(6);
    row.set_margin_top(8);
    row.set_margin_bottom(6);
    let (art, set_art) = art_slot(44, "mini-art");
    row.append(&art);
    let texts = vbox(2);
    texts.set_hexpand(true);
    texts.set_valign(gtk::Align::Center);
    let title = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["heading"]).build();
    let artist = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["mono", "dim-label", "caption"]).build();
    texts.append(&title);
    texts.append(&artist);
    row.append(&texts);
    let play = icon_button("media-playback-start-symbolic", t("Play"), &["mini-play", "circular"], with(|p| p.toggle()));
    row.append(&play);
    let next = icon_button("media-skip-forward-symbolic", t("Next"), &["flat"], with(|p| p.next()));
    row.append(&next);
    let close = icon_button("window-close-symbolic", t("Stop"), &["flat"], with(|p| p.stop()));
    row.append(&close);
    card.append(&row);
    let bar = gtk::ProgressBar::builder().css_classes(["mini-progress"]).margin_start(20).margin_end(20).build();
    card.append(&bar);
    let click = gtk::GestureClick::new();
    click.connect_released(|g, _, x, y| {
        if let Some(w) = g.widget() {
            if let Some(hit) = w.pick(x, y, gtk::PickFlags::DEFAULT) {
                if hit.ancestor(gtk::Button::static_type()).is_some() {
                    return;
                }
            }
        }
        if let Some(win) = Window::current() {
            open_now_playing(&win);
        }
    });
    card.add_controller(click);
    let fill = {
        let (card, title, artist, play, next, bar) = (card.clone(), title.clone(), artist.clone(), play.clone(), next.clone(), bar.clone());
        move || {
            let p = super::active();
            // Not while the video screen shows it.
            let show = p.as_ref().is_some_and(|p| p.current().is_some() && !p.shows_video());
            card.set_visible(show);
            let Some(p) = p.filter(|_| show) else { return };
            let item = p.current();
            title.set_label(&item.as_ref().map(|i| i.title.clone()).unwrap_or_default());
            artist.set_label(&item.as_ref().and_then(|i| i.artist.clone()).unwrap_or_else(|| if item.as_ref().is_some_and(|i| i.video) { t("Video, playing as audio").to_string() } else { String::new() }));
            set_art(item.as_ref());
            let st = p.state();
            play.set_icon_name(play_icon(st.play_when_ready && !st.ended));
            next.set_sensitive(p.has_next());
            bar.set_fraction(if st.duration_ms > 0 { (st.position_ms as f64 / st.duration_ms as f64).clamp(0.0, 1.0) } else { 0.0 });
        }
    };
    fill();
    super::follow(&card, Rc::new(fill));
    let _ = win;
    card.upcast()
}

/// The Now playing screen.
pub fn open_now_playing(win: &Window) {
    // Open already: back to it. (find_page also finds one still leaving, which can't be shown again.)
    let stack = win.nav().navigation_stack();
    if let Some(pg) = stack.iter::<adw::NavigationPage>().flatten().find(|p| p.tag().as_deref() == Some("now-playing")) {
        win.nav().pop_to_page(&pg);
        return;
    }
    if super::active().is_none() {
        return;
    }
    let col = vbox(10);
    col.set_margin_start(24);
    col.set_margin_end(24);
    col.set_margin_bottom(24);
    col.set_margin_top(4);
    let (art, set_art) = art_slot(300, "now-art");
    art.set_margin_bottom(10);
    col.append(&art);
    let title = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).css_classes(["title-2"]).build();
    let sub = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).css_classes(["dim-label"]).build();
    col.append(&title);
    col.append(&sub);
    let seek = gtk::Scale::builder().orientation(gtk::Orientation::Horizontal).draw_value(false).css_classes(["now-seek"]).margin_top(8).build();
    seek.set_range(0.0, 1.0);
    col.append(&seek);
    let times = hbox(0);
    let pos = gtk::Label::builder().css_classes(["mono", "dim-label"]).build();
    let rem = gtk::Label::builder().css_classes(["mono", "dim-label"]).hexpand(true).xalign(1.0).build();
    times.append(&pos);
    times.append(&rem);
    col.append(&times);
    let controls = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).margin_top(6).build();
    let shuffle = icon_button("media-playlist-shuffle-symbolic", t("Shuffle"), &["flat", "now-toggle"], with(|p| p.set_shuffle(!p.shuffled())));
    let prev = icon_button("media-skip-backward-symbolic", t("Previous"), &["now-side"], with(|p| p.previous()));
    let play = icon_button("media-playback-start-symbolic", t("Play"), &["now-play", "circular"], with(|p| p.toggle()));
    let next = icon_button("media-skip-forward-symbolic", t("Next"), &["now-side"], with(|p| p.next()));
    let repeat = icon_button("media-playlist-repeat-symbolic", t("Repeat"), &["flat", "now-toggle"], with(|p| p.cycle_repeat()));
    for b in [&shuffle, &prev, &play, &next, &repeat] {
        controls.append(b);
    }
    col.append(&controls);
    let extras = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).margin_top(10).build();
    let w = win.clone();
    let queue = square_button("view-list-ordered-symbolic", t("Queue"), move || open_queue(&w));
    let options = square_button("view-more-symbolic", t("Playback options"), with(super::sheets::options_sheet));
    let w = win.clone();
    let eq = square_button("multimedia-equalizer-symbolic", t("Equalizer"), move || w.push(&super::equalizer_page(&w)));
    let video = square_button("video-x-generic-symbolic", t("Show the video"), with(|p| p.set_audio_only(false)));
    for b in [&queue, &eq, &options, &video] {
        extras.append(b);
    }
    col.append(&extras);
    let sleep = gtk::Label::builder().css_classes(["mono", "dim-label"]).visible(false).margin_top(6).build();
    col.append(&sleep);

    let updating = Rc::new(std::cell::Cell::new(false));
    let scrub: Rc<std::cell::Cell<Option<i64>>> = Rc::new(std::cell::Cell::new(None));
    {
        let (u, s) = (updating.clone(), scrub.clone());
        seek.connect_value_changed(move |sc| {
            if !u.get() {
                s.set(Some(sc.value() as i64));
            }
        });
        let g = gtk::GestureClick::builder().button(0).propagation_phase(gtk::PropagationPhase::Capture).build();
        let s1 = scrub.clone();
        g.connect_released(move |_, _, _, _| {
            if let (Some(p), Some(ms)) = (super::active(), s1.take()) {
                p.seek_to(ms);
            }
        });
        let s2 = scrub.clone();
        g.connect_stopped(move |_| {
            if let (Some(p), Some(ms)) = (super::active(), s2.take()) {
                p.seek_to(ms);
            }
        });
        seek.add_controller(g);
    }
    let fill = {
        let (title, sub, seek, pos, rem, play, shuffle, repeat, next, video, sleep) = (title.clone(), sub.clone(), seek.clone(), pos.clone(), rem.clone(), play.clone(), shuffle.clone(), repeat.clone(), next.clone(), video.clone(), sleep.clone());
        move || {
            let Some(p) = super::active() else {
                if let Some(w) = Window::current() {
                    if let Some(pg) = w.nav().find_page("now-playing") {
                        if w.nav().visible_page().as_ref() == Some(&pg) {
                            w.nav().pop();
                        } else {
                            w.nav().remove(&pg);
                        }
                    }
                }
                return;
            };
            let item = p.current();
            title.set_label(&item.as_ref().map(|i| i.title.clone()).unwrap_or_default());
            let line = item.as_ref().map(|i| [i.artist.clone(), i.album.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ")).unwrap_or_default();
            sub.set_label(&line);
            sub.set_visible(!line.is_empty());
            set_art(item.as_ref());
            let st = p.state();
            let dur = if st.duration_ms > 0 { st.duration_ms } else { item.as_ref().map(|i| i.duration_ms).unwrap_or(0) };
            let shown = scrub.get().unwrap_or(st.position_ms);
            pos.set_label(&duration(shown));
            rem.set_label(&if dur > 0 { format!("−{}", duration((dur - shown).max(0))) } else { t("Live").to_string() });
            if scrub.get().is_none() {
                updating.set(true);
                seek.set_range(0.0, dur.max(1) as f64);
                seek.set_value(st.position_ms as f64);
                updating.set(false);
            }
            seek.set_sensitive(dur > 0);
            play.set_icon_name(play_icon(st.play_when_ready && !st.ended));
            next.set_sensitive(p.has_next());
            if p.shuffled() { shuffle.add_css_class("on") } else { shuffle.remove_css_class("on") }
            match p.repeat() {
                Repeat::Off => {
                    repeat.remove_css_class("on");
                    repeat.set_icon_name("media-playlist-repeat-symbolic");
                }
                Repeat::All => {
                    repeat.add_css_class("on");
                    repeat.set_icon_name("media-playlist-repeat-symbolic");
                }
                Repeat::One => {
                    repeat.add_css_class("on");
                    repeat.set_icon_name("media-playlist-repeat-song-symbolic");
                }
            }
            video.set_visible(p.audio_only.get() && item.as_ref().is_some_and(|i| i.video));
            let sl = if p.sleep_at_end.get() { Some(t("Sleep timer: at the end of this item").to_string()) } else { p.sleep_left_ms().map(|ms| f("Sleep timer: {time}", &[("time", &duration(ms))])) };
            sleep.set_visible(sl.is_some());
            sleep.set_label(&sl.unwrap_or_default());
        }
    };
    super::follow(&col, Rc::new(fill));
    let tv = adw::ToolbarView::new();
    let bar = BackBar::new(t("Now playing"), None);
    tv.add_top_bar(&bar.hb);
    tv.set_content(Some(&scrolled(&col)));
    let page = adw::NavigationPage::builder().title(t("Now playing")).tag("now-playing").child(&tv).build();
    win.push(&page);
}

/// The queue: tap to play, a menu per item to move or remove it; save it as a playlist.
pub fn open_queue(win: &Window) {
    let Some(p) = super::active() else { return };
    let col = column();
    let lb = list();
    col.append(&lb);
    let fill = {
        let lb = lb.clone();
        move || {
            while let Some(c) = lb.first_child() {
                lb.remove(&c);
            }
            let Some(p) = super::active() else { return };
            let cur = p.index();
            for (i, item) in p.queue().into_iter().enumerate() {
                let r = adw::ActionRow::builder().title(glib::markup_escape_text(&item.title)).activatable(true).build();
                r.set_title_lines(1);
                if let Some(a) = &item.artist {
                    r.set_subtitle(&glib::markup_escape_text(a));
                    r.set_subtitle_lines(1);
                }
                let art = cards::item_art(Some(&item), 40, 40);
                art.add_css_class("queue-art");
                r.add_prefix(&art);
                if i == cur {
                    r.add_css_class("current-row");
                    r.add_suffix(&icon("media-playback-start-symbolic", 16, &["accent-icon"]));
                }
                r.connect_activated(move |_| {
                    if let Some(p) = super::active() {
                        p.skip_to(i);
                    }
                });
                let more = gtk::Button::builder().icon_name("view-more-symbolic").tooltip_text(t("More")).css_classes(["flat"]).valign(gtk::Align::Center).build();
                let len = p.queue().len();
                more.connect_clicked(move |b| {
                    let Some(w) = b.root().and_downcast::<gtk::Window>() else { return };
                    let mut opts: Vec<(u8, String)> = vec![];
                    if i > 0 {
                        opts.push((1, t("Move up").into()));
                    }
                    if i + 1 < len {
                        opts.push((2, t("Move down").into()));
                    }
                    if i != cur {
                        opts.push((3, t("Play next").into()));
                        opts.push((4, t("Remove from the queue").into()));
                    }
                    choice_sheet(&w, t("Queue"), opts, None, move |o| {
                        let Some(p) = super::active() else { return };
                        match o {
                            1 => p.move_item(i, i - 1),
                            2 => p.move_item(i, i + 1),
                            3 => p.move_item(i, if i > p.index() { p.index() + 1 } else { p.index() }),
                            _ => p.remove_at(i),
                        }
                    });
                });
                r.add_suffix(&more);
                lb.append(&r);
            }
        }
    };
    let fill = Rc::new(fill);
    fill();
    {
        let f2 = fill.clone();
        let last = Rc::new(RefCell::new((usize::MAX, vec![])));
        p.watch(&lb, move || {
            // Only when the queue or the current item changed (not every tick).
            if let Some(p) = super::active() {
                let now = (p.index(), p.queue().iter().map(|i| i.key).collect::<Vec<_>>());
                if *last.borrow() != now {
                    last.replace(now);
                    f2();
                }
            }
        });
    }
    let tv = adw::ToolbarView::new();
    let bar = BackBar::new(t("Queue"), None);
    let w = win.clone();
    bar.pack_end(&square_button("document-save-symbolic", t("Save as playlist"), move || {
        let Some(p) = super::active() else { return };
        let items: Vec<_> = p.queue().iter().map(|i| i.to_entry()).collect();
        let w2 = w.clone();
        ask_text(w.widget(), t("Save as playlist"), None, "", t("Name"), t("Save"), move |name| {
            crate::data::playlists::create(&name, items.clone());
            w2.toast(&f("Saved as {name}", &[("name", &name)]));
        });
    }));
    tv.add_top_bar(&bar.hb);
    tv.set_content(Some(&scrolled(&col)));
    win.push(&adw::NavigationPage::builder().title(t("Queue")).tag("queue").child(&tv).build());
}
