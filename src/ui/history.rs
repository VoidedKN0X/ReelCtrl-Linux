// SPDX-License-Identifier: GPL-3.0-only
//! History: what you played, newest first, with how far you got; tap to play again.

use adw::prelude::*;
use gtk::glib;

use crate::data::resume;
use crate::events::Event;
use crate::i18n::t;
use crate::player::{self, Item, Options};
use crate::ui::util::{date_time, duration};
use crate::ui::widgets::*;
use crate::ui::window::Window;

pub fn page(win: &Window) -> adw::NavigationPage {
    let content = vbox(0);
    let fill = {
        let (win, content) = (win.clone(), content.clone());
        move || {
            clear(&content);
            let list = resume::history();
            if list.is_empty() {
                content.append(&message_view("document-open-recent-symbolic", t("Nothing played yet"), Some(if crate::data::settings::load().history { t("What you play shows here.") } else { t("The history is off (Settings > Playback).") }), None));
                return;
            }
            let col = column();
            let lb = crate::ui::widgets::list();
            for r in list.into_iter().take(300) {
                let item = Item::from_uri(&r.uri);
                let row = adw::ActionRow::builder().title(glib::markup_escape_text(&r.title)).activatable(true).build();
                row.set_title_lines(2);
                let mut sub = vec![date_time(r.last_ms, false)];
                if r.played {
                    sub.push(t("played").to_string());
                } else if let Some(at) = r.resume_at() {
                    sub.push(format!("{} / {}", duration(at), duration(r.duration_ms)));
                }
                row.set_subtitle(&glib::markup_escape_text(&sub.join(" · ")));
                let art = crate::ui::cards::item_art(Some(&item), if item.video { 64 } else { 44 }, if item.video { 36 } else { 44 });
                art.add_css_class(if item.video { "row-thumb" } else { "row-art" });
                art.set_valign(gtk::Align::Center);
                row.add_prefix(&art);
                let w = win.clone();
                let it = item.clone();
                row.connect_activated(move |_| {
                    player::play(vec![it.clone()], 0, Options::default());
                    if !it.video {
                        player::open_now_playing(&w);
                    }
                });
                let uri = r.uri.clone();
                let rm = gtk::Button::builder().icon_name("list-remove-symbolic").tooltip_text(t("Remove from history")).css_classes(["flat"]).valign(gtk::Align::Center).build();
                rm.connect_clicked(move |_| resume::forget(&uri));
                row.add_suffix(&rm);
                lb.append(&row);
            }
            col.append(&lb);
            content.append(&col);
        }
    };
    fill();
    crate::events::on(Event::Progress, &content, fill);
    let tv = adw::ToolbarView::new();
    let bar = BackBar::new(t("History"), None);
    let w = win.clone();
    bar.pack_end(&square_button("edit-clear-all-symbolic", t("Clear history"), move || {
        confirm(w.widget(), t("Clear the history?"), t("What you played and where you left off are forgotten. Played marks stay."), t("Clear"), true, || {
            resume::clear_history();
        });
    }));
    tv.add_top_bar(&bar.hb);
    tv.set_content(Some(&scrolled(&content)));
    adw::NavigationPage::builder().title(t("History")).tag("history").child(&tv).build()
}
