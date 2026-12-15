// SPDX-License-Identifier: GPL-3.0-only
//! Changes the screens follow: the library, positions and history, playlists, the settings and
//! what is playing.
//! Listeners live as long as their widget; worker threads send through [`send`].
use std::cell::RefCell;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    /// The library was read again (or a file's details came in).
    Library,
    /// Resume positions, played marks or the history changed.
    Progress,
    Playlists,
    Settings,
    /// Something started or stopped playing, or the queue changed.
    Playback,
}

type Listener = (Event, Box<dyn Fn() -> bool>);

thread_local! {
    static LISTENERS: RefCell<Vec<Listener>> = const { RefCell::new(vec![]) };
}

static CHANNEL: std::sync::OnceLock<(async_channel::Sender<Event>, async_channel::Receiver<Event>)> = std::sync::OnceLock::new();

fn channel() -> &'static (async_channel::Sender<Event>, async_channel::Receiver<Event>) {
    CHANNEL.get_or_init(async_channel::unbounded)
}

/// Call once on the main thread: events from worker threads arrive here.
pub fn init() {
    let rx = channel().1.clone();
    glib::MainContext::default().spawn_local(async move {
        while let Ok(e) = rx.recv().await {
            emit(e);
        }
    });
}

/// From any thread.
pub fn send(e: Event) {
    let _ = channel().0.try_send(e);
}

/// [f] runs on every [e] while [w] is alive and on screen somewhere (main thread).
///
/// Listeners usually hold their screen (the closure keeps the widgets it fills), so a closed screen
/// would never be freed: when [w] loses its parent (its page was closed) and doesn't get one back
/// right away, the listener lets go of [f] at once.
pub fn on(e: Event, w: &impl IsA<gtk::Widget>, f: impl Fn() + 'static) {
    let weak = w.downgrade();
    let slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(Some(Rc::new(f))));
    let s2 = slot.clone();
    // Watched from the next main-loop turn on: being put into its first parent isn't a change
    // (and a notify::parent handler running inside that first set_parent crashed GTK).
    let w0 = w.upcast_ref::<gtk::Widget>().downgrade();
    gtk::glib::idle_add_local_once(move || {
        let Some(w0) = w0.upgrade() else { return };
        w0.connect_notify_local(Some("parent"), move |w, _| {
            if w.parent().is_some() {
                return;
            }
            // Moved to another container in the same go: keep it.
            let (weak, s3) = (w.downgrade(), s2.clone());
            glib::idle_add_local_once(move || {
                if weak.upgrade().is_none_or(|w| w.parent().is_none() && !w.is::<gtk::Root>()) {
                    s3.borrow_mut().take();
                }
            });
        });
    });
    LISTENERS.with(|l| {
        l.borrow_mut().push((
            e,
            Box::new(move || {
                if weak.upgrade().is_none() {
                    return false;
                }
                // No borrow is held while it runs (it may close its own screen).
                let Some(f) = slot.borrow().clone() else { return false };
                f();
                true
            }),
        ))
    });
}

/// Main thread only.
pub fn emit(e: Event) {
    let list = LISTENERS.with(|l| std::mem::take(&mut *l.borrow_mut()));
    let mut kept = Vec::with_capacity(list.len());
    for (ev, f) in list {
        if ev != e || f() {
            kept.push((ev, f));
        }
    }
    LISTENERS.with(|l| {
        let mut cur = l.borrow_mut();
        kept.append(&mut cur);
        *cur = kept;
    });
}

/// Keeps `f` (a listener that usually holds widgets of its screen) only while `owner` is shown: once
/// `owner` loses its parent for good or its screen is freed (release.rs), the returned slot is
/// emptied, so a long-lived list holding the slot doesn't keep the closed screen.
pub fn while_shown<F: ?Sized + 'static>(owner: &gtk::Widget, f: Rc<F>) -> Rc<RefCell<Option<Rc<F>>>> {
    let slot = Rc::new(RefCell::new(Some(f)));
    let s1 = slot.clone();
    owner.connect_destroy(move |_| {
        s1.borrow_mut().take();
    });
    let s2 = slot.clone();
    let w0 = owner.downgrade();
    gtk::glib::idle_add_local_once(move || {
        let Some(w0) = w0.upgrade() else { return };
        w0.connect_notify_local(Some("parent"), move |w, _| {
            if w.parent().is_some() {
                return;
            }
            // Moved to another container in the same go: keep it.
            let (weak, s3) = (w.downgrade(), s2.clone());
            glib::idle_add_local_once(move || {
                if weak.upgrade().is_none_or(|w| w.parent().is_none() && !w.is::<gtk::Root>()) {
                    s3.borrow_mut().take();
                }
            });
        });
    });
    slot
}
