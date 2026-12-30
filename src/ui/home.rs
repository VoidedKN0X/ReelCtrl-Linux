// SPDX-License-Identifier: GPL-3.0-only
//! The tabs on the floating tab bar: Videos, Audio, Browse and Playlists. The profile picture at the
//! top right of every tab opens You (history, settings and about); the mini player floats above the
//! tab bar while something plays in the background.

use std::rc::Rc;

use adw::prelude::*;

use crate::i18n::t;
use crate::ui::widgets::*;
use crate::ui::window::Window;

/// The profile picture: a person on a square tile, with the accent badge while the app lock is on.
pub fn profile_button(win: &Window) -> gtk::Widget {
    let b = gtk::Button::builder().icon_name("avatar-default-symbolic").css_classes(["profile-button"]).tooltip_text(t("You")).valign(gtk::Align::Center).build();
    let w = win.clone();
    b.connect_clicked(move |_| w.push(&crate::ui::you::page(&w)));
    let o = gtk::Overlay::new();
    o.set_child(Some(&b));
    if crate::data::lock::enabled() {
        let badge = gtk::Box::builder().css_classes(["profile-badge"]).halign(gtk::Align::End).valign(gtk::Align::End).can_target(false).build();
        o.add_overlay(&badge);
    }
    o.set_valign(gtk::Align::Center);
    o.upcast()
}

/// The top of a tab: the wordmark and the profile picture.
pub fn tab_bar(win: &Window) -> adw::HeaderBar {
    let h = adw::HeaderBar::builder().show_title(false).show_end_title_buttons(false).show_start_title_buttons(false).css_classes(["ctrl-tabhead"]).build();
    h.pack_start(&gtk::Label::builder().label("ReelCtrl").css_classes(["wordmark"]).build());
    h.pack_end(&profile_button(win));
    h
}

/// The title of a tab with its buttons (24, semibold, right under the wordmark).
pub fn tab_title(title: &str, buttons: &[gtk::Widget]) -> gtk::Box {
    let b = hbox(8);
    b.set_margin_start(20);
    b.set_margin_end(20);
    b.set_margin_top(2);
    b.set_margin_bottom(12);
    let l = gtk::Label::builder().label(title).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["tab-title"]).build();
    b.append(&l);
    for w in buttons {
        b.append(w);
    }
    b
}

/// The floating tab bar: a pill only as wide as its tabs, centred, in the see-through bar tone. The
/// selected tab is a soft pill of a deeper accent tone with its icon and name; the others just
/// their icon.
fn floating_bar(stack: &adw::ViewStack, tabs: &[(&'static str, &'static str, &'static str)]) -> gtk::Box {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    bar.add_css_class("ctrl-tabbar");
    if crate::ui::widgets::large_text() {
        bar.add_css_class("large");
    }
    bar.set_halign(gtk::Align::Center);
    let mut parts: Vec<(&'static str, gtk::Button, gtk::Label)> = vec![];
    for (name, title, icon_name) in tabs {
        let img = gtk::Image::from_icon_name(icon_name);
        img.set_pixel_size(20);
        // Can shrink: at large text the pill with "Afspeellijsten" was wider than the window (469 px in 372).
        let label = gtk::Label::builder().label(*title).ellipsize(gtk::pango::EllipsizeMode::End).width_chars(4).css_classes(["ctrl-tab-label"]).build();
        let inner = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        inner.set_halign(gtk::Align::Center);
        inner.append(&img);
        inner.append(&label);
        let b = gtk::Button::builder().child(&inner).css_classes(["ctrl-tab"]).tooltip_text(*title).build();
        b.update_property(&[gtk::accessible::Property::Label(title)]);
        let (st, n) = (stack.clone(), *name);
        b.connect_clicked(move |_| {
            if st.visible_child_name().as_deref() != Some(n) {
                crate::app::haptic(crate::haptic::TOUCH);
            } else if let Some(page) = st.visible_child() {
                // The tab you are on: back to the top of its list.
                to_top(&page);
            }
            st.set_visible_child_name(n);
        });
        bar.append(&b);
        crate::ui::widgets::tab_fits(&bar, &label);
        parts.push((name, b, label));
    }
    let update = move |st: &adw::ViewStack| {
        let cur = st.visible_child_name();
        for (name, b, label) in &parts {
            let sel = cur.as_deref() == Some(*name);
            if sel {
                b.add_css_class("selected");
            } else {
                b.remove_css_class("selected");
            }
            label.set_visible(sel);
            b.set_has_tooltip(!sel);
        }
    };
    update(stack);
    stack.connect_visible_child_name_notify(update);
    bar
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let stack = adw::ViewStack::new();
    stack.set_vhomogeneous(false);
    let tabs = [("videos", t("Videos"), "video-x-generic-symbolic"), ("audio", t("Audio"), "audio-x-generic-symbolic"), ("browse", t("Browse"), "folder-symbolic"), ("playlists", t("Playlists"), "view-list-ordered-symbolic")];
    let mut headers = vec![];
    for (name, title, icon_name) in tabs {
        let content: gtk::Widget = match name {
            "videos" => crate::ui::videos::view(win),
            "audio" => crate::ui::audio::view(win),
            "browse" => crate::ui::browse::view(win),
            _ => crate::ui::playlists::view(win),
        };
        let header = tab_bar(win);
        let tv = adw::ToolbarView::new();
        tv.add_top_bar(&header);
        tv.set_content(Some(&content));
        stack.add_titled_with_icon(&tv, Some(name), title, icon_name);
        headers.push(header);
    }
    let bar = floating_bar(&stack, &tabs);
    bar.set_valign(gtk::Align::End);
    // The mini player sits right above the tab bar (each its own overlay, so the room around them
    // stays tappable).
    let mini = crate::player::mini_player(win);
    mini.set_margin_start(20);
    mini.set_margin_end(20);
    mini.set_margin_bottom(84);
    mini.set_valign(gtk::Align::End);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&stack));
    overlay.add_overlay(&mini);
    // It floats over the page with the page blurred behind it (blurbar.rs, Android's bar blur).
    let bar_blur = crate::ui::blurbar::BlurBar::new(&bar, &stack, 999.0, false);
    bar_blur.set_halign(gtk::Align::Center);
    bar_blur.set_valign(gtk::Align::End);
    overlay.add_overlay(&bar_blur);
    crate::ui::room::bar(win.widget(), &bar_blur);
    // Nothing is focused when a tab opens, so no text field opens the keyboard by itself.
    {
        let unfocus = |st: &adw::ViewStack| {
            if let Some(root) = st.root() {
                root.set_focus(None::<&gtk::Widget>);
            }
        };
        stack.connect_visible_child_notify(unfocus);
        // After the window has picked its first focus.
        stack.connect_map(move |st| {
            let st = st.clone();
            gtk::glib::idle_add_local_once(move || unfocus(&st));
        });
    }
    // REELCTRL_TEST_FRAMES=12: after 12 s, scrolls the visible list for 4 s and prints the frame times.
    #[cfg(feature = "testhooks")]
    if crate::test_mode() {
        crate::ui::frametest::schedule(&stack, "REELCTRL_TEST_FRAMES");
    }
    // Tablets and landscape: the tabs move to the header.
    let wide = adw::Breakpoint::new(adw::BreakpointCondition::new_length(adw::BreakpointConditionLengthType::MinWidth, 700.0, adw::LengthUnit::Sp));
    wide.add_setter(&bar_blur, "visible", Some(&false.to_value()));
    wide.add_setter(&mini, "margin-bottom", Some(&20.to_value()));
    for h in &headers {
        let top = adw::ViewSwitcher::builder().stack(&stack).policy(adw::ViewSwitcherPolicy::Wide).visible(false).build();
        h.set_title_widget(Some(&top));
        h.set_show_title(true);
        wide.add_setter(&top, "visible", Some(&true.to_value()));
    }
    win.widget().add_breakpoint(wide);
    {
        let s = stack.clone();
        win.set_select_tab(Rc::new(move |name: &str| s.set_visible_child_name(name)));
    }
    // For checking screens on a device: REELCTRL_TAB=audio, REELCTRL_PAGE=you|settings|…
    if let Ok(tab) = hook!("REELCTRL_TAB") {
        stack.set_visible_child_name(&tab);
    }
    if let Ok(p) = hook!("REELCTRL_PAGE") {
        unsafe { std::env::remove_var("REELCTRL_PAGE") };
        let w = win.clone();
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(1500), move || {
            if crate::data::lock::enabled() && crate::data::lock::is_locked() {
                return gtk::glib::ControlFlow::Continue;
            }
            // Several steps, one after another: REELCTRL_PAGE=song:0,back,queue
            let steps: Vec<String> = p.split(',').map(str::to_string).collect();
            for (i, step) in steps.into_iter().enumerate() {
                let w2 = w.clone();
                gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1800 * i as u64), move || crate::ui::you::open_named(&w2, &step));
            }
            gtk::glib::ControlFlow::Break
        });
    }
    // REELCTRL_TEST_SOAK=<secs> (test builds): every few seconds the next tab, screen or playback, for long runs.
    #[cfg(feature = "testhooks")]
    {
        let mut steps: Vec<crate::ui::soak::Step> = vec![];
        for t in ["tab:videos", "play:0", "tab:audio", "song:0", "nowplaying", "queue", "album:0", "tab:browse", "tab:playlists", "playlist:0", "info:0", "you", "settings", "settings:end", "folders", "history", "stream", "equalizer", "play:1", "song:1"] {
            let w = win.clone();
            steps.push((t, Rc::new(move || crate::ui::you::open_named(&w, t))));
        }
        crate::ui::soak::start(win.widget(), "REELCTRL_TEST_SOAK", "REELCTRL_TEST_FONT", steps);
    }
    adw::NavigationPage::builder().title("ReelCtrl").tag("home").child(&overlay).build()
}

/// The room the floating bottom (tab bar, mini player) takes, so the end of a list isn't hidden under it.
pub fn bottom_space() -> gtk::Box {
    gtk::Box::builder().height_request(138).build()
}

/// Scrolls the tab's main list back to its top (a tap on the tab that is already open): the first
/// scrolled list on screen under `page` that isn't at its top. Animated over a quarter of a second;
/// at once when animations are off or the way is long. At the top already: nothing happens.
fn to_top(page: &gtk::Widget) {
    use adw::prelude::*;
    let mut queue = std::collections::VecDeque::from([page.clone()]);
    while let Some(w) = queue.pop_front() {
        if !w.is_mapped() {
            continue;
        }
        if let Some(sc) = w.downcast_ref::<gtk::ScrolledWindow>() {
            let adj = sc.vadjustment();
            let from = adj.value();
            if from > adj.lower() {
                let animate = gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations()) && from - adj.lower() < 20.0 * adj.page_size().max(1.0);
                if animate {
                    let (a2, to) = (adj.clone(), adj.lower());
                    let target = adw::CallbackAnimationTarget::new(move |v| a2.set_value(v));
                    adw::TimedAnimation::builder().widget(sc).value_from(from).value_to(to).duration(250).easing(adw::Easing::EaseOutCubic).target(&target).build().play();
                } else {
                    adj.set_value(adj.lower());
                }
                return;
            }
        }
        let mut c = w.first_child();
        while let Some(x) = c {
            c = x.next_sibling();
            queue.push_back(x);
        }
    }
}
