// SPDX-License-Identifier: GPL-3.0-only
//! The window: navigation, toasts, the app lock and the tabs. Closing it while music plays only
//! hides it: the music carries on with the media controls on the lock screen.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::t;
use crate::data::lock;

/// Something to open once ReelCtrl is unlocked.
#[derive(Clone, Debug)]
pub enum Pending {
    Tab(&'static str),
    /// Files or addresses another app (or the command line) handed over.
    Open(Vec<String>),
    /// The "Open a network stream" page (optionally with an address filled in).
    Stream(Option<String>),
    NowPlaying,
    History,
}

#[derive(Clone)]
pub struct Window(Rc<Inner>);

struct Inner {
    win: adw::ApplicationWindow,
    nav: adw::NavigationView,
    toasts: adw::ToastOverlay,
    pending: RefCell<Vec<Pending>>,
    select_tab: RefCell<Option<Rc<dyn Fn(&str)>>>,
    away_since: Cell<i64>,
}

thread_local! {
    static CURRENT: RefCell<Option<Window>> = const { RefCell::new(None) };
}

impl Window {
    pub fn new(app: &adw::Application) -> Self {
        let nav = adw::NavigationView::new();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&nav));
        let win = adw::ApplicationWindow::builder().application(app).title("ReelCtrl").default_width(400).default_height(800).width_request(360).height_request(120).build();
        crate::ui::cover::install(&win, &toasts);
        // Back in front (or the screen back on): what plays shows its position again at once (the
        // player leaves the screen alone while nobody can see it).
        win.connect_realize(|w| {
            use gtk::gdk::prelude::ToplevelExt;
            let Some(top) = w.surface().and_then(|s| s.downcast::<gtk::gdk::Toplevel>().ok()) else { return };
            top.connect_state_notify(|t| {
                if !t.state().contains(gtk::gdk::ToplevelState::SUSPENDED) {
                    if let Some(p) = crate::player::active() {
                        p.changed();
                    }
                }
            });
        });
        win.connect_close_request(|w| {
            lock::left_app();
            // Music (or a video playing as audio) carries on with the window hidden.
            if let Some(p) = crate::player::active() {
                if !p.shows_video() && !p.finished.get() {
                    w.set_visible(false);
                    return glib::Propagation::Stop;
                }
                p.stop();
            }
            CURRENT.with(|c| c.replace(None));
            glib::Propagation::Proceed
        });
        win.connect_is_active_notify(|w| {
            // The player's brightness only while ReelCtrl is in front.
            crate::player::brightness::in_front(w.is_active() && crate::player::screen::on_top());
            let Some(me) = Window::current() else { return };
            if !w.is_active() {
                lock::left_app();
                me.0.away_since.set(glib::monotonic_time() / 1_000_000);
            } else {
                // Back after a while: files may have come and gone.
                let away = me.0.away_since.replace(0);
                if away > 0 && glib::monotonic_time() / 1_000_000 - away > 60 {
                    crate::media::library::reload();
                }
                if lock::needs_unlock() {
                    me.show_lock();
                }
                crate::data::away::here();
            }
        });
        // Typing in a question goes on when the window gets lower or is turned (calm.rs).
        crate::ui::calm::dialogs(&win);
        crate::ui::inview::pages(&win);
        // Closed screens are freed (release.rs).
        crate::ui::release::watch(&win, &nav);
        let this = Self(Rc::new(Inner { win, nav, toasts, pending: RefCell::new(vec![]), select_tab: RefCell::new(None), away_since: Cell::new(0) }));
        CURRENT.with(|c| c.replace(Some(this.clone())));
        this
    }

    pub fn current() -> Option<Window> {
        CURRENT.with(|c| c.borrow().clone())
    }
    pub fn present(&self) {
        self.0.win.set_visible(true);
        // Locked before it's on the screen again, not once it is.
        if lock::enabled() && lock::needs_unlock() {
            self.show_lock();
        }
        self.0.win.present();
    }
    pub fn widget(&self) -> &adw::ApplicationWindow {
        &self.0.win
    }
    pub fn nav(&self) -> &adw::NavigationView {
        &self.0.nav
    }
    pub fn push(&self, p: &adw::NavigationPage) {
        push_when_free(&self.0.nav, p.clone(), 0);
    }
    /// Messages sit above the floating tab bar while the tabs show, not on it; while something plays
    /// in the background the mini player floats above the bar, and the message goes above that too.
    fn lift_toasts(&self) {
        let home = self.0.nav.visible_page().and_then(|p| p.tag()).is_some_and(|t| t == "home");
        let mini = home && crate::player::active().is_some_and(|p| p.current().is_some() && !p.shows_video());
        for (class, on) in [("above-bar", home && !mini), ("above-bar-mini", mini)] {
            if on {
                self.0.toasts.add_css_class(class);
            } else {
                self.0.toasts.remove_css_class(class);
            }
        }
    }
    pub fn toast(&self, t: &str) {
        // A long text wraps instead of being cut off at the edge of the message.
        let toast = adw::Toast::new("");
        // Fewer characters a line when the text is large, or the message is measured wider than the screen,
        // too low for its lines, and the first and last line are cut off.
        let chars = (30.0 * 98304.0 / gtk::Settings::default().map_or(98304, |s| s.gtk_xft_dpi()).max(98304) as f64) as i32;
        // (But as many as its longest word has, up to 19: a word stays whole where there is room.)
        let chars = t.split_whitespace().map(|w| w.chars().count() as i32).max().unwrap_or(0).min(19).max(chars);
        let label = gtk::Label::builder().label(t).wrap(t.chars().count() > chars as usize).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(chars).justify(gtk::Justification::Center).build();
        toast.set_custom_title(Some(&label));
        toast.set_timeout(4);
        self.lift_toasts();
        self.0.toasts.add_toast(toast);
    }
    pub fn set_select_tab(&self, f: Rc<dyn Fn(&str)>) {
        self.0.select_tab.replace(Some(f));
    }
    pub fn select_tab(&self, name: &str) {
        if let Some(h) = self.0.nav.find_page("home") {
            self.0.nav.pop_to_page(&h);
        }
        let f = self.0.select_tab.borrow().clone();
        if let Some(f) = f {
            f(name);
        }
    }

    pub fn start(&self) {
        if lock::needs_unlock() {
            lock::lock();
        }
        crate::media::library::reload();
        self.show_main();
        if lock::enabled() && lock::is_locked() {
            self.show_lock();
        }
        // (Read first: that is what finds the damage.)
        crate::data::playlists::all();
        crate::data::resume::all();
        tell_unreadable(self.widget());
        let me = self.clone();
        crate::saved::on_failure(move || {
            let now = me.widget().is_visible() && !(crate::data::lock::enabled() && !crate::data::lock::is_open());
            if now {
                me.toast(crate::i18n::t("This couldn't be saved. Is this phone's storage full?"));
            }
            now
        });
        crate::saved::later();
    }

    pub fn show_main(&self) {
        self.0.select_tab.replace(None);
        // The screens it replaces are freed (release.rs), like closed ones.
        let old: Vec<gtk::Widget> = self.0.nav.navigation_stack().iter::<gtk::Widget>().flatten().collect();
        self.0.nav.replace(&[crate::ui::home::page(self)]);
        for p in old {
            crate::ui::release::removed(&p);
        }
        self.run_pending();
    }

    pub fn show_lock(&self) {
        if crate::ui::cover::shown(&self.0.win) {
            return;
        }
        lock::lock();
        crate::media::thumbs::clear();
        crate::ui::lock::lock_screen(self);
    }

    /// After unlocking.
    pub fn unlocked(&self) {
        self.run_pending();
    }

    /// Waits for [start].
    pub fn queue(&self, p: Pending) {
        self.0.pending.borrow_mut().push(p);
    }

    pub fn open(&self, p: Pending) {
        self.0.pending.borrow_mut().push(p);
        self.run_pending();
    }

    fn run_pending(&self) {
        if lock::enabled() && lock::is_locked() {
            return;
        }
        let list = std::mem::take(&mut *self.0.pending.borrow_mut());
        for p in list {
            match p {
                Pending::Tab(t) => self.select_tab(t),
                Pending::Open(uris) => crate::ui::browse::open_uris(self, uris),
                Pending::Stream(u) => self.push(&crate::ui::stream::page(self, u.as_deref())),
                Pending::NowPlaying => {
                    if crate::player::active().is_some_and(|p| !p.shows_video()) {
                        crate::player::open_now_playing(self);
                    }
                }
                Pending::History => self.push(&crate::ui::history::page(self)),
            }
        }
    }
}

/// Pushes `p`, or, while a page with its tag is still leaving (the screen was closed and opened again
/// during the back transition), once that one has gone. AdwNavigationView refuses a second page with
/// the same tag: the screen didn't open.
fn push_when_free(nav: &adw::NavigationView, p: adw::NavigationPage, tries: u32) {
    let old = p.tag().and_then(|t| nav.find_page(&t));
    match old {
        None => nav.push(&p),
        Some(old) if old == p => {}
        Some(old) => {
            let in_stack = (0..nav.navigation_stack().n_items()).any(|i| nav.navigation_stack().item(i).as_ref() == Some(old.upcast_ref()));
            if in_stack || tries >= 20 {
                // Still open (or never leaving): this one without the tag.
                p.set_tag(None);
                nav.push(&p);
            } else {
                let nav = nav.clone();
                gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || push_when_free(&nav, p, tries + 1));
            }
        }
    }
}

/// Says once what of the app's own files couldn't be read.
pub fn tell_unreadable(win: &impl IsA<gtk::Widget>) {
    // Behind the app lock the note stays where it is: unlocking calls this again.
    if win.as_ref().downcast_ref::<adw::ApplicationWindow>().is_some_and(crate::ui::cover::shown) {
        return;
    }
    crate::ui::unreadable::tell(win, &[
        (crate::data::playlists::path(), t("Playlists: some may be missing.")),
        (crate::data::resume::path(), t("What you played: some positions may be missing.")),
        (crate::data::settings::path(), t("Settings: some are back to what they were at the start. Check them.")),
        (crate::data::lock::lost_file(), t("App lock: what it saved was damaged, so the lock is off now. Set a PIN again.")),
    ]);
}
