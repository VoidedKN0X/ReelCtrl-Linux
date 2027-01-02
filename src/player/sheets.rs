// SPDX-License-Identifier: GPL-3.0-only
//! The player's sheets: audio and subtitle tracks (with the subtitle look and both delays),
//! playback options (speed, sleep timer, A-B repeat, jump to a time, repeat and shuffle,
//! chapters, screenshot, play as audio, aspect ratio), chapters, information, and the equalizer.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use super::engine::SubSelection;
use super::{Item, Player, Repeat};
use crate::data::settings::{self, EQ_BANDS, EQ_PRESETS};
use crate::i18n::{f, t};
use crate::ui::util::{duration, size};
use crate::ui::widgets::*;
use crate::ui::window::Window;

const SPEEDS: [f64; 9] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0];
const SLEEP_MINUTES: [u32; 7] = [5, 10, 15, 30, 45, 60, 90];

fn parent() -> Option<adw::ApplicationWindow> {
    Window::current().map(|w| w.widget().clone())
}

fn open_sheet(title: &str) -> Option<(adw::Dialog, gtk::Box)> {
    let w = parent()?;
    let (d, body) = sheet(&w, title);
    super::screen::sheet_opened(&d);
    Some((d, body))
}

pub fn aspect_name(a: &str) -> &'static str {
    match a {
        "fill" => t("Fill the screen"),
        "stretch" => t("Stretch"),
        "16:9" => "16:9",
        "4:3" => "4:3",
        "21:9" => "2.35:1",
        "1:1" => "1:1",
        "original" => t("Original size"),
        _ => t("Best fit"),
    }
}

fn track_label(tr: &super::engine::TrackInfo, n: usize) -> (String, Option<String>) {
    let lang = tr.language.as_deref().map(super::language_name);
    let title = match (&tr.title, &lang) {
        (Some(ti), Some(l)) if !ti.to_lowercase().contains(&l.to_lowercase()) => format!("{ti} ({l})"),
        (Some(ti), _) => ti.clone(),
        (None, Some(l)) => l.clone(),
        (None, None) => f("Track {n}", &[("n", &(n + 1))]),
    };
    (title, tr.codec.clone())
}

fn delay_text(ms: i64, what_later: &'static str, what_earlier: &'static str) -> String {
    let secs = |ms: i64| crate::ui::util::decimal(&format!("{:.1}", ms as f64 / 1000.0));
    if ms == 0 {
        t("In step with the picture").into()
    } else if ms > 0 {
        f(what_later, &[("s", &secs(ms))])
    } else {
        f(what_earlier, &[("s", &secs(-ms))])
    }
}

/// −/+ buttons for a delay (subtitles or sound), 100 ms and 500 ms steps.
fn delay_row(body: &gtk::Box, current: i64, later: &'static str, earlier: &'static str, set: Rc<dyn Fn(i64) -> i64>) {
    let label = gtk::Label::builder().xalign(0.0).css_classes(["mono"]).margin_start(4).margin_bottom(4).label(delay_text(current, later, earlier)).build();
    body.append(&label);
    let row = hbox(6);
    row.add_css_class("filter-chips");
    for (lab, step) in [("−0.5", -500i64), ("−0.1", -100), ("+0.1", 100), ("+0.5", 500), (t("Reset"), 0)] {
        let b = gtk::Button::builder().label(lab).build();
        let (label, set) = (label.clone(), set.clone());
        b.connect_clicked(move |_| {
            let v = set(step);
            label.set_label(&delay_text(v, later, earlier));
        });
        row.append(&b);
    }
    body.append(&gtk::ScrolledWindow::builder().vscrollbar_policy(gtk::PolicyType::Never).child(&row).build());
}

/// Audio tracks, subtitles (embedded, files next to the video, add a file), their look and timing.
pub fn tracks_sheet(p: &Rc<Player>) {
    let Some((d, body)) = open_sheet(t("Audio and subtitles")) else { return };
    let e = p.engine();
    let close = {
        let d = d.clone();
        move || {
            d.close();
        }
    };
    let audio = e.audio_tracks();
    if !audio.is_empty() {
        body.append(&sheet_label(t("Audio track")));
        let cur = e.current_audio();
        let items = audio
            .iter()
            .enumerate()
            .map(|(n, tr)| {
                let (title, sub) = track_label(tr, n);
                let (pw, idx, close) = (Rc::downgrade(p), tr.index, close.clone());
                (
                    title,
                    sub,
                    tr.index == cur,
                    Box::new(move || {
                        if let Some(p) = pw.upgrade() {
                            p.select_audio(idx);
                        }
                        close();
                    }) as Box<dyn Fn()>,
                )
            })
            .collect();
        body.append(&check_list(items));
    }
    let video = p.shows_video();
    if video {
        body.append(&sheet_label(t("Subtitles")));
        let sel = e.subtitle();
        let file = e.file_text();
        let text: Vec<_> = e.text_tracks().into_iter().filter(|tr| Some(tr.index) != file).collect();
        let sub_file = p.sub_file.borrow().clone();
        let mut items: Vec<(String, Option<String>, bool, Box<dyn Fn()>)> = vec![];
        {
            let (pw, close) = (Rc::downgrade(p), close.clone());
            items.push((
                t("Off").into(),
                None,
                sel == SubSelection::Off,
                Box::new(move || {
                    if let Some(p) = pw.upgrade() {
                        p.select_subtitle(SubSelection::Off);
                    }
                    close();
                }),
            ));
        }
        for (n, tr) in text.iter().enumerate() {
            let (title, sub) = track_label(tr, n);
            let (pw, idx, close) = (Rc::downgrade(p), n as i32, close.clone());
            items.push((
                title,
                sub,
                sel == SubSelection::Track(idx),
                Box::new(move || {
                    if let Some(p) = pw.upgrade() {
                        p.select_subtitle(SubSelection::Track(idx));
                    }
                    close();
                }),
            ));
        }
        // Subtitle files next to the video (the loaded one first).
        let mut files: Vec<String> = sub_file.iter().cloned().collect();
        if let Some(item) = p.current() {
            for f in Player::subtitle_files(&item) {
                if let Ok(u) = glib::filename_to_uri(&f, None) {
                    if !files.contains(&u.to_string()) {
                        files.push(u.to_string());
                    }
                }
            }
        }
        for u in files {
            let loaded = sub_file.as_deref() == Some(u.as_str());
            let name = glib::filename_from_uri(&u).ok().and_then(|(p, _)| p.file_name().map(|n| n.to_string_lossy().to_string())).unwrap_or_else(|| crate::media::title_from_uri(&u));
            let (pw, close) = (Rc::downgrade(p), close.clone());
            items.push((
                name,
                Some(t("Subtitle file").to_string()),
                loaded && sel == SubSelection::External,
                Box::new(move || {
                    if let Some(p) = pw.upgrade() {
                        if loaded {
                            p.select_subtitle(SubSelection::External);
                        } else {
                            p.add_subtitle(&u);
                        }
                    }
                    close();
                }),
            ));
        }
        body.append(&check_list(items));
        let lb = list();
        lb.set_margin_top(8);
        let (pw, close) = (Rc::downgrade(p), close.clone());
        lb.append(&nav_row(t("Add a subtitle file"), Some(t("SRT, ASS, VTT and other subtitle files")), Some("list-add-symbolic"), move || {
            close();
            let pw = pw.clone();
            let Some(w) = parent() else { return };
            crate::data::lock::expect_return();
            let filter = gtk::FileFilter::new();
            filter.set_name(Some(t("Subtitles")));
            for ext in ["srt", "ass", "ssa", "vtt", "sub", "smi", "ttml", "dfxp"] {
                filter.add_suffix(ext);
            }
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            let fd = gtk::FileDialog::builder().title(t("Add a subtitle file")).filters(&filters).modal(true).build();
            if let Some(item) = pw.upgrade().and_then(|p| p.current()).and_then(|i| i.path()).and_then(|p| p.parent().map(|d| d.to_path_buf())) {
                fd.set_initial_folder(Some(&gio::File::for_path(item)));
            }
            fd.open(Some(&w), gio::Cancellable::NONE, move |r| {
                if let (Ok(file), Some(p)) = (r, pw.upgrade()) {
                    p.add_subtitle(&file.uri());
                }
            });
        }));
        body.append(&lb);
        // Look (saved as settings).
        let s = settings::load();
        body.append(&sheet_label(t("Subtitle size")));
        let pw = Rc::downgrade(p);
        body.append(&chips(settings::SUBTITLE_SIZES.iter().map(|v| (*v, format!("{v} %"))).collect(), Some(s.subtitle_size), move |v| {
            settings::update(|s| s.subtitle_size = v);
            if let Some(p) = pw.upgrade() {
                p.apply_subtitle_style();
            }
        }));
        body.append(&sheet_label(t("Subtitle colour")));
        let names = [t("White"), t("Yellow"), t("Green"), t("Cyan"), t("Grey")];
        let pw = Rc::downgrade(p);
        body.append(&chips(settings::SUBTITLE_COLOURS.iter().zip(names).map(|((n, _), l)| (n.to_string(), l.to_string())).collect(), Some(s.subtitle_colour.clone()), move |v| {
            settings::update(|s| s.subtitle_colour = v);
            if let Some(p) = pw.upgrade() {
                p.apply_subtitle_style();
            }
        }));
        if e.supports_subtitle_delay() {
            body.append(&sheet_label(t("Subtitle delay")));
            let pw = Rc::downgrade(p);
            delay_row(&body, p.sub_delay_ms.get(), "Subtitles {s} s later", "Subtitles {s} s earlier", Rc::new(move |step| {
                let Some(p) = pw.upgrade() else { return 0 };
                p.set_subtitle_delay(if step == 0 { 0 } else { p.sub_delay_ms.get() + step });
                p.sub_delay_ms.get()
            }));
        }
    }
    body.append(&sheet_label(t("Audio delay")));
    let pw = Rc::downgrade(p);
    delay_row(&body, p.audio_delay_ms.get(), "Sound {s} s later", "Sound {s} s earlier", Rc::new(move |step| {
        let Some(p) = pw.upgrade() else { return 0 };
        p.set_audio_delay(if step == 0 { 0 } else { p.audio_delay_ms.get() + step });
        p.audio_delay_ms.get()
    }));
    let foot = label(t("Delays are for this item only. Size and colour apply to text subtitles; styled (ASS) and picture subtitles keep their own look."), &["dim-label", "caption"]);
    foot.set_margin_top(10);
    body.append(&foot);
}

fn speed_label(s: f64) -> String {
    if (s - 1.0).abs() < 0.001 { t("Normal").to_string() } else { format!("{}×", (s * 100.0).round() / 100.0) }
}

/// Playback options: speed, sleep timer, A-B repeat, jump to a time, repeat and shuffle,
/// chapters, equalizer, screenshot, play as audio or show the video, aspect ratio, add to a
/// playlist, information.
pub fn options_sheet(p: &Rc<Player>) {
    let Some((d, body)) = open_sheet(t("Playback options")) else { return };
    let close = {
        let d = d.clone();
        move || {
            d.close();
        }
    };
    body.append(&sheet_label(t("Speed")));
    let cur = p.speed.get();
    let speed_now = gtk::Label::builder().label(speed_label(cur)).css_classes(["mono"]).xalign(0.0).margin_start(4).build();
    let pw = Rc::downgrade(p);
    let sel = SPEEDS.iter().position(|s| (s - cur).abs() < 0.01);
    let sn = speed_now.clone();
    body.append(&chips(SPEEDS.iter().enumerate().map(|(i, s)| (i, speed_label(*s))).collect(), sel, move |i| {
        if let Some(p) = pw.upgrade() {
            p.set_speed(SPEEDS[i]);
            sn.set_label(&speed_label(SPEEDS[i]));
        }
    }));
    // Fine steps (0.05×).
    let fine = hbox(6);
    fine.add_css_class("filter-chips");
    for (lab, step) in [("−0.05", -0.05f64), ("+0.05", 0.05)] {
        let b = gtk::Button::builder().label(lab).build();
        let (pw, sn) = (Rc::downgrade(p), speed_now.clone());
        b.connect_clicked(move |_| {
            if let Some(p) = pw.upgrade() {
                let v = ((p.speed.get() + step) * 100.0).round() / 100.0;
                p.set_speed(v);
                sn.set_label(&speed_label(p.speed.get()));
            }
        });
        fine.append(&b);
    }
    fine.append(&speed_now);
    body.append(&fine);

    let lb = list();
    lb.set_margin_top(12);
    // Sleep timer.
    let sleep_text = if p.sleep_at_end.get() {
        t("At the end of this item").to_string()
    } else if let Some(left) = p.sleep_left_ms() {
        f("Pauses in {time}", &[("time", &duration(left))])
    } else {
        t("Off").to_string()
    };
    {
        let (pw, close) = (Rc::downgrade(p), close.clone());
        lb.append(&nav_row(t("Sleep timer"), Some(&sleep_text), Some("alarm-symbolic"), move || {
            close();
            let pw = pw.clone();
            let Some(w) = parent() else { return };
            let mut opts: Vec<(i64, String)> = vec![(0, t("Off").into())];
            opts.extend(SLEEP_MINUTES.iter().map(|m| (*m as i64, crate::i18n::p("{n} minute", "{n} minutes", *m as i64))));
            opts.push((-1, t("At the end of this item").into()));
            let sel = pw.upgrade().map(|p| if p.sleep_at_end.get() { -1 } else if p.sleep_at.get().is_none() { 0 } else { -2 });
            choice_sheet(&w, t("Sleep timer"), opts, sel, move |m| {
                if let Some(p) = pw.upgrade() {
                    match m {
                        0 => p.set_sleep(None, false),
                        -1 => p.set_sleep(None, true),
                        m => p.set_sleep(Some(m as u32), false),
                    }
                }
            });
        }));
    }
    // A-B repeat.
    {
        let ab = p.ab.get();
        let text = match ab {
            (Some(a), Some(b)) => f("Repeating {a} to {b}. Tap to stop", &[("a", &duration(a)), ("b", &duration(b))]),
            (Some(a), None) => f("A at {a}. Tap at the end of the part to set B", &[("a", &duration(a))]),
            _ => t("Tap to set A here, then again for B").to_string(),
        };
        let (pw, close) = (Rc::downgrade(p), close.clone());
        lb.append(&action_row(t("A-B repeat"), Some(&text), Some("reelctrl-ab-symbolic"), move || {
            if let Some(p) = pw.upgrade() {
                let r = p.ab_step();
                let msg = match r {
                    (Some(_), Some(_)) => t("A-B repeat on"),
                    (Some(_), None) => t("A set. Set B where the part ends"),
                    _ => t("A-B repeat off"),
                };
                if let Some(w) = Window::current() {
                    w.toast(msg);
                }
            }
            close();
        }));
    }
    // Jump to a time.
    if !p.engine().is_live() {
        let (pw, close) = (Rc::downgrade(p), close.clone());
        lb.append(&nav_row(t("Jump to time"), None, Some("go-jump-symbolic"), move || {
            close();
            let pw = pw.clone();
            let Some(w) = parent() else { return };
            let now = pw.upgrade().map(|p| duration(p.state().position_ms)).unwrap_or_default();
            ask_text(&w, t("Jump to time"), Some(t("Hours, minutes and seconds, like 1:05:30 or 12:00")), &now, "0:00", t("Jump"), move |v| {
                match (pw.upgrade(), parse_time(&v)) {
                    (Some(p), Some(ms)) => p.seek_to(ms),
                    (Some(_), None) => {
                        if let Some(w) = Window::current() {
                            w.toast(t("Hours, minutes and seconds, like 1:05:30 or 12:00"));
                        }
                    }
                    _ => {}
                }
            });
        }));
    }
    // Chapters.
    if !p.chapters().is_empty() {
        let (pw, close) = (Rc::downgrade(p), close.clone());
        lb.append(&nav_row(t("Chapters"), Some(&crate::i18n::p("{n} chapter", "{n} chapters", p.chapters().len() as i64)), Some("view-list-bullet-symbolic"), move || {
            close();
            if let Some(p) = pw.upgrade() {
                chapters_sheet(&p);
            }
        }));
    }
    // Repeat and shuffle.
    {
        let r = p.repeat();
        let text = match r {
            Repeat::Off => t("Off"),
            Repeat::All => t("Repeat all"),
            Repeat::One => t("Repeat this one"),
        };
        let pw = Rc::downgrade(p);
        let row = action_row(t("Repeat"), Some(text), Some(if r == Repeat::One { "media-playlist-repeat-song-symbolic" } else { "media-playlist-repeat-symbolic" }), || {});
        row.connect_activated(move |row| {
            if let Some(p) = pw.upgrade() {
                p.cycle_repeat();
                row.set_subtitle(match p.repeat() {
                    Repeat::Off => t("Off"),
                    Repeat::All => t("Repeat all"),
                    Repeat::One => t("Repeat this one"),
                });
            }
        });
        lb.append(&row);
        if p.queue().len() > 1 {
            let pw = Rc::downgrade(p);
            lb.append(&switch_row(t("Shuffle"), None, Some("media-playlist-shuffle-symbolic"), p.shuffled(), move |on| {
                if let Some(p) = pw.upgrade() {
                    p.set_shuffle(on);
                }
            }));
        }
    }
    // Equalizer.
    {
        let close = close.clone();
        let s = settings::load();
        lb.append(&nav_row(t("Equalizer"), Some(if s.eq_on { preset_name(&s.eq_preset) } else { t("Off") }), Some("multimedia-equalizer-symbolic"), move || {
            close();
            if let Some(w) = Window::current() {
                w.push(&equalizer_page(&w));
            }
        }));
    }
    if p.current().is_some_and(|i| i.video) {
        if p.shows_video() {
            let (pw, close1) = (Rc::downgrade(p), close.clone());
            lb.append(&action_row(t("Screenshot"), Some(t("Saves this picture in Pictures/ReelCtrl")), Some("camera-photo-symbolic"), move || {
                close1();
                let Some(p) = pw.upgrade() else { return };
                let msg = match p.screenshot() {
                    Some(f) => crate::i18n::f("Saved {name}", &[("name", &f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())]),
                    None => t("Couldn't take a screenshot").to_string(),
                };
                if let Some(w) = Window::current() {
                    w.toast(&msg);
                }
            }));
            let close = close.clone();
            lb.append(&nav_row(t("Aspect ratio"), None, Some("zoom-fit-best-symbolic"), move || {
                close();
                let Some(w) = parent() else { return };
                let Some(ui_aspect) = super::screen::current_aspect() else { return };
                choice_sheet(&w, t("Aspect ratio"), super::view::ASPECTS.iter().map(|a| (a.to_string(), aspect_name(a).to_string())).collect(), Some(ui_aspect), |a| super::screen::set_aspect(&a));
            }));
        }
        let (pw, close) = (Rc::downgrade(p), close.clone());
        let audio_only = p.audio_only.get();
        lb.append(&action_row(if audio_only { t("Show the video") } else { t("Play as audio") }, Some(if audio_only { t("Back to the picture") } else { t("Keeps playing the sound only, also in the background") }), Some(if audio_only { "video-x-generic-symbolic" } else { "audio-headphones-symbolic" }), move || {
            close();
            if let Some(p) = pw.upgrade() {
                p.set_audio_only(!audio_only);
            }
        }));
    }
    if let Some(item) = p.current() {
        let close2 = close.clone();
        let it = item.clone();
        lb.append(&nav_row(t("Add to playlist"), None, Some("list-add-symbolic"), move || {
            close2();
            if let Some(w) = Window::current() {
                crate::ui::playlists::add_to_playlist(&w, vec![it.to_entry()]);
            }
        }));
        lb.append(&nav_row(t("Information"), None, Some("help-about-symbolic"), move || {
            close();
            info_sheet(&item);
        }));
    }
    body.append(&lb);
}

/// "1:05:30", "12:00", "90" (seconds) → ms.
pub fn parse_time(s: &str) -> Option<i64> {
    let parts: Vec<&str> = s.trim().split([':', '.']).collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut total = 0i64;
    for p in &parts {
        // (Rust also reads "-5" and "+5" as numbers.)
        if !p.trim().bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        total = total.checked_mul(60)?.checked_add(p.trim().parse::<i64>().ok()?)?;
    }
    total.checked_mul(1000)
}

pub fn chapters_sheet(p: &Rc<Player>) {
    let chapters = p.chapters();
    if chapters.is_empty() {
        return;
    }
    let Some((d, body)) = open_sheet(t("Chapters")) else { return };
    let current = p.chapter_at(p.state().position_ms).unwrap_or(0);
    let items = chapters
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let (pw, d, at) = (Rc::downgrade(p), d.clone(), c.start_ms);
            (
                c.title.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| f("Chapter {n}", &[("n", &(i + 1))])),
                Some(duration(c.start_ms)),
                i == current,
                Box::new(move || {
                    if let Some(p) = pw.upgrade() {
                        p.seek_to(at);
                    }
                    d.close();
                }) as Box<dyn Fn()>,
            )
        })
        .collect();
    body.append(&check_list(items));
}

/// What an item is: where it is, size, length, and (while it plays) its tracks and decoders.
pub fn info_sheet(item: &Item) {
    let Some(w) = parent() else { return };
    let (d, body) = sheet(&w, t("Information"));
    super::screen::sheet_opened(&d);
    let lb = list();
    lb.append(&row(t("Title"), Some(&item.title), None));
    if let Some(a) = &item.artist {
        lb.append(&row(t("Artist"), Some(a), None));
    }
    if let Some(a) = &item.album {
        lb.append(&row(t("Album"), Some(a), None));
    }
    let lib = crate::media::library::by_uri(&item.uri);
    match item.path() {
        Some(path) => {
            lb.append(&row(t("File"), Some(&path.to_string_lossy()), None));
            if let Ok(md) = std::fs::metadata(&path) {
                lb.append(&row(t("Size"), Some(&size(md.len())), None));
            }
        }
        None => {
            lb.append(&row(t("Address"), Some(&crate::media::shown_address(&item.uri)), None));
        }
    }
    let dur = lib.as_ref().map(|m| m.meta.duration_ms).filter(|d| *d > 0).unwrap_or(item.duration_ms);
    if dur > 0 {
        lb.append(&row(t("Length"), Some(&duration(dur)), None));
    }
    if let Some(m) = lib.as_ref().filter(|m| m.meta.width > 0) {
        lb.append(&row(t("Picture size"), Some(&format!("{} × {}", m.meta.width, m.meta.height)), None));
    }
    if let Some(m) = lib.as_ref() {
        if let Some(g) = &m.meta.genre {
            lb.append(&row(t("Genre"), Some(g), None));
        }
        if let Some(y) = m.meta.year {
            lb.append(&row(t("Year"), Some(&y.to_string()), None));
        }
    }
    // Live details from the player when this item plays.
    if let Some(p) = super::active().filter(|p| p.current().is_some_and(|c| c.uri == item.uri)) {
        let e = p.engine();
        if let Some((w, h)) = e.video_size() {
            lb.append(&row(t("Playing at"), Some(&format!("{w} × {h}")), None));
        }
        let codecs: Vec<String> = e.video_tracks().into_iter().chain(e.audio_tracks()).filter_map(|t| t.codec).collect();
        if !codecs.is_empty() {
            lb.append(&row(t("Codecs"), Some(&codecs.join(", ")), None));
        }
        let decoders: Vec<String> = e.elements().into_iter().filter(|n| n.contains("dec") || n.starts_with("v4l2") || n.contains("demux")).collect();
        if !decoders.is_empty() {
            let hw = e.uses_hw_decoder();
            lb.append(&row(if hw { t("Decoding (hardware)") } else { t("Decoding (software)") }, Some(&decoders.join(", ")), None));
        }
    }
    body.append(&lb);
}

pub fn preset_name(k: &str) -> &'static str {
    match k {
        "flat" => t("Flat"),
        "classical" => t("Classical"),
        "club" => t("Club"),
        "dance" => t("Dance"),
        "bass" => t("Full bass"),
        "bass_treble" => t("Bass and treble"),
        "treble" => t("Full treble"),
        "headphones" => t("Headphones"),
        "hall" => t("Large hall"),
        "live" => t("Live"),
        "party" => t("Party"),
        "pop" => t("Pop"),
        "reggae" => t("Reggae"),
        "rock" => t("Rock"),
        "ska" => t("Ska"),
        "soft" => t("Soft"),
        "soft_rock" => t("Soft rock"),
        "techno" => t("Techno"),
        _ => t("Custom"),
    }
}

fn apply_eq() {
    if let Some(p) = super::active() {
        p.apply_equalizer();
    }
}

/// The equalizer: on or off, a preset, the preamp and ten bands (saved; applies to everything).
pub fn equalizer_page(_win: &Window) -> adw::NavigationPage {
    let col = column();
    let s = settings::load();
    let g = group(None, Some(t("Applies to everything ReelCtrl plays. Lower the preamp when strong boosts make the sound crackle.")));
    g.add(&switch_row(t("Equalizer"), None, Some("multimedia-equalizer-symbolic"), s.eq_on, |on| {
        settings::update(|s| s.eq_on = on);
        apply_eq();
    }));
    col.append(&g);
    let sliders: Rc<RefCell<Vec<gtk::Scale>>> = Rc::new(RefCell::new(vec![]));
    let preamp = gtk::Scale::with_range(gtk::Orientation::Horizontal, -20.0, 20.0, 0.5);
    let updating = Rc::new(std::cell::Cell::new(false));
    // Presets.
    col.append(&sheet_label(t("Preset")));
    {
        let (sliders, updating) = (sliders.clone(), updating.clone());
        let mut opts: Vec<(String, String)> = EQ_PRESETS.iter().map(|(k, _)| (k.to_string(), preset_name(k).to_string())).collect();
        opts.push(("custom".into(), t("Custom").into()));
        col.append(&chips(opts, Some(s.eq_preset.clone()), move |k| {
            let Some((_, bands)) = EQ_PRESETS.iter().find(|(n, _)| *n == k) else {
                settings::update(|s| s.eq_preset = "custom".into());
                return;
            };
            settings::update(|s| {
                s.eq_preset = k.clone();
                s.eq_bands = bands.to_vec();
                s.eq_on = true;
            });
            updating.set(true);
            for (i, sc) in sliders.borrow().iter().enumerate() {
                sc.set_value(bands[i]);
            }
            updating.set(false);
            apply_eq();
        }));
    }
    col.append(&sheet_label(t("Preamp")));
    preamp.set_value(s.eq_preamp);
    preamp.set_draw_value(true);
    preamp.set_value_pos(gtk::PositionType::Right);
    preamp.add_mark(0.0, gtk::PositionType::Bottom, None);
    preamp.set_format_value_func(|_, v| crate::ui::util::decimal(&format!("{v:+.1} dB")));
    crate::ui::slider::sends(&preamp, |v| {
        settings::update(|s| s.eq_preamp = v);
        apply_eq();
    });
    col.append(&preamp);
    col.append(&sheet_label(t("Bands")));
    let bands = gtk::Box::builder().spacing(0).homogeneous(true).css_classes(["eq-bands"]).build();
    for (i, hz) in EQ_BANDS.iter().enumerate() {
        let b = vbox(4);
        let sc = gtk::Scale::with_range(gtk::Orientation::Vertical, -24.0, 12.0, 0.5);
        sc.set_inverted(true);
        sc.set_value(s.eq_bands.get(i).copied().unwrap_or(0.0));
        sc.set_size_request(-1, 200);
        sc.set_draw_value(false);
        // (Up and down is this slider's own way; only the wheel passes it by.)
        crate::ui::slider::no_wheel(&sc);
        sc.add_mark(0.0, gtk::PositionType::Left, None);
        let val = gtk::Label::builder().label(format!("{:+.0}", sc.value())).css_classes(["mono", "caption"]).build();
        let upd = updating.clone();
        let v2 = val.clone();
        sc.connect_value_changed(move |sc| {
            v2.set_label(&format!("{:+.0}", sc.value()));
            if upd.get() {
                return;
            }
            let v = sc.value();
            settings::update(|s| {
                s.eq_bands[i] = v;
                s.eq_preset = "custom".into();
                s.eq_on = true;
            });
            apply_eq();
        });
        b.append(&val);
        b.append(&sc);
        let name = if *hz >= 1000 { format!("{}k", (*hz as f64 / 1000.0).round()) } else { hz.to_string() };
        let under = gtk::Label::builder().label(name).css_classes(["mono", "caption", "dim-label"]).build();
        // Ten bands side by side: their numbers stay small in large text.
        if crate::ui::widgets::large_text() {
            let small = gtk::pango::AttrList::new();
            small.insert(gtk::pango::AttrFloat::new_scale(0.65));
            val.set_attributes(Some(&small));
            under.set_attributes(Some(&small));
        }
        b.append(&under);
        bands.append(&b);
        sliders.borrow_mut().push(sc);
    }
    col.append(&bands);
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&BackBar::new(t("Equalizer"), None).hb);
    tv.set_content(Some(&scrolled(&col)));
    adw::NavigationPage::builder().title(t("Equalizer")).tag("equalizer").child(&tv).build()
}

#[cfg(test)]
mod tests {
    #[test]
    fn times() {
        assert_eq!(super::parse_time("1:05:30"), Some(3_930_000));
        assert_eq!(super::parse_time("12:00"), Some(720_000));
        assert_eq!(super::parse_time("90"), Some(90_000));
        for wrong in ["x", "-5", "1:-5", "+5", "", "1::2", "1:2:3:4"] {
            assert_eq!(super::parse_time(wrong), None, "{wrong}");
        }
    }
}
