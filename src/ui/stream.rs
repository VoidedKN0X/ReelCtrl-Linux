// SPDX-License-Identifier: GPL-3.0-only
//! "Open a network stream": an address (http and https files, HLS .m3u8 and DASH .mpd streams,
//! RTSP and RTMP cameras and servers, Icecast radio, and GVfs places such as smb:// or sftp://),
//! and the streams you opened before.

use adw::prelude::*;

use crate::data::settings;
use crate::events::Event;
use crate::i18n::t;
use crate::ui::widgets::*;
use crate::ui::window::Window;

const SCHEMES: [&str; 16] = ["http", "https", "rtsp", "rtsps", "rtmp", "rtmps", "mms", "mmsh", "srt", "udp", "rtp", "smb", "sftp", "ftp", "dav", "davs"];

/// Whether `s` looks like an address ReelCtrl can open.
pub fn valid(s: &str) -> bool {
    let s = s.trim();
    let Some((scheme, rest)) = s.split_once("://") else { return false };
    !rest.is_empty() && (SCHEMES.contains(&scheme.to_ascii_lowercase().as_str()) || gtk::gio::Vfs::default().supported_uri_schemes().iter().any(|x| x.eq_ignore_ascii_case(scheme)))
}

fn play(win: &Window, url: &str) {
    let url = url.trim().to_string();
    if !valid(&url) {
        win.toast(t("That isn't an address ReelCtrl can open"));
        return;
    }
    settings::update(|s| {
        if s.history {
            s.recent_streams.retain(|x| *x != url);
            s.recent_streams.insert(0, url.clone());
        }
    });
    crate::events::emit(Event::Settings);
    crate::ui::browse::open_uris(win, vec![url]);
}

pub fn page(win: &Window, prefill: Option<&str>) -> adw::NavigationPage {
    let col = column();
    let entry = gtk::Entry::builder().placeholder_text("https://…").input_purpose(gtk::InputPurpose::Url).hexpand(true).build();
    crate::ui::hint::fits(&entry);
    if let Some(u) = prefill {
        entry.set_text(u);
    }
    col.append(&label(t("Network address"), &["ctrl-label"]));
    col.append(&entry);
    let w = win.clone();
    let e2 = entry.clone();
    let go = wide_button("media-playback-start-symbolic", t("Play"), true, move || play(&w, &e2.text()));
    go.set_sensitive(prefill.is_some_and(valid));
    {
        let go = go.clone();
        entry.connect_changed(move |e| go.set_sensitive(valid(&e.text())));
    }
    let w = win.clone();
    entry.connect_activate(move |e| play(&w, &e.text()));
    col.append(&go);
    col.append(&label(t("Video and audio files over http and https, HLS (.m3u8) and DASH (.mpd) streams, RTSP and RTMP, internet radio, and network places such as smb:// or sftp://."), &["dim-label", "caption"]));
    let recent_box = vbox(12);
    col.append(&recent_box);
    let fill = {
        let (win, recent_box, entry) = (win.clone(), recent_box.clone(), entry.clone());
        move || {
            clear(&recent_box);
            let settings::Settings { recent_streams: recent, recent_names: names, .. } = settings::load();
            if recent.is_empty() {
                return;
            }
            let g = group(Some(t("Recent streams")), None);
            for u in recent {
                let (w, u2, u3, e) = (win.clone(), u.clone(), u.clone(), entry.clone());
                let r = action_row(&names.get(&u).cloned().unwrap_or_else(|| crate::media::title_from_uri(&u)), Some(&crate::media::shown_address(&u)), Some("network-server-symbolic"), move || play(&w, &u2));
                let edit = gtk::Button::builder().icon_name("document-edit-symbolic").tooltip_text(t("Edit")).css_classes(["flat"]).valign(gtk::Align::Center).build();
                let u4 = u.clone();
                edit.connect_clicked(move |_| e.set_text(&u4));
                r.add_suffix(&edit);
                let rm = gtk::Button::builder().icon_name("list-remove-symbolic").tooltip_text(t("Remove")).css_classes(["flat"]).valign(gtk::Align::Center).build();
                rm.connect_clicked(move |_| {
                    settings::update(|s| s.recent_streams.retain(|x| *x != u3));
                    crate::events::emit(Event::Settings);
                });
                r.add_suffix(&rm);
                g.add(&r);
            }
            recent_box.append(&g);
        }
    };
    fill();
    crate::events::on(Event::Settings, &recent_box, fill);
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&BackBar::new(t("Network stream"), None).hb);
    tv.set_content(Some(&scrolled(&col)));
    let page = adw::NavigationPage::builder().title(t("Network stream")).tag("stream").child(&tv).build();
    let e = entry.clone();
    page.connect_shown(move |_| {
        e.grab_focus();
    });
    page
}

#[cfg(test)]
mod tests {
    #[test]
    fn addresses() {
        assert!(super::valid("https://example.org/live.m3u8"));
        assert!(super::valid("rtsp://cam.local:554/stream"));
        assert!(!super::valid("example.org/video.mp4"));
        assert!(!super::valid("javascript://x"));
    }
}
