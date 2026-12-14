// SPDX-License-Identifier: GPL-3.0-only
//! The picture: draws the video sink's paintable with the chosen aspect ratio (best fit, fill the
//! screen (cropped), stretched, 16:9, 4:3, 2.35:1, 1:1 or the original size), zoomed in by a pinch
//! and moved with two fingers.

use std::cell::{Cell, RefCell};

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene};

/// The aspect ratio choices, in the order the player offers them.
pub const ASPECTS: [&str; 8] = ["best", "fill", "stretch", "16:9", "4:3", "21:9", "1:1", "original"];

mod imp {
    use super::*;

    pub struct VideoView {
        pub paintable: RefCell<Option<gdk::Paintable>>,
        pub handlers: RefCell<Vec<glib::SignalHandlerId>>,
        pub aspect: RefCell<String>,
        pub zoom: Cell<f64>,
        pub pan: Cell<(f64, f64)>,
    }

    impl Default for VideoView {
        fn default() -> Self {
            VideoView { paintable: RefCell::new(None), handlers: RefCell::new(vec![]), aspect: RefCell::new("best".into()), zoom: Cell::new(1.0), pan: Cell::new((0.0, 0.0)) }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for VideoView {
        const NAME: &'static str = "ReelCtrlVideoView";
        type Type = super::VideoView;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for VideoView {}

    impl WidgetImpl for VideoView {
        fn measure(&self, _o: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            (0, 0, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let w = self.obj();
            let (ww, wh) = (w.width() as f64, w.height() as f64);
            let Some(p) = self.paintable.borrow().clone() else { return };
            if ww <= 0.0 || wh <= 0.0 {
                return;
            }
            let Some((dw, dh, x, y)) = super::layout(&p, &self.aspect.borrow(), self.zoom.get(), self.pan.get(), ww, wh) else { return };
            snapshot.push_clip(&graphene::Rect::new(0.0, 0.0, ww as f32, wh as f32));
            snapshot.save();
            snapshot.translate(&graphene::Point::new(x as f32, y as f32));
            p.snapshot(snapshot, dw, dh);
            snapshot.restore();
            snapshot.pop();
        }
    }
}

glib::wrapper! {
    pub struct VideoView(ObjectSubclass<imp::VideoView>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// Where the picture goes in a `ww`×`wh` area: its size and top-left corner.
fn layout(p: &gdk::Paintable, aspect: &str, zoom: f64, pan: (f64, f64), ww: f64, wh: f64) -> Option<(f64, f64, f64, f64)> {
    let (iw, ih) = (p.intrinsic_width() as f64, p.intrinsic_height() as f64);
    let ratio = p.intrinsic_aspect_ratio();
    let natural = if ratio > 0.0 { ratio } else if iw > 0.0 && ih > 0.0 { iw / ih } else { return None };
    let fit = |va: f64| if ww / wh > va { (wh * va, wh) } else { (ww, ww / va) };
    let (mut dw, mut dh) = match aspect {
        "fill" => {
            if ww / wh > natural {
                (ww, ww / natural)
            } else {
                (wh * natural, wh)
            }
        }
        "stretch" => (ww, wh),
        "16:9" => fit(16.0 / 9.0),
        "4:3" => fit(4.0 / 3.0),
        "21:9" => fit(2.35),
        "1:1" => fit(1.0),
        "original" if iw > 0.0 && ih > 0.0 => (ih * natural, ih),
        _ => fit(natural),
    };
    dw *= zoom;
    dh *= zoom;
    // Moved no further than the picture's edge.
    let (mx, my) = (((dw - ww) / 2.0).max(0.0), ((dh - wh) / 2.0).max(0.0));
    let (px, py) = (pan.0.clamp(-mx, mx), pan.1.clamp(-my, my));
    Some((dw, dh, (ww - dw) / 2.0 + px, (wh - dh) / 2.0 + py))
}

impl Default for VideoView {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoView {
    pub fn new() -> VideoView {
        let v: VideoView = glib::Object::new();
        v.set_hexpand(true);
        v.set_vexpand(true);
        v.set_overflow(gtk::Overflow::Hidden);
        v
    }

    pub fn set_paintable(&self, p: &gdk::Paintable) {
        let imp = self.imp();
        if imp.paintable.borrow().as_ref() == Some(p) {
            return;
        }
        if let Some(old) = imp.paintable.borrow_mut().take() {
            for h in imp.handlers.borrow_mut().drain(..) {
                old.disconnect(h);
            }
        }
        let w = self.downgrade();
        let h1 = p.connect_invalidate_contents(move |_| {
            if let Some(w) = w.upgrade() {
                w.queue_draw();
            }
        });
        let w = self.downgrade();
        let h2 = p.connect_invalidate_size(move |_| {
            if let Some(w) = w.upgrade() {
                w.queue_draw();
            }
        });
        imp.handlers.replace(vec![h1, h2]);
        imp.paintable.replace(Some(p.clone()));
        self.queue_draw();
    }

    pub fn aspect(&self) -> String {
        self.imp().aspect.borrow().clone()
    }

    pub fn set_aspect(&self, a: &str) {
        self.imp().aspect.replace(a.to_string());
        self.reset_zoom();
    }

    pub fn zoom(&self) -> f64 {
        self.imp().zoom.get()
    }

    /// 1 to 4 times.
    pub fn set_zoom(&self, z: f64) {
        self.imp().zoom.set(z.clamp(1.0, 4.0));
        if z <= 1.0 {
            self.imp().pan.set((0.0, 0.0));
        }
        self.queue_draw();
    }

    pub fn pan(&self) -> (f64, f64) {
        self.imp().pan.get()
    }

    pub fn set_pan(&self, x: f64, y: f64) {
        // Kept within what layout() allows, so a pan never builds up past the edge.
        let imp = self.imp();
        let p = imp.paintable.borrow().clone();
        let (ww, wh) = (self.width() as f64, self.height() as f64);
        let clamped = p.and_then(|p| layout(&p, &imp.aspect.borrow(), imp.zoom.get(), (x, y), ww, wh)).map(|(dw, dh, px, py)| (px - (ww - dw) / 2.0, py - (wh - dh) / 2.0)).unwrap_or((0.0, 0.0));
        imp.pan.set(clamped);
        self.queue_draw();
    }

    pub fn reset_zoom(&self) {
        self.imp().zoom.set(1.0);
        self.imp().pan.set((0.0, 0.0));
        self.queue_draw();
    }
}
