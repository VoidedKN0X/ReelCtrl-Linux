// SPDX-License-Identifier: GPL-3.0-only
//! The video player screen: full screen, always dark. Tap for the controls (back, title, audio and
//! subtitles, options; rewind, play/pause, forward; time, chapter, seek bar; lock, aspect ratio,
//! previous, next, play as audio). Gestures: swipe up and down on the left for brightness and on
//! the right for volume, sideways to seek, double-tap a side to jump, double-tap the middle to
//! pause, pinch to zoom (and move with two fingers). The lock turns every control and gesture off
//! until you tap the lock again.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};

use super::view::VideoView;
use super::{Player, brightness, sheets};
use crate::data::settings;
use crate::i18n::{f, t};
use crate::ui::util::duration;
use crate::ui::window::Window;

fn square(icon: &str, tooltip: &str) -> gtk::Button {
    let b = gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).css_classes(["player-square"]).valign(gtk::Align::Center).build();
    b.update_property(&[gtk::accessible::Property::Label(tooltip)]);
    b
}

struct Ui {
    page: adw::NavigationPage,
    root: gtk::Overlay,
    view: VideoView,
    controls: gtk::Box,
    title: gtk::Label,
    subtitle: gtk::Label,
    play: gtk::Button,
    prev: gtk::Button,
    next: gtk::Button,
    audio_only: gtk::Button,
    position: gtk::Label,
    remaining: gtk::Label,
    chapter: gtk::Button,
    seek: gtk::Scale,
    ab_label: gtk::Label,
    spinner: adw::Spinner,
    hint: gtk::Label,
    notice: adw::WrapBox,
    notice_text: gtk::Label,
    start_over: gtk::Button,
    placeholder: gtk::Box,
    placeholder_title: gtk::Label,
    error: gtk::Box,
    error_text: gtk::Label,
    error_next: gtk::Button,
    unlock: gtk::Button,
    dim: gtk::Box,
    shown: Cell<bool>,
    locked: Cell<bool>,
    last_poke: Cell<i64>,
    scrub: Rc<Cell<Option<i64>>>,
    updating_seek: Rc<Cell<bool>>,
    sheet_open: Cell<bool>,
    notice_seen: RefCell<Option<super::Notice>>,
    dim_level: Cell<f64>,
}

thread_local! {
    static UI: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) };
}

fn now_ms() -> i64 {
    glib::monotonic_time() / 1000
}

fn cur() -> Option<Rc<Ui>> {
    UI.with(|u| u.borrow().clone())
}

/// A sheet is open over the player (the controls stay).
pub fn sheet_opened(d: &adw::Dialog) {
    if let Some(ui) = cur() {
        ui.sheet_open.set(true);
        d.connect_closed(|_| {
            if let Some(ui) = cur() {
                ui.sheet_open.set(false);
                ui.last_poke.set(now_ms());
            }
        });
    }
}

/// Shows the player full screen (or brings it up to date when it shows already).
pub fn show(p: &Rc<Player>) {
    let Some(win) = Window::current() else { return };
    if let Some(ui) = cur() {
        let nav = win.nav();
        if nav.navigation_stack().iter::<adw::NavigationPage>().flatten().any(|x| x == ui.page) {
            if nav.visible_page().as_ref() != Some(&ui.page) {
                nav.pop_to_page(&ui.page);
            }
            refresh(&ui, p);
            return;
        }
        UI.with(|u| u.replace(None));
    }
    let ui = Rc::new(build(p));
    UI.with(|u| u.replace(Some(ui.clone())));
    // Leaving by Back (or a swipe): carries on as audio or stops.
    {
        // Weak, and gone once this screen is: the navigation view lives as long as the window, a
        // handler holding the page would keep every player screen ever opened.
        let pg = ui.page.downgrade();
        let id: Rc<RefCell<Option<gtk::glib::SignalHandlerId>>> = Rc::default();
        let id2 = id.clone();
        let h = win.nav().connect_popped(move |nav, popped| {
            let Some(pg) = pg.upgrade() else {
                if let Some(id) = id2.take() {
                    nav.disconnect(id);
                }
                return;
            };
            if popped == &pg {
                if let Some(id) = id2.take() {
                    nav.disconnect(id);
                }
                let mine = cur().is_some_and(|u| u.page == pg);
                if mine {
                    UI.with(|u| u.replace(None));
                    after_close();
                    if let Some(p) = super::active() {
                        p.left_screen();
                    }
                }
            }
        });
        id.replace(Some(h));
    }
    // Covered (a page on top, the lock): pauses; back on top: full screen again.
    {
        let w = win.clone();
        ui.page.connect_hidden(move |pg| {
            let still = w.nav().navigation_stack().iter::<adw::NavigationPage>().flatten().any(|x| &x == pg);
            if still && w.nav().visible_page().as_ref() != Some(pg) {
                if let Some(p) = super::active() {
                    p.set_playing(false);
                }
                brightness::in_front(false);
                w.widget().unfullscreen();
            }
        });
        let w = win.clone();
        ui.page.connect_shown(move |_| {
            w.widget().fullscreen();
            brightness::in_front(true);
        });
        let (w, w2) = (win.clone(), win.clone());
        crate::ui::covered::watch(
            &ui.page,
            move || {
                // (With "Keep playing in the background" it goes on.)
                if let Some(p) = super::active().filter(|_| !crate::data::settings::load().background_video) {
                    p.set_playing(false);
                }
                brightness::in_front(false);
                w.widget().unfullscreen();
            },
            move || {
                w2.widget().fullscreen();
                brightness::in_front(true);
            },
        );
    }
    win.push(&ui.page);
    win.widget().fullscreen();
    {
        let u = Rc::downgrade(&ui);
        p.watch(&ui.root, move || {
            if let (Some(ui), Some(p)) = (u.upgrade(), super::active()) {
                refresh(&ui, &p);
            }
        });
    }
    // The position, four times a second; the controls hide after 3.5 s while playing.
    {
        let u = Rc::downgrade(&ui);
        glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
            let Some(ui) = u.upgrade() else { return glib::ControlFlow::Break };
            let Some(p) = super::active() else { return glib::ControlFlow::Break };
            if ui.shown.get() && p.is_playing() && !ui.sheet_open.get() && ui.scrub.get().is_none() && now_ms() - ui.last_poke.get() > 3500 {
                set_controls(&ui, false);
            }
            refresh_position(&ui, &p);
            glib::ControlFlow::Continue
        });
    }
    // For checking on a device: REELCTRL_PLAYER_SHEET=tracks|options|chapters|info|eq opens that after 5 s.
    if let Ok(which) = hook!("REELCTRL_PLAYER_SHEET") {
        unsafe { std::env::remove_var("REELCTRL_PLAYER_SHEET") };
        glib::timeout_add_local_once(std::time::Duration::from_secs(5), move || {
            if let Some(p) = super::active() {
                match which.as_str() {
                    "tracks" => sheets::tracks_sheet(&p),
                    "options" => sheets::options_sheet(&p),
                    "chapters" => sheets::chapters_sheet(&p),
                    "info" => {
                        if let Some(i) = p.current() {
                            sheets::info_sheet(&i);
                        }
                    }
                    "lock" => {
                        if let Some(ui) = cur() {
                            set_locked(&ui, true);
                        }
                    }
                    _ => {}
                }
            }
        });
    }
    ui.last_poke.set(now_ms());
    refresh(&ui, p);
    ui.root.grab_focus();
}

/// The player is the page you see.
pub fn on_top() -> bool {
    cur().is_some_and(|ui| Window::current().is_some_and(|w| !crate::ui::cover::shown(w.widget()) && w.nav().visible_page().as_ref() == Some(&ui.page)))
}

/// Takes the player screen away (the item isn't a video any more, or playback stopped).
pub fn hide() {
    let Some(ui) = UI.with(|u| u.borrow_mut().take()) else { return };
    after_close();
    if let Some(win) = Window::current() {
        let nav = win.nav();
        if nav.navigation_stack().iter::<adw::NavigationPage>().flatten().any(|x| x == ui.page) {
            if nav.visible_page().as_ref() == Some(&ui.page) {
                nav.pop();
            } else {
                nav.remove(&ui.page);
            }
        }
    }
}

fn after_close() {
    brightness::restore();
    if let Some(w) = Window::current() {
        w.widget().unfullscreen();
    }
}

fn poke(ui: &Ui) {
    ui.last_poke.set(now_ms());
    set_controls(ui, true);
}

fn set_controls(ui: &Ui, on: bool) {
    ui.shown.set(on);
    ui.controls.set_visible(on && !ui.locked.get());
    ui.unlock.set_visible(on && ui.locked.get());
    ui.root.set_cursor_from_name(if on { None } else { Some("none") });
}

fn set_locked(ui: &Ui, on: bool) {
    ui.locked.set(on);
    // (For the swipe back and the keys; closing the film from the app's own code still works.)
    ui.page.set_can_pop(!on);
    show_hint(&ui.hint, if on { t("Controls locked") } else { t("Controls unlocked") });
    poke(ui);
}

/// Shows `text` in the middle for a moment (gesture feedback).
fn show_hint(hint: &gtk::Label, text: &str) {
    hint.set_label(text);
    hint.set_visible(true);
    let h = hint.clone();
    let stamp = now_ms();
    unsafe { h.set_data("hint-at", stamp) };
    glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || {
        if unsafe { h.data::<i64>("hint-at").map(|v| *v.as_ref()) } == Some(stamp) {
            h.set_visible(false);
        }
    });
}

fn build(p: &Rc<Player>) -> Ui {
    let root = gtk::Overlay::builder().css_classes(["player-root"]).focusable(true).hexpand(true).vexpand(true).build();
    let view = VideoView::new();
    view.set_paintable(&p.engine().paintable());
    root.set_child(Some(&view));
    // Brightness without a backlight to set: the picture is dimmed instead.
    let dim = gtk::Box::builder().css_classes(["player-dim"]).hexpand(true).vexpand(true).can_target(false).opacity(0.0).build();
    root.add_overlay(&dim);
    // Something without pictures (a radio stream): its name on a dark tile.
    let placeholder = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(14).halign(gtk::Align::Center).valign(gtk::Align::Center).can_target(false).visible(false).build();
    let tile = gtk::Box::builder().css_classes(["player-audio-tile"]).halign(gtk::Align::Center).build();
    let ic = crate::ui::widgets::icon("audio-x-generic-symbolic", 56, &[]);
    ic.set_hexpand(true);
    tile.append(&ic);
    placeholder.append(&tile);
    let placeholder_title = gtk::Label::builder().css_classes(["player-title"]).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).max_width_chars(30).build();
    placeholder.append(&placeholder_title);
    root.add_overlay(&placeholder);

    let controls = gtk::Box::new(gtk::Orientation::Vertical, 0);
    controls.add_css_class("player-controls");
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    top.set_margin_start(16);
    top.set_margin_end(16);
    top.set_margin_top(10);
    let back = square("go-previous-symbolic", t("Back"));
    top.append(&back);
    let titles = gtk::Box::new(gtk::Orientation::Vertical, 0);
    titles.set_hexpand(true);
    titles.set_valign(gtk::Align::Center);
    let title = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["player-title"]).build();
    let subtitle = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["player-sub"]).visible(false).build();
    titles.append(&title);
    titles.append(&subtitle);
    top.append(&titles);
    let tracks = square("media-view-subtitles-symbolic", t("Audio and subtitles"));
    let options = square("view-more-symbolic", t("Playback options"));
    top.append(&tracks);
    top.append(&options);
    controls.append(&top);

    let step = settings::load().seek_step as i64;
    let center = gtk::Box::builder().spacing(28).halign(gtk::Align::Center).valign(gtk::Align::Center).vexpand(true).build();
    let rew = square("media-seek-backward-symbolic", &f("Back {n} seconds", &[("n", &step)]));
    rew.add_css_class("player-big");
    let play = gtk::Button::builder().icon_name("media-playback-pause-symbolic").css_classes(["player-play", "circular"]).valign(gtk::Align::Center).build();
    let fwd = square("media-seek-forward-symbolic", &f("Forward {n} seconds", &[("n", &step)]));
    fwd.add_css_class("player-big");
    center.append(&rew);
    center.append(&play);
    center.append(&fwd);
    controls.append(&center);

    let bottom = gtk::Box::new(gtk::Orientation::Vertical, 4);
    bottom.set_margin_start(20);
    bottom.set_margin_end(20);
    bottom.set_margin_bottom(12);
    let seek_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let position = gtk::Label::builder().label("0:00").css_classes(["player-mono"]).build();
    seek_row.append(&position);
    let chapter = gtk::Button::builder().css_classes(["flat", "player-flat", "player-chapter"]).tooltip_text(t("Chapters")).hexpand(true).halign(gtk::Align::Center).can_shrink(true).visible(false).build();
    seek_row.append(&chapter);
    let spacer = gtk::Box::builder().hexpand(true).build();
    seek_row.append(&spacer);
    {
        let sp = spacer.clone();
        chapter.connect_visible_notify(move |c| sp.set_visible(!c.is_visible()));
    }
    let ab_label = gtk::Label::builder().css_classes(["player-ab"]).visible(false).build();
    seek_row.append(&ab_label);
    let remaining = gtk::Label::builder().css_classes(["player-mono", "player-muted"]).build();
    seek_row.append(&remaining);
    bottom.append(&seek_row);
    let seek = gtk::Scale::builder().orientation(gtk::Orientation::Horizontal).draw_value(false).css_classes(["player-seek"]).build();
    seek.set_range(0.0, 1.0);
    bottom.append(&seek);
    let actions = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).margin_top(4).build();
    let lock = square("system-lock-screen-symbolic", t("Lock controls"));
    let aspect = square("zoom-fit-best-symbolic", t("Aspect ratio"));
    let prev = square("media-skip-backward-symbolic", t("Previous"));
    let next = square("media-skip-forward-symbolic", t("Next"));
    let audio_only = square("audio-headphones-symbolic", t("Play as audio"));
    for b in [&lock, &aspect, &prev, &next, &audio_only] {
        actions.append(b);
    }
    bottom.append(&actions);
    controls.append(&bottom);
    root.add_overlay(&controls);

    let unlock = gtk::Button::builder().icon_name("changes-prevent-symbolic").tooltip_text(t("Unlock controls")).css_classes(["player-square", "player-big"]).halign(gtk::Align::Center).valign(gtk::Align::End).margin_bottom(40).visible(false).build();
    root.add_overlay(&unlock);
    let spinner = adw::Spinner::builder().halign(gtk::Align::Center).valign(gtk::Align::Center).can_target(false).build();
    spinner.set_size_request(48, 48);
    root.add_overlay(&spinner);
    let hint = gtk::Label::builder().wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).margin_start(12).margin_end(12).css_classes(["player-hint"]).halign(gtk::Align::Center).valign(gtk::Align::Center).can_target(false).visible(false).build();
    root.add_overlay(&hint);
    // (In very large text the button goes under the words.)
    let notice = adw::WrapBox::builder().child_spacing(8).align(0.5).css_classes(["player-notice"]).halign(gtk::Align::Center).valign(gtk::Align::Start).margin_top(76).margin_start(12).margin_end(12).visible(false).build();
    let notice_text = gtk::Label::builder().wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).natural_wrap_mode(gtk::NaturalWrapMode::None).justify(gtk::Justification::Center).build();
    let start_over = gtk::Button::builder().label(t("Start over")).css_classes(["flat", "accent-text"]).visible(false).build();
    notice.append(&notice_text);
    notice.append(&start_over);
    root.add_overlay(&notice);
    // On its side there is no room between the top row and the big buttons: "Start over" lay over pause and forward. There it
    // stands at the start edge, beside them.
    let (n2, top2, center2) = (notice.clone(), top.clone(), center.clone());
    root.connect_get_child_position(move |o, w| {
        if w != n2.upcast_ref::<gtk::Widget>() || o.height() >= 480 || o.width() <= o.height() {
            return None;
        }
        let wide = |w: &gtk::Widget| w.measure(gtk::Orientation::Horizontal, -1);
        let (least, natural, ..) = wide(w);
        // (All of it with the margins, as GTK counts here.)
        let width = natural.min((o.width() - wide(center2.upcast_ref()).1) / 2).max(least);
        let height = w.measure(gtk::Orientation::Vertical, width).1;
        Some(gtk::gdk::Rectangle::new(0, top2.margin_top() + top2.height() + 2 - w.margin_top(), width, height))
    });

    let error = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["player-error"]).visible(false).build();
    let inner = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(14).halign(gtk::Align::Center).valign(gtk::Align::Center).vexpand(true).margin_start(32).margin_end(32).build();
    inner.append(&gtk::Label::builder().label(t("This won't play")).css_classes(["title-2"]).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).build());
    let error_text = gtk::Label::builder().wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).css_classes(["player-muted"]).max_width_chars(44).build();
    inner.append(&error_text);
    let eb = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).halign(gtk::Align::Center).build();
    let retry = gtk::Button::builder().label(t("Try again")).css_classes(["pill-button"]).build();
    let error_next = gtk::Button::builder().label(t("Play the next one")).css_classes(["outline-button"]).build();
    let close = gtk::Button::builder().label(t("Close")).css_classes(["flat"]).build();
    eb.append(&retry);
    eb.append(&error_next);
    eb.append(&close);
    inner.append(&eb);
    error.append(&inner);
    root.add_overlay(&error);

    let page = adw::NavigationPage::builder().title(t("Player")).child(&root).build();
    page.add_css_class("player-page");

    let ui = Ui {
        page,
        root,
        view,
        controls,
        title,
        subtitle,
        play,
        prev,
        next,
        audio_only,
        position,
        remaining,
        chapter,
        seek,
        ab_label,
        spinner,
        hint,
        notice,
        notice_text,
        start_over,
        placeholder,
        placeholder_title,
        error,
        error_text,
        error_next,
        unlock,
        dim,
        shown: Cell::new(true),
        locked: Cell::new(false),
        last_poke: Cell::new(0),
        scrub: Rc::new(Cell::new(None)),
        updating_seek: Rc::new(Cell::new(false)),
        sheet_open: Cell::new(false),
        notice_seen: RefCell::new(None),
        dim_level: Cell::new(0.0),
    };
    wire(&ui, back, tracks, options, rew, fwd, lock, aspect, retry, close);
    ui
}

fn with_player(f: impl Fn(&Rc<Player>) + 'static) -> impl Fn() + 'static {
    move || {
        if let Some(p) = super::active() {
            f(&p)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn wire(ui: &Ui, back: gtk::Button, tracks: gtk::Button, options: gtk::Button, rew: gtk::Button, fwd: gtk::Button, lock: gtk::Button, aspect: gtk::Button, retry: gtk::Button, close: gtk::Button) {
    let on = |b: &gtk::Button, f: Box<dyn Fn(&Rc<Player>)>| {
        let g = with_player(f);
        b.connect_clicked(move |_| {
            crate::app::haptic(crate::haptic::TOUCH);
            g();
            if let Some(ui) = cur() {
                ui.last_poke.set(now_ms());
            }
        });
    };
    let step = || settings::load().seek_step as i64 * 1000;
    on(&back, Box::new(|_| {
        if let Some(w) = Window::current() {
            w.nav().pop();
        }
    }));
    on(&close, Box::new(|p| p.stop()));
    on(&rew, Box::new(move |p| p.seek_by(-step())));
    on(&fwd, Box::new(move |p| p.seek_by(step())));
    on(&ui.play, Box::new(|p| p.toggle()));
    on(&ui.prev, Box::new(|p| p.previous()));
    on(&ui.next, Box::new(|p| p.next()));
    on(&ui.error_next, Box::new(|p| p.next()));
    on(&retry, Box::new(|p| p.retry()));
    on(&tracks, Box::new(sheets::tracks_sheet));
    on(&options, Box::new(sheets::options_sheet));
    on(&ui.chapter, Box::new(sheets::chapters_sheet));
    on(&ui.audio_only, Box::new(|p| p.set_audio_only(true)));
    on(&ui.start_over, Box::new(|p| {
        p.notice.replace(None);
        p.seek_to(0);
    }));
    on(&lock, Box::new(|_| {
        if let Some(ui) = cur() {
            set_locked(&ui, true);
        }
    }));
    ui.unlock.connect_clicked(|_| {
        if let Some(ui) = cur() {
            set_locked(&ui, false);
        }
    });
    on(&aspect, Box::new(|_| {
        if let Some(ui) = cur() {
            let cur = ui.view.aspect();
            let i = super::view::ASPECTS.iter().position(|a| *a == cur).unwrap_or(0);
            let next = super::view::ASPECTS[(i + 1) % super::view::ASPECTS.len()];
            ui.view.set_aspect(next);
            show_hint(&ui.hint, sheets::aspect_name(next));
        }
    }));

    // Seek bar: moving it shows the time; letting go seeks.
    {
        let (scrub, upd) = (ui.scrub.clone(), ui.updating_seek.clone());
        ui.seek.connect_value_changed(move |s| {
            if upd.get() {
                return;
            }
            scrub.set(Some(s.value() as i64));
        });
    }
    {
        let scrub = ui.scrub.clone();
        super::bar::when_let_go(&ui.seek, move || {
            if let (Some(p), Some(ms)) = (super::active(), scrub.take()) {
                p.seek_to(ms);
            }
        });
    }

    // Tap: controls; double-tap: jump back or forward on the sides, pause in the middle.
    let tap = gtk::GestureClick::new();
    {
        let root = ui.root.clone();
        tap.connect_released(move |g, n, x, _| {
            let (Some(p), Some(ui)) = (super::active(), cur()) else { return };
            if ui.locked.get() {
                if n == 1 {
                    if ui.shown.get() { set_controls(&ui, false) } else { poke(&ui) }
                }
                return;
            }
            let w = root.width() as f64;
            let s = settings::load();
            if n == 2 {
                if (x < w * 0.35 || x > w * 0.65) && s.double_tap_seek {
                    let fwd = x > w * 0.65;
                    let step = s.seek_step as i64;
                    p.seek_by(if fwd { step * 1000 } else { -step * 1000 });
                    show_hint(&ui.hint, &f(if fwd { "+{n} s" } else { "−{n} s" }, &[("n", &step)]));
                } else {
                    p.toggle();
                    show_hint(&ui.hint, if p.is_playing() { t("Play") } else { t("Pause") });
                }
                g.set_state(gtk::EventSequenceState::Claimed);
                return;
            }
            if n == 1 {
                if ui.shown.get() { set_controls(&ui, false) } else { poke(&ui) }
            }
        });
    }
    ui.root.add_controller(tap);

    // Pinch: zoom 1-4×, moving with the fingers' middle.
    let pinching = Rc::new(Cell::new(false));
    let zoom = gtk::GestureZoom::new();
    {
        let (pinching, start) = (pinching.clone(), Rc::new(Cell::new((1.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64))));
        let (pn2, st2) = (pinching.clone(), start.clone());
        zoom.connect_begin(move |g, _| {
            let Some(ui) = cur() else { return };
            if ui.locked.get() || !settings::load().pinch_zoom {
                g.set_state(gtk::EventSequenceState::Denied);
                return;
            }
            pn2.set(true);
            let (cx, cy) = g.bounding_box_center().unwrap_or((0.0, 0.0));
            let (px, py) = ui.view.pan();
            st2.set((ui.view.zoom(), cx, cy, px, py, 0.0));
        });
        zoom.connect_scale_changed(move |g, scale| {
            let Some(ui) = cur() else { return };
            let (z0, cx0, cy0, px0, py0, _) = start.get();
            let z = (z0 * scale).clamp(1.0, 4.0);
            ui.view.set_zoom(z);
            let (cx, cy) = g.bounding_box_center().unwrap_or((cx0, cy0));
            ui.view.set_pan(px0 * z / z0 + (cx - cx0), py0 * z / z0 + (cy - cy0));
            show_hint(&ui.hint, &format!("{:.0} %", z * 100.0));
        });
        let pn3 = pinching.clone();
        zoom.connect_end(move |_, _| pn3.set(false));
        let pn4 = pinching.clone();
        zoom.connect_cancel(move |_, _| pn4.set(false));
    }
    ui.root.add_controller(zoom.clone());

    // Drag: left side brightness, right side volume, sideways to seek (a full width is 90 s).
    let drag = gtk::GestureDrag::new();
    let mode = Rc::new(Cell::new(0u8));
    let start_val = Rc::new(Cell::new((0i64, 0f64)));
    let target = Rc::new(Cell::new(None::<i64>));
    {
        let (mode, start_val, root, target) = (mode.clone(), start_val.clone(), ui.root.clone(), target.clone());
        drag.connect_drag_begin(move |_, x, _| {
            mode.set(0);
            target.set(None);
            let (Some(p), Some(ui)) = (super::active(), cur()) else { return };
            let left = x < root.width() as f64 / 2.0;
            let v = if left { brightness::get().unwrap_or(1.0 - ui.dim_level.get()) } else { p.engine().volume() as f64 };
            start_val.set((p.state().position_ms, v));
            unsafe { root.set_data("drag-left", left) };
        });
    }
    {
        let (mode, start_val, root, target, pinching) = (mode.clone(), start_val.clone(), ui.root.clone(), target.clone(), pinching.clone());
        drag.connect_drag_update(move |g, dx, dy| {
            let (Some(p), Some(ui)) = (super::active(), cur()) else { return };
            if ui.locked.get() {
                // (8 px: the page takes a finger to the right soon after that.)
                if dx.hypot(dy) > 8.0 {
                    show_hint(&ui.hint, t("Controls locked"));
                    poke(&ui);
                }
                return;
            }
            if pinching.get() || mode.get() == 9 {
                return;
            }
            let s = settings::load();
            let left = unsafe { root.data::<bool>("drag-left").map(|v| *v.as_ref()) }.unwrap_or(false);
            if mode.get() == 0 {
                // (By finger, "back" would take a drag to the right long before it is a seek.)
                if s.gesture_seek && !p.engine().is_live() {
                    crate::ui::aside::right(g, dx, dy);
                }
                if dx.abs() > 28.0 && dx.abs() > dy.abs() * 1.5 && s.gesture_seek && !p.engine().is_live() {
                    mode.set(1);
                } else if dy.abs() > 28.0 && dy.abs() > dx.abs() && ((left && s.gesture_brightness) || (!left && s.gesture_volume)) {
                    mode.set(if left { 2 } else { 3 });
                } else {
                    return;
                }
                g.set_state(gtk::EventSequenceState::Claimed);
            }
            let (w, h) = (root.width().max(1) as f64, root.height().max(1) as f64);
            let (pos0, v0) = start_val.get();
            match mode.get() {
                1 => {
                    let dur = p.state().duration_ms;
                    if dur <= 0 {
                        return;
                    }
                    let delta = (dx / w * 90_000.0) as i64;
                    let to = (pos0 + delta).clamp(0, dur);
                    target.set(Some(to));
                    let d = delta / 1000;
                    show_hint(&ui.hint, &format!("{}{} s · {}", if d >= 0 { "+" } else { "−" }, d.abs(), duration(to)));
                }
                2 => {
                    let level = (v0 - dy / h * 1.4).clamp(0.0, 1.0);
                    if !brightness::set(level) {
                        ui.dim_level.set(1.0 - level);
                        ui.dim.set_opacity((1.0 - level) * 0.85);
                    }
                    show_hint(&ui.hint, &f("Brightness {n} %", &[("n", &((level * 100.0).round() as i32))]));
                }
                _ => {
                    let max = if s.volume_boost { 200.0 } else { 100.0 };
                    let v = (v0 - dy / h * 150.0).clamp(0.0, max) as i32;
                    p.engine().set_volume(v);
                    if v > 0 && p.engine().muted() {
                        p.engine().set_muted(false);
                    }
                    show_hint(&ui.hint, &f("Volume {n} %", &[("n", &v)]));
                }
            }
        });
    }
    {
        let target = target.clone();
        drag.connect_drag_end(move |g, _, _| {
            // (A second finger ends the drag too: nothing was let go then.)
            let to = target.take().filter(|_| g.sequences().is_empty());
            if let (Some(p), Some(to)) = (super::active(), to) {
                p.seek_to(to);
            }
        });
    }
    ui.root.add_controller(drag.clone());
    crate::ui::pinch::with_pan(&zoom, &drag);
    // From a second finger on, this touch is for the picture: the finger that stays down sets nothing, also where it lies still.
    zoom.connect_begin(move |_, _| {
        mode.set(9);
        target.set(None);
    });

    // Keyboard: space plays and pauses, arrows jump, up and down the volume, Escape leaves.
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(move |_, k, _, _| {
        let (Some(p), Some(ui)) = (super::active(), cur()) else { return glib::Propagation::Proceed };
        poke(&ui);
        if ui.locked.get() {
            if k == gdk::Key::Escape {
                show_hint(&ui.hint, t("Controls locked"));
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        }
        let step = settings::load().seek_step as i64 * 1000;
        match k {
            gdk::Key::space | gdk::Key::k => p.toggle(),
            gdk::Key::Left | gdk::Key::j => p.seek_by(-step),
            gdk::Key::Right | gdk::Key::l => p.seek_by(step),
            gdk::Key::Up => p.engine().set_volume((p.engine().volume() + 5).min(if settings::load().volume_boost { 200 } else { 100 })),
            gdk::Key::Down => p.engine().set_volume((p.engine().volume() - 5).max(0)),
            gdk::Key::n => p.next(),
            gdk::Key::Page_Down => p.next_chapter(),
            gdk::Key::Page_Up => p.previous_chapter(),
            gdk::Key::p => p.previous(),
            gdk::Key::Escape => {
                if let Some(w) = Window::current() {
                    w.nav().pop();
                }
            }
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    });
    ui.root.add_controller(keys);
    let motion = gtk::EventControllerMotion::new();
    {
        let last = Rc::new(Cell::new((0.0f64, 0.0f64)));
        motion.connect_motion(move |_, x, y| {
            let (lx, ly) = last.replace((x, y));
            if (lx - x).abs() + (ly - y).abs() > 6.0 {
                if let Some(ui) = cur() {
                    poke(&ui);
                }
            }
        });
    }
    ui.root.add_controller(motion);
}

fn refresh_position(ui: &Ui, p: &Player) {
    let st = p.state();
    let live = p.engine().is_live();
    ui.seek.set_sensitive(!live);
    let dur = if st.duration_ms > 0 { st.duration_ms } else { p.current().map(|i| i.duration_ms).unwrap_or(0) };
    let scrubbing = ui.scrub.get();
    let shown = scrubbing.unwrap_or(st.position_ms);
    ui.position.set_label(&duration(shown));
    ui.remaining.set_label(&if live || dur <= 0 { t("Live").to_string() } else { format!("−{}", duration((dur - shown).max(0))) });
    if scrubbing.is_none() {
        ui.updating_seek.set(true);
        ui.seek.set_range(0.0, dur.max(1) as f64);
        ui.seek.set_value(st.position_ms as f64);
        ui.updating_seek.set(false);
    }
    let chapters = p.chapters();
    ui.chapter.set_visible(!chapters.is_empty());
    if let Some(i) = p.chapter_at(shown).filter(|_| !chapters.is_empty()) {
        let name = chapters[i].title.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| f("Chapter {n}", &[("n", &(i + 1))]));
        ui.chapter.set_label(&name);
    }
    ui.spinner.set_visible(st.buffering && !st.ended && p.error.borrow().is_none());
    ui.play.set_icon_name(if st.ended {
        "view-refresh-symbolic"
    } else if st.play_when_ready {
        "media-playback-pause-symbolic"
    } else {
        "media-playback-start-symbolic"
    });
    ui.play.set_tooltip_text(Some(if st.play_when_ready { t("Pause") } else { t("Play") }));
    let (a, b) = p.ab.get();
    ui.ab_label.set_visible(a.is_some());
    ui.ab_label.set_label(&match (a, b) {
        (Some(a), Some(b)) => format!("A {} · B {}", duration(a), duration(b)),
        (Some(a), None) => format!("A {}", duration(a)),
        _ => String::new(),
    });
}

fn refresh(ui: &Rc<Ui>, p: &Rc<Player>) {
    // A new engine (the old one got stuck) draws into a new paintable.
    ui.view.set_paintable(&p.engine().paintable());
    let item = p.current();
    if let Some(it) = &item {
        ui.title.set_label(&it.title);
        ui.placeholder_title.set_label(&it.title);
        let q = p.queue().len();
        let sub = match (&it.artist, q > 1) {
            (Some(a), true) => format!("{a} · {}/{q}", p.index() + 1),
            (Some(a), false) => a.clone(),
            (None, true) => format!("{}/{q}", p.index() + 1),
            (None, false) => String::new(),
        };
        ui.subtitle.set_visible(!sub.is_empty());
        ui.subtitle.set_label(&sub);
    }
    let st = p.state();
    // No pictures in it (a radio stream, an audio file sent as a video).
    let no_video = !st.buffering && st.duration_ms != 0 && p.engine().video_size().is_none() && p.engine().video_tracks().is_empty();
    ui.placeholder.set_visible(no_video);
    ui.prev.set_sensitive(p.queue().len() > 1 || st.position_ms > 3000);
    ui.next.set_sensitive(p.has_next());
    ui.error_next.set_visible(p.has_next());
    let notice = p.notice.borrow().clone();
    if notice != *ui.notice_seen.borrow() {
        ui.notice_seen.replace(notice.clone());
        if let Some(n) = notice {
            ui.notice_text.set_label(&n.text);
            ui.start_over.set_visible(n.start_over);
            ui.notice.set_visible(true);
            let lab = ui.notice_text.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(if n.start_over { 6000 } else { 3500 }), move || {
                if let Some(p) = super::active() {
                    if p.notice.borrow().as_ref().map(|n| n.text.as_str()) == Some(lab.label().as_str()) {
                        p.notice.replace(None);
                        p.changed();
                    }
                }
            });
        } else {
            ui.notice.set_visible(false);
        }
    }
    let err = p.error.borrow().clone();
    ui.error.set_visible(err.is_some());
    if let Some(e) = err {
        ui.error_text.set_label(&e);
        set_controls(ui, false);
        ui.root.set_cursor_from_name(None);
    }
    refresh_position(ui, p);
}

/// The aspect ratio the picture uses now (while the player shows).
pub fn current_aspect() -> Option<String> {
    cur().map(|u| u.view.aspect())
}

pub fn set_aspect(a: &str) {
    if let Some(u) = cur() {
        u.view.set_aspect(a);
        show_hint(&u.hint, sheets::aspect_name(a));
    }
}
