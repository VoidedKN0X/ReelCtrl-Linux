// SPDX-License-Identifier: GPL-3.0-only
//! You, opened from the profile picture on every tab. ReelCtrl has no accounts, so the card at the
//! top is this phone and what's in the library. Then History and Settings, and the About section
//! every Ctrl app ends with.

use adw::prelude::*;

use crate::i18n::{f, p, t};
use crate::media::library;
use crate::ui::widgets::*;
use crate::ui::window::Window;

const SPONSOR_URL: &str = "https://github.com/sponsors/VoidedKN0X";
const REPO_URL: &str = "https://github.com/VoidedKN0X/ReelCtrl-Linux";
const ISSUES_URL: &str = "https://github.com/VoidedKN0X/ReelCtrl-Linux/issues";
const LICENCE_URL: &str = "https://www.gnu.org/licenses/gpl-3.0.html";

/// For checking screens on a device (REELCTRL_PAGE).
pub fn open_named(w: &Window, name: &str) {
    match name {
        "you" => w.push(&page(w)),
        #[cfg(feature = "testhooks")]
        "toast" => w.toast("A message that is long enough to wrap over two lines"),
        "settings" => w.push(&crate::ui::settings::page(w)),
        "settings:end" | "settings:middle" => {
            let p = crate::ui::settings::page(w);
            w.push(&p);
            let end = name == "settings:end";
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || {
                let mut c = p.child();
                while let Some(x) = c {
                    if let Ok(s) = x.clone().downcast::<gtk::ScrolledWindow>() {
                        let a = s.vadjustment();
                        a.set_value(if end { a.upper() } else { a.upper() * 0.4 });
                        break;
                    }
                    c = x.first_child().or_else(|| x.last_child());
                }
            });
        }
        "folders" => w.push(&crate::ui::settings::folders_page(w)),
        "history" => w.push(&crate::ui::history::page(w)),
        "stream" => w.push(&crate::ui::stream::page(w, None)),
        "equalizer" => w.push(&crate::player::equalizer_page(w)),
        "nowplaying" => crate::player::open_now_playing(w),
        "queue" => crate::player::open_queue(w),
        "back" => {
            w.nav().pop();
        }
        n if n.starts_with("tab:") => w.select_tab(match &n[4..] {
            "audio" => "audio",
            "browse" => "browse",
            "playlists" => "playlists",
            _ => "videos",
        }),
        n if n.starts_with("info:") => {
            let v = library::items();
            if let Some(m) = v.get(n[5..].parse::<usize>().unwrap_or(0)) {
                crate::player::info_sheet(&crate::player::Item::from_media(m));
            }
        }
        "lockon" => crate::ui::lock::enable(w),
        "lockoff" => crate::ui::lock::disable(w),
        n if n.starts_with("album:") => {
            // album:<n> opens the nth album.
            let i: usize = n[6..].parse().unwrap_or(0);
            if let Some(a) = library::albums(&library::audio()).get(i) {
                w.push(&crate::ui::audio::album_page(w, &a.key));
            }
        }
        n if n.starts_with("playlist:") => {
            if let Some(pl) = crate::data::playlists::all().get(n[9..].parse::<usize>().unwrap_or(0)) {
                w.push(&crate::ui::playlists::page(w, pl.id));
            }
        }
        n if n.starts_with("browse:") => {
            let path = std::path::PathBuf::from(&n[7..]);
            let uri = gtk::glib::filename_to_uri(&path, None).map(|u| u.to_string()).unwrap_or_default();
            w.push(&crate::ui::browse::folder_page(w, &uri, &path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
        }
        n if n.starts_with("play:") => {
            // play:<n> plays the nth video of the library (as the Videos tab sorts them).
            let s = crate::data::settings::load();
            let mut v = library::videos();
            library::sort_videos(&mut v, &s.video_sort, s.video_sort_desc);
            let i: usize = n[5..].parse().unwrap_or(0);
            if !v.is_empty() {
                crate::ui::actions::play_at(w, &v, i.min(v.len() - 1));
            }
        }
        n if n.starts_with("song:") => {
            let mut v = library::audio();
            library::sort_songs(&mut v, "album");
            let i: usize = n[5..].parse().unwrap_or(0);
            if !v.is_empty() {
                crate::ui::actions::play_at(w, &v, i.min(v.len() - 1));
            }
        }
        _ => {}
    }
}

fn device_name() -> String {
    let pretty = std::fs::read_to_string("/etc/machine-info").ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix("PRETTY_HOSTNAME=").map(|v| v.trim_matches('"').to_string())));
    let model = std::fs::read_to_string("/proc/device-tree/model").ok().map(|s| s.trim_matches(char::from(0)).trim().to_string());
    pretty.filter(|s| !s.is_empty()).or(model.filter(|s| !s.is_empty())).unwrap_or_else(|| t("This phone").to_string())
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let col = column();
    let card = hbox(16);
    card.set_margin_top(10);
    card.set_margin_bottom(14);
    card.set_margin_start(4);
    let tile = gtk::Box::builder().css_classes(["avatar-tile"]).hexpand(false).valign(gtk::Align::Center).build();
    let i = icon("reelctrl-phone-symbolic", 30, &[]);
    i.set_hexpand(true);
    tile.append(&i);
    // A 68 square: the spare width goes to the name, not the tile.
    tile.set_hexpand(false);
    card.append(&tile);
    let who = vbox(4);
    who.set_valign(gtk::Align::Center);
    who.append(&gtk::Label::builder().label(device_name()).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["title-2"]).build());
    let items = library::items();
    let videos = items.iter().filter(|m| m.is_video()).count();
    who.append(&label(&format!("{} · {}", p("{n} video", "{n} videos", videos as i64), p("{n} song", "{n} songs", (items.len() - videos) as i64)), &["mono", "dim-label"]));
    card.append(&who);
    col.append(&card);

    let g = group(Some(t("App")), None);
    let w = win.clone();
    g.add(&nav_row(t("History"), Some(t("What you played, and where you left off")), Some("document-open-recent-symbolic"), move || w.push(&crate::ui::history::page(&w))));
    let w = win.clone();
    g.add(&nav_row(t("Settings"), Some(t("Library, playback, gestures, subtitles, privacy and backup")), Some("reelctrl-tune-symbolic"), move || w.push(&crate::ui::settings::page(&w))));
    col.append(&g);

    let g = group(Some(t("About")), None);
    let w = win.clone();
    g.add(&nav_row(t("Report a bug"), Some(t("Found a problem or have an idea? Open an issue on GitHub")), Some("reelctrl-bug-symbolic"), move || open_uri(w.widget(), ISSUES_URL)));
    let w = win.clone();
    g.add(&nav_row(t("Source code"), Some("github.com/VoidedKN0X/ReelCtrl-Linux"), Some("reelctrl-code-symbolic"), move || open_uri(w.widget(), REPO_URL)));
    let w = win.clone();
    let lic = action_row(t("Licence"), Some(t("GNU General Public License v3.0")), Some("reelctrl-gavel-symbolic"), move || open_uri(w.widget(), LICENCE_URL));
    lic.add_suffix(&gtk::Label::builder().label("GPL-3.0").css_classes(["mono", "dim-label"]).build());
    g.add(&lic);
    col.append(&g);

    let foot = vbox(12);
    foot.set_margin_top(18);
    let w = win.clone();
    foot.append(&wide_button("reelctrl-heart-symbolic", t("Support ReelCtrl"), true, move || open_uri(w.widget(), SPONSOR_URL)));
    foot.append(&gtk::Label::builder().label(t("Google-free · Telemetry-free · arm64").to_uppercase()).justify(gtk::Justification::Center).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["footer-badges"]).build());
    foot.append(&gtk::Label::builder().label(f("ReelCtrl {version} · VKNXWorks", &[("version", &env!("CARGO_PKG_VERSION"))])).justify(gtk::Justification::Center).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["mono", "dim-label"]).build());
    col.append(&foot);

    let tv = adw::ToolbarView::new();
    let bar = BackBar::bare("window-close-symbolic", t("Close"), None);
    let head = ctrl_label(t("Profile"));
    head.set_xalign(0.5);
    head.set_wrap(false);
    bar.hb.set_title_widget(Some(&head));
    bar.pack_end(&gtk::Box::builder().width_request(44).build());
    tv.add_top_bar(&bar.hb);
    tv.set_content(Some(&scrolled(&col)));
    adw::NavigationPage::builder().title(t("You")).tag("you").child(&tv).build()
}
