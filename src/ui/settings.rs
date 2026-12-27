// SPDX-License-Identifier: GPL-3.0-only
//! Settings: the library, playback, gestures, subtitles and languages, the equalizer, default
//! apps, appearance, privacy and security with the app lock, and backing up the settings.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::data::backup::{self, BackupError};
use crate::data::settings::{self, LOCK_TIMEOUTS, SEEK_STEPS, SUBTITLE_COLOURS, SUBTITLE_SIZES};
use crate::data::{defaults, fprint, lock, resume};
use crate::events::{self, Event};
use crate::i18n::{f, t};
use crate::media::library;
use crate::rt;
use crate::ui::widgets::*;
use crate::ui::window::Window;

pub fn sub_page(title: &str, tag: &str, child: &impl IsA<gtk::Widget>) -> adw::NavigationPage {
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&BackBar::new(title, None).hb);
    tv.set_content(Some(child));
    adw::NavigationPage::builder().title(title).tag(tag).child(&tv).build()
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let col = column();
    build(win, &col);
    let page = sub_page(t("Settings"), "settings", &scrolled(&col));
    let (w, c) = (win.clone(), col.clone());
    page.connect_showing(move |_| {
        clear(&c);
        build(&w, &c);
    });
    let (w, c) = (win.clone(), col.clone());
    events::on(Event::Settings, &col, move || {
        let scroll = c.ancestor(gtk::ScrolledWindow::static_type()).and_then(|s| s.downcast::<gtk::ScrolledWindow>().ok()).map(|s| s.vadjustment().value());
        clear(&c);
        build(&w, &c);
        if let Some(v) = scroll {
            let c2 = c.clone();
            glib::idle_add_local_once(move || {
                if let Some(s) = c2.ancestor(gtk::ScrolledWindow::static_type()).and_then(|s| s.downcast::<gtk::ScrolledWindow>().ok()) {
                    s.vadjustment().set_value(v);
                }
            });
        }
    });
    page
}

/// A row that shows its current choice and picks another in a bottom sheet.
fn choice<T: Clone + PartialEq + 'static>(win: &Window, title: &str, icon_name: &str, options: Vec<(T, String)>, selected: T, on: impl Fn(T) + 'static) -> adw::ActionRow {
    let current = options.iter().find(|(v, _)| *v == selected).map(|(_, n)| n.clone()).unwrap_or_default();
    let (w, title2) = (win.clone(), title.to_string());
    let on = Rc::new(on);
    nav_row(title, Some(&current), Some(icon_name), move || {
        let on = on.clone();
        choice_sheet(w.widget(), &title2, options.clone(), Some(selected.clone()), move |v| on(v));
    })
}

fn set(f: impl FnOnce(&mut settings::Settings)) {
    settings::update(f);
    events::emit(Event::Settings);
}

/// Switches that change nothing on screen (the page isn't rebuilt).
fn quiet(f: impl FnOnce(&mut settings::Settings)) {
    settings::update(f);
}

pub fn theme_name(k: &str) -> &'static str {
    match k {
        "light" => t("Light"),
        "dark" => t("Dark"),
        "black" => t("Pure black"),
        _ => t("Follow system"),
    }
}

pub fn lock_timeout_label(s: i64) -> &'static str {
    match s {
        0 => t("As soon as you leave the app"),
        60 => t("After 1 minute away"),
        300 => t("After 5 minutes away"),
        900 => t("After 15 minutes away"),
        3600 => t("After 1 hour away"),
        _ => t("Only when the app restarts"),
    }
}

fn colour_name(k: &str) -> &'static str {
    match k {
        "yellow" => t("Yellow"),
        "green" => t("Green"),
        "cyan" => t("Cyan"),
        "grey" => t("Grey"),
        _ => t("White"),
    }
}

fn language_options() -> Vec<(String, String)> {
    let mut v = vec![(String::new(), t("As the file says").to_string())];
    v.extend(crate::player::languages().into_iter().map(|(c, n)| (c.to_string(), n.to_string())));
    v
}

fn build(win: &Window, col: &gtk::Box) {
    let s = settings::load();
    // Library
    let g = group(Some(t("Library")), None);
    let w = win.clone();
    let n = library::roots().len();
    g.add(&nav_row(t("Library folders"), Some(&crate::i18n::p("{n} folder", "{n} folders", n as i64)), Some("folder-videos-symbolic"), move || w.push(&folders_page(&w))));
    let w = win.clone();
    g.add(&action_row(t("Read the library again"), Some(t("Reads every file's details and album art again")), Some("view-refresh-symbolic"), move || {
        library::forget_cache();
        crate::media::thumbs::clear();
        library::reload();
        w.toast(t("Reading the library…"));
    }));
    col.append(&g);

    // Playback
    let g = group(Some(t("Playback")), None);
    g.add(&switch_row(t("Resume videos"), Some(t("Carry on where you left off")), Some("media-seek-forward-symbolic"), s.resume_video, |on| quiet(|s| s.resume_video = on)));
    g.add(&switch_row(t("Resume long audio"), Some(t("Audio books and podcasts of 10 minutes or more carry on where you left off")), Some("audio-headphones-symbolic"), s.resume_audio, |on| quiet(|s| s.resume_audio = on)));
    g.add(&switch_row(t("Play the next video"), Some(t("After a video ends, the next one in its folder or list plays")), Some("media-skip-forward-symbolic"), s.autoplay_next, |on| quiet(|s| s.autoplay_next = on)));
    g.add(&switch_row(t("Keep playing in the background"), Some(t("Leaving the video player carries on with the sound only, with the media controls on the lock screen")), Some("audio-speakers-symbolic"), s.background_video, |on| quiet(|s| s.background_video = on)));
    g.add(&switch_row(t("Keep the screen on"), Some(t("While a video plays")), Some("display-brightness-symbolic"), s.keep_screen_on, |on| quiet(|s| s.keep_screen_on = on)));
    g.add(&switch_row(t("Hardware decoding"), Some(t("Uses the phone's video decoder: cooler and longer on battery. ReelCtrl falls back to software by itself when a video gets stuck. Applies from the next video.")), Some("system-run-symbolic"), s.hardware_decoding, |on| quiet(|s| s.hardware_decoding = on)));
    g.add(&switch_row(t("Save playback diagnostics"), Some(t("Keeps a small technical log of playback problems (decoders, dropped frames, what ReelCtrl did when a video got stuck; never names or addresses) to attach to a bug report")), Some("text-x-generic-symbolic"), s.playback_diagnostics, |on| {
        if !on {
            crate::player::diag::clear();
        }
        set(|s| s.playback_diagnostics = on);
    }));
    if s.playback_diagnostics {
        let w = win.clone();
        g.add(&action_row(t("Save the log to a file"), Some(t("To attach to a bug report")), Some("reelctrl-download-symbolic"), move || {
            lock::expect_return();
            let d = gtk::FileDialog::builder().initial_name("reelctrl-playback.log").modal(true).build();
            let w2 = w.clone();
            d.save(Some(w.widget()), gio::Cancellable::NONE, move |res| {
                let Ok(file) = res else { return };
                let ok = file.replace_contents(crate::player::diag::text().as_bytes(), None, false, gio::FileCreateFlags::REPLACE_DESTINATION, gio::Cancellable::NONE).is_ok();
                w2.toast(if ok { t("Saved") } else { t("Couldn't save the file") });
            });
        }));
    }
    let w = win.clone();
    g.add(&nav_row(t("Equalizer"), Some(if s.eq_on { crate::player::sheets_preset_name(&s.eq_preset) } else { t("Off") }), Some("multimedia-equalizer-symbolic"), move || w.push(&crate::player::equalizer_page(&w))));
    col.append(&g);

    // Gestures
    let g = group(Some(t("Gestures in the player")), Some(t("Swipe up and down on the left for brightness and on the right for volume, sideways to seek; double-tap a side to jump, the middle to pause; pinch to zoom.")));
    g.add(&choice(win, t("Double-tap jumps"), "media-seek-forward-symbolic", SEEK_STEPS.iter().map(|v| (*v, f("{n} seconds", &[("n", v)]))).collect(), s.seek_step, |v| set(|s| s.seek_step = v)));
    g.add(&switch_row(t("Double-tap to jump"), None, None, s.double_tap_seek, |on| quiet(|s| s.double_tap_seek = on)));
    g.add(&switch_row(t("Swipe for volume"), None, None, s.gesture_volume, |on| quiet(|s| s.gesture_volume = on)));
    g.add(&switch_row(t("Swipe for brightness"), None, None, s.gesture_brightness, |on| quiet(|s| s.gesture_brightness = on)));
    g.add(&switch_row(t("Swipe to seek"), None, None, s.gesture_seek, |on| quiet(|s| s.gesture_seek = on)));
    g.add(&switch_row(t("Pinch to zoom"), None, None, s.pinch_zoom, |on| quiet(|s| s.pinch_zoom = on)));
    g.add(&switch_row(t("Volume up to 200 %"), Some(t("For quiet videos. Loud parts can distort.")), None, s.volume_boost, |on| quiet(|s| s.volume_boost = on)));
    col.append(&g);

    // Subtitles and languages
    let g = group(Some(t("Subtitles and languages")), None);
    g.add(&switch_row(t("Load subtitle files"), Some(t("A subtitle file next to a video with the same name (film.srt, film.en.srt) shows with it")), Some("media-view-subtitles-symbolic"), s.subtitles_autoload, |on| quiet(|s| s.subtitles_autoload = on)));
    g.add(&choice(win, t("Subtitle size"), "preferences-desktop-font-symbolic", SUBTITLE_SIZES.iter().map(|v| (*v, format!("{v} %"))).collect(), s.subtitle_size, |v| {
        set(|s| s.subtitle_size = v);
        if let Some(p) = crate::player::active() {
            p.apply_subtitle_style();
        }
    }));
    g.add(&choice(win, t("Subtitle colour"), "preferences-color-symbolic", SUBTITLE_COLOURS.iter().map(|(k, _)| (k.to_string(), colour_name(k).to_string())).collect(), s.subtitle_colour.clone(), |v| {
        set(|s| s.subtitle_colour = v);
        if let Some(p) = crate::player::active() {
            p.apply_subtitle_style();
        }
    }));
    g.add(&choice(win, t("Subtitle language"), "preferences-desktop-locale-symbolic", language_options(), s.subtitle_language.clone(), |v| set(|s| s.subtitle_language = v)));
    g.add(&choice(win, t("Audio language"), "audio-x-generic-symbolic", language_options(), s.audio_language.clone(), |v| set(|s| s.audio_language = v)));
    col.append(&g);

    // Default apps
    let g = group(Some(t("Default apps")), None);
    for videos in [true, false] {
        let is = defaults::is_default(videos);
        let r = row(
            if videos { t("Use as default for videos") } else { t("Use as default for music") },
            Some(match (videos, is) {
                (true, true) => t("ReelCtrl opens videos you tap in other apps"),
                (false, true) => t("ReelCtrl opens music you tap in other apps"),
                (true, false) => t("Another app opens videos now. Tap to use ReelCtrl"),
                (false, false) => t("Another app opens music now. Tap to use ReelCtrl"),
            }),
            Some(if videos { "video-x-generic-symbolic" } else { "audio-x-generic-symbolic" }),
        );
        if is {
            r.add_suffix(&icon("object-select-symbolic", 16, &["accent-icon"]));
        } else {
            r.set_activatable(true);
            let w = win.clone();
            r.connect_activated(move |_| {
                if !defaults::make_default(videos) {
                    w.toast(t("Couldn't change the default app"));
                }
                events::emit(Event::Settings);
            });
        }
        g.add(&r);
    }
    col.append(&g);

    // Appearance
    let g = group(Some(t("Appearance")), None);
    g.add(&choice(win, t("Theme"), "weather-clear-night-symbolic", crate::theme::CHOICES.iter().map(|(k, _)| (k.to_string(), theme_name(k).to_string())).collect(), s.theme.clone(), |c| {
        set(|s| s.theme = c.clone());
        crate::theme::apply(&c);
    }));
    g.add(&switch_row(t("Colour from wallpaper"), Some(t("Use your wallpaper's colour as the accent instead of this app's own")), None, s.wallpaper_colour, |on| {
        let s = settings::update(|s| s.wallpaper_colour = on);
        crate::theme::set_options(s.wallpaper_colour, s.reduce_transparency);
    }));
    g.add(&switch_row(t("Reduce transparency"), Some(t("Solid panels instead of glass, nothing blurred")), None, s.reduce_transparency, |on| {
        let s = settings::update(|s| s.reduce_transparency = on);
        crate::theme::set_options(s.wallpaper_colour, s.reduce_transparency);
    }));
    col.append(&g);

    privacy_group(win, col, &s);
    backup_group(win, col);
}

/// Where the library comes from: the Videos and Music folders and any folder you add.
pub fn folders_page(win: &Window) -> adw::NavigationPage {
    let col = column();
    let fill = {
        let (win, col) = (win.clone(), col.clone());
        move || {
            clear(&col);
            let s = settings::load();
            let g = group(None, Some(t("Videos and music in these folders (and their subfolders) show in the Videos and Audio tabs. A folder with a .nomedia file is left out.")));
            g.add(&switch_row(t("Videos folder"), Some(&library::videos_dir().to_string_lossy()), Some("folder-videos-symbolic"), s.use_videos_folder, |on| {
                set(|s| s.use_videos_folder = on);
                library::reload();
            }));
            g.add(&switch_row(t("Music folder"), Some(&library::music_dir().to_string_lossy()), Some("folder-music-symbolic"), s.use_music_folder, |on| {
                set(|s| s.use_music_folder = on);
                library::reload();
            }));
            for p in s.extra_folders.clone() {
                let r = row(&p, None, Some("folder-symbolic"));
                let p2 = p.clone();
                let rm = gtk::Button::builder().icon_name("list-remove-symbolic").css_classes(["flat"]).tooltip_text(t("Remove")).valign(gtk::Align::Center).build();
                rm.connect_clicked(move |_| {
                    set(|s| s.extra_folders.retain(|x| *x != p2));
                    library::reload();
                });
                r.add_suffix(&rm);
                g.add(&r);
            }
            let w = win.clone();
            g.add(&action_row(t("Add a folder"), Some(t("Its videos and music show in ReelCtrl too")), Some("list-add-symbolic"), move || {
                lock::expect_return();
                let fd = gtk::FileDialog::builder().modal(true).title(t("Add a folder")).build();
                fd.select_folder(Some(w.widget()), gio::Cancellable::NONE, move |r| {
                    if let Some(p) = r.ok().and_then(|f| f.path()) {
                        let p = p.to_string_lossy().to_string();
                        set(|s| {
                            if !s.extra_folders.contains(&p) {
                                s.extra_folders.push(p);
                            }
                        });
                        library::reload();
                    }
                });
            }));
            col.append(&g);
        }
    };
    fill();
    events::on(Event::Settings, &col, fill);
    sub_page(t("Library folders"), "folders", &scrolled(&col))
}

fn backup_group(win: &Window, col: &gtk::Box) {
    let g = group(Some(t("Back up and restore")), Some(t("Only ReelCtrl's settings go in the file: no PIN, no history, no positions and no playlists.")));
    let w = win.clone();
    g.add(&action_row(t("Save settings to a file"), Some(t("Playback, gestures, subtitles, equalizer, library folders and network places")), Some("reelctrl-download-symbolic"), move || {
        lock::expect_return();
        let d = gtk::FileDialog::builder().initial_name(format!("reelctrl-settings-{}.json", crate::ui::util::today_iso())).modal(true).build();
        let w2 = w.clone();
        d.save(Some(w.widget()), gio::Cancellable::NONE, move |res| {
            let Ok(file) = res else { return };
            let now = glib::DateTime::now_local().ok().and_then(|d| d.format_iso8601().ok()).map(|s| s.to_string()).unwrap_or_default();
            let text = backup::export(&settings::load(), &now);
            let ok = file.replace_contents(text.as_bytes(), None, false, gio::FileCreateFlags::REPLACE_DESTINATION, gio::Cancellable::NONE).is_ok();
            w2.toast(if ok { t("Settings saved") } else { t("Couldn't save the file") });
        });
    }));
    let w = win.clone();
    g.add(&action_row(t("Restore settings from a file"), Some(t("Asks before anything is replaced")), Some("reelctrl-upload-symbolic"), move || {
        lock::expect_return();
        let d = gtk::FileDialog::builder().modal(true).build();
        let w2 = w.clone();
        d.open(Some(w.widget()), gio::Cancellable::NONE, move |res| {
            let Ok(file) = res else { return };
            let bytes = match file.load_contents(gio::Cancellable::NONE) {
                Ok((b, _)) if b.len() <= backup::MAX_BYTES => b,
                Ok(_) => {
                    w2.toast(t("This isn't a ReelCtrl settings file"));
                    return;
                }
                Err(_) => {
                    w2.toast(t("Couldn't read the file"));
                    return;
                }
            };
            match backup::parse(&String::from_utf8_lossy(&bytes)) {
                Err(BackupError::TooNew) => w2.toast(t("This file is from a newer ReelCtrl. Update the app first.")),
                Err(BackupError::NotValid) => w2.toast(t("This isn't a ReelCtrl settings file")),
                Ok(b) => {
                    let when: String = b.created_at.clone().unwrap_or_else(|| "?".into()).chars().take(10).collect();
                    let w3 = w2.clone();
                    confirm(w2.widget(), t("Restore these settings?"), &f("Saved on {date}. This replaces your playback, gesture, subtitle, equalizer and look settings, library folders and network places. \"Lock again\" can only get stricter; the app lock and your PIN don't change.", &[("date", &when)]), t("Restore"), false, move || {
                        let (s, ok) = settings::change(|s| *s = backup::apply(&b, s));
                        crate::theme::apply(&s.theme);
                        crate::theme::set_options(s.wallpaper_colour, s.reduce_transparency);
                        events::emit(Event::Settings);
                        library::reload();
                        if ok {
                            w3.toast(t("Settings restored"));
                        }
                    });
                }
            }
        });
    }));
    col.append(&g);
}

fn privacy_group(win: &Window, col: &gtk::Box, s: &settings::Settings) {
    let g = group(Some(t("Privacy and security")), Some(t("ReelCtrl works offline: no accounts, no analytics. It only goes online for the streams and network places you open.")));
    g.add(&switch_row(t("Keep a history"), Some(t("What you played, for History and Continue watching")), Some("document-open-recent-symbolic"), s.history, |on| quiet(|s| s.history = on)));
    let w = win.clone();
    g.add(&action_row(t("Clear history"), Some(t("Forgets what you played, where you left off and recent streams")), Some("edit-clear-all-symbolic"), move || {
        let w2 = w.clone();
        confirm(w.widget(), t("Clear the history?"), t("What you played, where you left off and recent streams are forgotten. Played marks stay."), t("Clear"), true, move || {
            let gone = resume::clear_history();
            let ok = settings::change(|s| s.recent_streams.clear()).1;
            events::emit(Event::Settings);
            if gone && ok {
                w2.toast(t("History cleared"));
            }
        });
    }));
    let w = win.clone();
    let sw = switch_row(t("App lock"), Some(t("Ask for an app PIN (and optionally your fingerprint) when opening ReelCtrl. Music keeps playing while it's locked.")), Some("system-lock-screen-symbolic"), lock::enabled(), move |on| {
        if on == lock::enabled() {
            return;
        }
        if on {
            crate::ui::lock::enable(&w);
        } else {
            crate::ui::lock::disable(&w);
        }
    });
    // Back on Settings without finishing the PIN page: the switch shows the real state.
    sw.connect_map(|r| r.set_active(lock::enabled()));
    g.add(&sw);
    if lock::enabled() {
        let w = win.clone();
        g.add(&nav_row(t("Change app PIN"), Some(&f("At least {n} digits, separate from your phone's PIN", &[("n", &lock::PIN_MIN)])), Some("dialog-password-symbolic"), move || crate::ui::lock::change(&w)));
        let fp_on = lock::fingerprint_enabled();
        let fp = switch_row(t("Unlock with fingerprint"), Some(t("Checked by the phone's fingerprint reader (fprintd). The PIN is still needed after a restart and every 72 hours.")), Some("auth-fingerprint-symbolic"), fp_on, {
            let w = win.clone();
            move |on| {
                if on == lock::fingerprint_enabled() {
                    return;
                }
                if !on {
                    rt::spawn_local(async { rt::run(lock::disable_fingerprint()).await });
                    return;
                }
                let (w2, stays) = (w.clone(), crate::ui::lock::page_stays(&w));
                crate::ui::lock::before_fingerprint(&w, std::rc::Rc::new(move |at| {
                    if lock::locks() != at {
                        return;
                    }
                    // Confirm your fingerprint once before it can unlock.
                    let (w, stays) = (w2.clone(), stays.clone());
                    w.toast(t("Touch the fingerprint sensor"));
                    rt::spawn_local(async move {
                        let front = w.widget().clone();
                        let matched = fprint::ask(None, || lock::locks() == at && front.is_active() && stays()).await == fprint::Answer::Match;
                        let fingers = if matched { fprint::fingers().await } else { None };
                        let ok = lock::locks() == at && rt::run(lock::enable_fingerprint(fingers)).await;
                        if lock::locks() != at {
                            return;
                        }
                        if !ok {
                            w.toast(t("Couldn't set up fingerprint unlock"));
                        }
                        events::emit(Event::Settings);
                    });
                }));
            }
        });
        // Left without the PIN: the switch shows the real state again.
        fp.connect_map(|r| r.set_active(lock::fingerprint_enabled()));
        if !fp_on {
            let fp2 = fp.clone();
            fp.set_sensitive(false);
            rt::spawn_local(async move {
                let have = fprint::available().await;
                fp2.set_sensitive(have);
                if !have {
                    fp2.set_subtitle(t("Set up a fingerprint on this phone first"));
                }
            });
        }
        g.add(&fp);
        g.add(&choice(win, t("Lock again"), "alarm-symbolic", LOCK_TIMEOUTS.iter().map(|s| (*s, lock_timeout_label(*s).to_string())).collect(), s.lock_timeout, |v| set(|s| s.lock_timeout = v)));
    }
    col.append(&g);
}
