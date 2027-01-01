// SPDX-License-Identifier: GPL-3.0-only
//! The Ctrl building blocks (Ctrl.kt, Ui.kt): grouped rows, switches, choices, cards, chips,
//! dialogs and bottom sheets, on libadwaita.

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::t;

pub fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::builder().label(text).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).xalign(0.0).build();
    for c in classes {
        l.add_css_class(c);
    }
    l
}

pub fn vbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}

pub fn hbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, spacing)
}

/// A page's scrolling column, clamped to a readable width, with room for the tab bar.
pub fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let clamp = adw::Clamp::builder().maximum_size(640).child(child).build();
    gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&clamp).build()
}

pub fn column() -> gtk::Box {
    let b = vbox(12);
    // Android's 20 gutter on both sides.
    b.set_margin_start(20);
    b.set_margin_end(20);
    b.set_margin_top(8);
    b.set_margin_bottom(24);
    b
}

pub fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
        crate::ui::release::removed(&c);
    }
}

pub fn group(title: Option<&str>, footer: Option<&str>) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    if let Some(t) = title {
        // SectionLabel: mono, upper case, in the muted tone.
        g.set_title(&glib::markup_escape_text(&t.to_uppercase()));
        wrap_title(g.upcast_ref());
    }
    g.add_css_class("ctrl-group");
    if let Some(f) = footer {
        let l = label(f, &["dim-label", "caption"]);
        l.set_margin_top(8);
        l.set_margin_start(6);
        l.set_margin_end(6);
        g.add(&l);
    }
    g
}

/// A long heading goes over two lines (GTK's own cuts it off with "…").
fn wrap_title(w: &gtk::Widget) {
    let mut c = w.first_child();
    while let Some(ch) = c {
        match ch.downcast_ref::<gtk::Label>() {
            Some(l) if l.has_css_class("heading") => {
                l.set_ellipsize(gtk::pango::EllipsizeMode::None);
                l.set_wrap(true);
                l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            }
            Some(_) => {}
            None => wrap_title(&ch),
        }
        c = ch.next_sibling();
    }
}

/// A row's icon in its small rounded tile (GroupRow: 36, 12 corners, the raised tone).
pub fn row_tile(name: &str) -> gtk::Image {
    let i = gtk::Image::from_icon_name(name);
    i.add_css_class("row-tile");
    i.set_valign(gtk::Align::Center);
    i
}

fn row_icon(row: &adw::ActionRow, name: Option<&str>, class: Option<&str>) {
    if let Some(n) = name {
        let i = row_tile(n);
        if let Some(c) = class {
            i.add_css_class(c);
        }
        row.add_prefix(&i);
    }
}

/// A row: title, subtitle, optional icon; [on] makes it tappable (with a chevron when [chevron]).
pub fn row(title: &str, subtitle: Option<&str>, icon_name: Option<&str>) -> adw::ActionRow {
    let r = adw::ActionRow::builder().title(glib::markup_escape_text(title)).use_markup(true).build();
    r.set_title_lines(0);
    if let Some(s) = subtitle.filter(|s| !s.is_empty()) {
        r.set_subtitle(&glib::markup_escape_text(s));
        r.set_subtitle_lines(0);
    }
    row_icon(&r, icon_name, None);
    r
}

pub fn nav_row(title: &str, subtitle: Option<&str>, icon_name: Option<&str>, on: impl Fn() + 'static) -> adw::ActionRow {
    let r = row(title, subtitle, icon_name);
    r.set_activatable(true);
    r.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    r.connect_activated(move |_| on());
    r
}

pub fn action_row(title: &str, subtitle: Option<&str>, icon_name: Option<&str>, on: impl Fn() + 'static) -> adw::ActionRow {
    let r = row(title, subtitle, icon_name);
    r.set_activatable(true);
    r.connect_activated(move |_| on());
    r
}

/// A switch row that only calls [on] when the user flips it (not when set from code).
pub fn switch_row(title: &str, subtitle: Option<&str>, icon_name: Option<&str>, active: bool, on: impl Fn(bool) + 'static) -> adw::SwitchRow {
    let r = adw::SwitchRow::builder().title(glib::markup_escape_text(title)).active(active).build();
    r.set_title_lines(0);
    if let Some(s) = subtitle.filter(|s| !s.is_empty()) {
        r.set_subtitle(&glib::markup_escape_text(s));
        r.set_subtitle_lines(0);
    }
    if let Some(n) = icon_name {
        r.add_prefix(&row_tile(n));
    }
    r.connect_active_notify(move |r| {
        if r.widget_name() != "quiet" {
            // A light tick when flipped, like the system switches (islandToggle).
            crate::app::haptic(if r.is_active() { crate::haptic::ON } else { crate::haptic::OFF });
            on(r.is_active());
        }
    });
    r
}

/// The title of a top bar: up to three lines at large text, two else, then "…". A word that alone is wider than the room
/// the buttons leave gets smaller letters first, and breaks only when they'd be too small. `bar`: what stands in the bar.
pub fn title_fits(title: &gtk::Label, bar: &adw::HeaderBar) {
    fn fit(l: &gtk::Label, room: i32) {
        use gtk::pango::{AttrFloat, AttrList, EllipsizeMode, WrapMode};
        l.set_attributes(None);
        if room <= 0 {
            return;
        }
        l.set_lines(if gtk::Settings::default().is_some_and(|s| s.gtk_xft_dpi() > 98304) { 3 } else { 2 });
        l.set_ellipsize(EllipsizeMode::None);
        l.set_wrap_mode(WrapMode::Word);
        let mut scale = 1.0;
        for _ in 0..3 {
            let word = l.measure(gtk::Orientation::Horizontal, -1).0;
            if word <= room {
                break;
            }
            scale = f64::max(scale * room as f64 / word as f64 * 0.98, 0.65);
            let small = AttrList::new();
            small.insert(AttrFloat::new_scale(scale));
            l.set_attributes(Some(&small));
        }
        l.set_wrap_mode(WrapMode::WordChar);
        l.set_ellipsize(EllipsizeMode::End);
    }
    // (The bar's own padding, and the gaps between what stands in it.)
    fn beside(l: &gtk::Label, bar: &adw::HeaderBar) -> i32 {
        fn walk(w: &gtk::Widget, title: &gtk::Widget) -> i32 {
            if w == title || !w.is_visible() {
                return 0;
            }
            if w.is::<gtk::Button>() || w.is::<gtk::MenuButton>() {
                return w.measure(gtk::Orientation::Horizontal, -1).1 + 7;
            }
            let (mut sum, mut c) = (0, w.first_child());
            while let Some(x) = c {
                sum += walk(&x, title);
                c = x.next_sibling();
            }
            sum
        }
        walk(bar.upcast_ref(), l.upcast_ref()) + 40
    }
    let b = bar.downgrade();
    let again = move |l: &gtk::Label, width: i32| {
        if let Some(b) = b.upgrade().filter(|_| width > 0) {
            fit(l, width - beside(l, &b));
        }
    };
    let b2 = again.clone();
    crate::ui::fit::when_sized(title, move |l, width| again(l, width));
    title.connect_label_notify(move |l| {
        if l.is_mapped() {
            b2(l, l.root().map_or(0, |r| r.width()));
        }
    });
}

/// A pushed screen's top bar (ScreenTopBar): a 44 square back button with a thin edge, then the
/// title on the left (18, semibold), and actions on the right (pack_end).
#[derive(Clone)]
pub struct BackBar {
    pub hb: adw::HeaderBar,
}

impl BackBar {
    /// [on_back]: None goes back a page (navigation.pop).
    pub fn new(title: &str, on_back: Option<Box<dyn Fn()>>) -> BackBar {
        let me = Self::bare("go-previous-symbolic", t("Back"), on_back);
        let tl = gtk::Label::builder().label(title).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).natural_wrap_mode(gtk::NaturalWrapMode::None).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["back-title"]).valign(gtk::Align::Center).visible(!title.is_empty()).build();
        me.hb.pack_start(&crate::ui::title_slot::Slot::around(&tl));
        title_fits(&tl, &me.hb);
        me
    }

    /// The square button only, with [icon_name] (the profile page's close button).
    pub fn bare(icon_name: &str, tooltip: &str, on_back: Option<Box<dyn Fn()>>) -> BackBar {
        let hb = adw::HeaderBar::builder().show_back_button(false).show_start_title_buttons(false).show_end_title_buttons(false).css_classes(["ctrl-backbar"]).build();
        hb.set_title_widget(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
        let back = gtk::Button::builder().icon_name(icon_name).tooltip_text(tooltip).css_classes(["square-button"]).valign(gtk::Align::Center).build();
        back.update_property(&[gtk::accessible::Property::Label(tooltip)]);
        match on_back {
            Some(f) => {
                back.connect_clicked(move |_| f());
            }
            None => back.set_action_name(Some("navigation.pop")),
        }
        hb.pack_start(&back);
        BackBar { hb }
    }

    pub fn pack_end(&self, w: &impl IsA<gtk::Widget>) {
        self.hb.pack_end(w);
    }
}

pub fn flat(text: &str, on: impl Fn(&gtk::Button) + 'static) -> gtk::Button {
    let b = gtk::Button::builder().label(text).css_classes(["flat"]).build();
    b.connect_clicked(on);
    b
}

/// The buttons of a question show their whole text, on two lines when it's long in large text.
pub fn whole_buttons(w: &gtk::Widget) {
    if let Some(l) = w.downcast_ref::<gtk::Button>().and_then(|b| b.child()).and_downcast::<gtk::Label>() {
        l.set_ellipsize(gtk::pango::EllipsizeMode::None);
        l.set_wrap(true);
        l.set_justify(gtk::Justification::Center);
        // (The dialog counts with one line: the room for a second one is asked for when its width is known.)
        l.add_tick_callback(|l, _| {
            if l.width() == 0 {
                return gtk::glib::ControlFlow::Continue;
            }
            l.set_height_request(-1); // (what was asked for a longer text)
            l.set_height_request(l.measure(gtk::Orientation::Vertical, l.width()).1);
            gtk::glib::ControlFlow::Break
        });
        return;
    }
    let mut c = w.first_child();
    while let Some(ch) = c {
        whole_buttons(&ch);
        c = ch.next_sibling();
    }
}

/// A confirmation dialog (ConfirmDialog in Ui.kt).
pub fn confirm(parent: &impl IsA<gtk::Widget>, title: &str, body: &str, confirm_label: &str, danger: bool, on: impl Fn() + 'static) {
    let d = adw::AlertDialog::new(Some(title), Some(body));
    d.connect_map(|d| whole_buttons(d.upcast_ref()));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", confirm_label)]);
    d.set_response_appearance("ok", if danger { adw::ResponseAppearance::Destructive } else { adw::ResponseAppearance::Suggested });
    d.set_default_response(Some("cancel"));
    d.connect_response(None, move |_, r| {
        if r == "ok" {
            on();
        }
    });
    d.present(Some(parent));
    auto_respond(&d);
}

/// Opens a link in the browser (doesn't count as leaving for the app lock).
pub fn open_uri(parent: &impl IsA<gtk::Window>, uri: &str) {
    crate::data::lock::expect_return();
    gtk::UriLauncher::new(uri).launch(Some(parent), gtk::gio::Cancellable::NONE, |_| {});
}

/// For checking flows on a device: REELCTRL_AUTO=ok answers the next dialog with "ok" after 3 seconds.
pub fn auto_respond(d: &adw::AlertDialog) {
    if hook!("REELCTRL_AUTO").as_deref() != Ok("ok") {
        return;
    }
    unsafe { std::env::remove_var("REELCTRL_AUTO") };
    let d = d.clone();
    glib::timeout_add_local_once(std::time::Duration::from_secs(3), move || {
        d.emit_by_name::<()>("response", &[&"ok"]);
        d.close();
    });
}

// ---------- ReelCtrl additions ----------

/// A big message in the middle of a page (MessageView): an icon tile, a title, a body and an
/// optional button.
pub fn message_view(icon_name: &str, title: &str, body: Option<&str>, action: Option<(&str, Box<dyn Fn()>)>) -> gtk::Box {
    let b = vbox(12);
    b.set_valign(gtk::Align::Center);
    b.set_halign(gtk::Align::Center);
    b.set_vexpand(true);
    b.set_margin_top(32);
    b.set_margin_bottom(32);
    b.set_margin_start(32);
    b.set_margin_end(32);
    let tile = gtk::Box::builder().css_classes(["message-tile"]).halign(gtk::Align::Center).build();
    let i = icon(icon_name, 30, &["dim-label"]);
    i.set_hexpand(true);
    tile.append(&i);
    b.append(&tile);
    let tl = gtk::Label::builder().label(title).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).max_width_chars(28).css_classes(["title-3"]).build();
    tl.set_margin_top(4);
    b.append(&tl);
    if let Some(body) = body {
        b.append(&gtk::Label::builder().label(body).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).max_width_chars(36).css_classes(["dim-label"]).build());
    }
    if let Some((l, on)) = action {
        let btn = gtk::Button::builder().label(l).css_classes(["pill", "suggested-action"]).halign(gtk::Align::Center).build();
        btn.connect_clicked(move |_| on());
        b.append(&btn);
    }
    b
}

/// The top of a sheet: a long title goes over two lines (GTK's own cuts it off with "…").
fn sheet_bar(title: &str) -> adw::HeaderBar {
    let l = gtk::Label::builder().label(title).css_classes(["title"]).justify(gtk::Justification::Center).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).build();
    adw::HeaderBar::builder().title_widget(&l).build()
}

/// How wide a sheet asks to be: [most], or the window where that's narrower. (Its height is measured at this width: at 480
/// on a phone the text took fewer lines than on the page, and the buttons stood on the edge of the screen.)
pub fn sheet_width(parent: &impl IsA<gtk::Widget>, most: i32) -> i32 {
    match parent.as_ref().root().map_or(0, |r| r.width()) {
        w if w > 0 => w.min(most),
        _ => most,
    }
}

/// Picks one of [options] in a bottom sheet (ChoiceSheet); the current one has a check mark.
pub fn choice_sheet<T: Clone + PartialEq + 'static>(parent: &impl IsA<gtk::Widget>, title: &str, options: Vec<(T, String)>, selected: Option<T>, on: impl Fn(T) + 'static) -> adw::Dialog {
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).margin_start(12).margin_end(12).margin_bottom(16).build();
    let d = adw::Dialog::builder().content_width(sheet_width(parent, 480)).title(title).build();
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&sheet_bar(title));
    let sc = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).max_content_height(560).child(&list).build();
    tv.set_content(Some(&sc));
    d.set_child(Some(&tv));
    let on = Rc::new(on);
    for (v, name) in options {
        let r = adw::ActionRow::builder().title(glib::markup_escape_text(&name)).activatable(true).build();
        r.set_title_lines(0);
        if selected.as_ref() == Some(&v) {
            r.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
        }
        let (d2, on) = (d.clone(), on.clone());
        r.connect_activated(move |_| {
            d2.close();
            on(v.clone());
        });
        list.append(&r);
    }
    d.present(Some(parent));
    d
}

/// A small, bold, spaced label above a group of things (CtrlLabel).
pub fn ctrl_label(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text.to_uppercase()).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["ctrl-label"]).build();
    l.set_wrap(true);
    l
}

pub fn icon(name: &str, size: i32, classes: &[&str]) -> gtk::Image {
    let i = gtk::Image::from_icon_name(name);
    i.set_pixel_size(size);
    for c in classes {
        i.add_css_class(c);
    }
    i
}

/// A square icon button (CtrlSquareButton): 44 px, a hairline border, a tooltip.
pub fn square_button(icon_name: &str, tooltip: &str, on: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::builder().icon_name(icon_name).tooltip_text(tooltip).css_classes(["square-button"]).valign(gtk::Align::Center).build();
    b.update_property(&[gtk::accessible::Property::Label(tooltip)]);
    b.connect_clicked(move |_| on());
    b
}

/// Text so large (above 1.35 times) that what stands side by side goes under each other.
pub fn large_text() -> bool {
    gtk::Settings::default().map_or(98304, |s| s.gtk_xft_dpi()) > 98304 * 27 / 20
}

/// The width a page has: the window's, and never more than the screen (before its first layout a window can be wider).
pub fn page_width(win: &adw::ApplicationWindow) -> i32 {
    let screen = win.surface().and_then(|s| s.display().monitor_at_surface(&s)).map_or(i32::MAX, |m| m.geometry().width());
    win.width().min(screen).max(360)
}

/// Each time the window gets another width, for as long as `owner` lives: `before` while everything still has its old place,
/// then `then` with the new [page_width] and what `before` gave.
pub fn on_width<T: 'static>(win: &adw::ApplicationWindow, owner: &impl IsA<gtk::Widget>, before: impl Fn() -> T + 'static, then: impl Fn(i32, T) + 'static) {
    let (weak, owner, before, then) = (win.downgrade(), owner.upcast_ref::<gtk::Widget>().downgrade(), Rc::new(before), Rc::new(then));
    let start = move |w: &adw::ApplicationWindow| {
        let Some(s) = w.surface() else { return };
        let (weak, owner, before, then) = (weak.clone(), owner.clone(), before.clone(), then.clone());
        let id: Rc<std::cell::Cell<Option<glib::SignalHandlerId>>> = Rc::default();
        let (own, last) = (id.clone(), std::cell::Cell::new(0));
        id.set(Some(s.connect_layout(move |s, width, _| {
            if owner.upgrade().is_none() {
                if let Some(id) = own.take() {
                    s.disconnect(id);
                }
                return;
            }
            if last.replace(width) == width {
                return;
            }
            // (Not while the window is being laid out.)
            let (weak, then, was) = (weak.clone(), then.clone(), before());
            glib::idle_add_local_once(move || {
                if let Some(win) = weak.upgrade() {
                    then(page_width(&win), was);
                }
            });
        })));
    };
    if win.surface().is_some() {
        start(win);
    } else {
        win.connect_realize(start);
    }
}

/// A full-width button with an icon and a label: [accent] for the main action, else outlined.
pub fn wide_button(icon_name: &str, text: &str, accent: bool, on: impl Fn() + 'static) -> gtk::Button {
    // (An AdwButtonContent leaves the icon at the far left when the words need two lines.)
    let content = hbox(8);
    content.set_halign(gtk::Align::Center);
    content.append(&gtk::Image::from_icon_name(icon_name));
    content.append(&gtk::Label::builder().label(text).justify(gtk::Justification::Center).build());
    let b = gtk::Button::builder().child(&content).css_classes([if accent { "accent-button" } else { "outline-button" }]).build();
    crate::ui::fit::button(&b);
    b.connect_clicked(move |_| on());
    b
}

// ---------- ReelCtrl additions (Forms.kt) ----------

/// A filled, rounded button (PillButton).
pub fn pill_button(text: &str, on: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::builder().label(text).css_classes(["pill-button"]).halign(gtk::Align::Start).build();
    b.connect_clicked(move |_| on());
    b
}


// ---------- ReelCtrl additions ----------

/// A row of choice chips (one selected), scrolling sideways when they don't fit.
pub fn chips<T: Clone + PartialEq + 'static>(items: Vec<(T, String)>, selected: Option<T>, on: impl Fn(T) + 'static) -> gtk::ScrolledWindow {
    let b = hbox(6);
    b.add_css_class("filter-chips");
    b.set_margin_top(4);
    b.set_margin_bottom(6);
    let on = Rc::new(on);
    let mut first: Option<gtk::ToggleButton> = None;
    for (v, l) in items {
        let tb = gtk::ToggleButton::builder().label(l).build();
        if let Some(f) = &first {
            tb.set_group(Some(f));
        } else {
            first = Some(tb.clone());
        }
        tb.set_active(selected.as_ref() == Some(&v));
        let on = on.clone();
        tb.connect_toggled(move |tb| {
            if tb.is_active() {
                on(v.clone());
            }
        });
        b.append(&tb);
    }
    gtk::ScrolledWindow::builder().vscrollbar_policy(gtk::PolicyType::Never).hscrollbar_policy(gtk::PolicyType::External).child(&b).build()
}

/// A bottom sheet with a title and a scrolling body; returns the dialog and the body.
pub fn sheet(parent: &impl IsA<gtk::Widget>, title: &str) -> (adw::Dialog, gtk::Box) {
    let d = adw::Dialog::builder().title(title).content_width(sheet_width(parent, 480)).build();
    let body = vbox(6);
    body.set_margin_start(16);
    body.set_margin_end(16);
    body.set_margin_bottom(20);
    let sc = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).max_content_height(640).child(&body).build();
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&sheet_bar(title));
    tv.set_content(Some(&sc));
    d.set_child(Some(&tv));
    // Shown once the caller has filled it (a bottom sheet takes its height when it opens).
    let (d2, parent) = (d.clone(), parent.upcast_ref::<gtk::Widget>().clone());
    glib::idle_add_local_once(move || d2.present(Some(&parent)));
    (d, body)
}

/// A boxed list of rows with a mark on the selected one; tapping a row runs its action.
pub fn check_list(items: Vec<(String, Option<String>, bool, Box<dyn Fn()>)>) -> gtk::ListBox {
    let lb = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    for (title, sub, selected, on) in items {
        let r = row(&title, sub.as_deref(), None);
        if selected {
            r.add_suffix(&icon("object-select-symbolic", 16, &["accent-icon"]));
        }
        r.set_activatable(true);
        r.connect_activated(move |_| on());
        lb.append(&r);
    }
    lb
}

/// A boxed list (for rows outside a preferences group).
pub fn list() -> gtk::ListBox {
    gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build()
}

/// A small heading inside a sheet.
pub fn sheet_label(text: &str) -> gtk::Label {
    let l = ctrl_label(text);
    l.set_margin_top(12);
    l.set_margin_bottom(4);
    l.set_margin_start(4);
    l
}

/// Asks for a line of text (a name, an address); `on` gets it when confirmed and not empty.
pub fn ask_text(parent: &impl IsA<gtk::Widget>, title: &str, body: Option<&str>, initial: &str, placeholder: &str, ok: &str, on: impl Fn(String) + 'static) {
    let d = adw::AlertDialog::new(Some(title), body);
    let entry = gtk::Entry::builder().text(initial).placeholder_text(placeholder).activates_default(true).build();
    crate::ui::hint::fits(&entry);
    d.set_extra_child(Some(&entry));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", ok)]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("ok"));
    d.set_close_response("cancel");
    // (Without a text there is nothing to go on with: the window closed then without a word.)
    d.set_response_enabled("ok", !initial.trim().is_empty());
    let weak = d.downgrade();
    entry.connect_changed(move |e| {
        if let Some(d) = weak.upgrade() {
            d.set_response_enabled("ok", !e.text().trim().is_empty());
        }
    });
    let e2 = entry.clone();
    d.connect_response(None, move |_, r| {
        let v = e2.text().trim().to_string();
        if r == "ok" && !v.is_empty() {
            on(v);
        }
    });
    d.present(Some(parent));
    entry.grab_focus();
}

/// Rebuilds a screen's content on `events`: straight away (coalesced) while it shows, otherwise
/// when it shows again, so a library or position change never rebuilds hidden screens.
pub fn rebuild_on(owner: &impl IsA<gtk::Widget>, evs: &[crate::events::Event], build: Rc<dyn Fn()>) {
    use std::cell::Cell;
    let owner = owner.upcast_ref::<gtk::Widget>().clone();
    let dirty = Rc::new(Cell::new(false));
    let pending = Rc::new(Cell::new(false));
    for e in evs {
        let (o, dirty, pending, build) = (owner.downgrade(), dirty.clone(), pending.clone(), build.clone());
        crate::events::on(*e, &owner, move || {
            let Some(o) = o.upgrade() else { return };
            if !o.is_mapped() {
                dirty.set(true);
                return;
            }
            if pending.replace(true) {
                return;
            }
            let (pending, build) = (pending.clone(), build.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                pending.set(false);
                build();
            });
        });
    }
    owner.connect_map(move |_| {
        if dirty.replace(false) {
            build();
        }
    });
}

/// A search field that hides until its button is tapped.
pub fn search_bar(on: impl Fn(String) + 'static) -> (gtk::SearchBar, gtk::SearchEntry) {
    let entry = gtk::SearchEntry::builder().placeholder_text(t("Search")).hexpand(true).build();
    crate::ui::hint::fits(&entry);
    let bar = gtk::SearchBar::builder().child(&entry).css_classes(["ctrl-search"]).build();
    bar.connect_entry(&entry);
    entry.connect_search_changed(move |e| on(e.text().trim().to_string()));
    (bar, entry)
}

/// Smaller letters when the widest word of `l` is wider than `room`.
pub fn word_fits(l: &gtk::Label, room: i32) {
    l.set_attributes(None);
    l.set_wrap_mode(gtk::pango::WrapMode::Word);
    let mut scale = 1.0;
    for _ in 0..3 {
        let word = l.measure(gtk::Orientation::Horizontal, -1).0;
        if word <= room || room <= 0 {
            break;
        }
        scale = f64::max(scale * room as f64 / word as f64 * 0.98, 0.65);
        let small = gtk::pango::AttrList::new();
        small.insert(gtk::pango::AttrFloat::new_scale(scale));
        l.set_attributes(Some(&small));
    }
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
}

/// The name in the tab bar's pill: smaller letters when the bar, with the icons beside it, would be wider than the window. On
/// a window of 360 px the icons stand closer together ("Playlists" was cut there).
pub fn tab_fits(bar: &gtk::Box, name: &gtk::Label) {
    fn fit(bar: &gtk::Box, l: &gtk::Label, width: i32) {
        l.set_attributes(None);
        l.set_ellipsize(gtk::pango::EllipsizeMode::None);
        let wide = |w: &gtk::Widget| w.measure(gtk::Orientation::Horizontal, -1).0;
        word_fits(l, width - 16 - (wide(bar.upcast_ref()) - wide(l.upcast_ref())));
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    }
    let bar = bar.downgrade();
    crate::ui::fit::when_sized(name, move |l, width| {
        let Some(bar) = bar.upgrade() else { return };
        let close = large_text() || width < 380;
        if close == bar.has_css_class("large") {
            return fit(&bar, l, width);
        }
        if close { bar.add_css_class("large") } else { bar.remove_css_class("large") }
        // (Until the next frame the bar still measures as before.)
        let bar = bar.downgrade();
        l.add_tick_callback(move |l, _| {
            if let Some(bar) = bar.upgrade() {
                fit(&bar, l, width);
            }
            gtk::glib::ControlFlow::Break
        });
    });
}
