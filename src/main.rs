// SPDX-License-Identifier: GPL-3.0-only
//! ReelCtrl for Linux phones: plays your videos and music, network streams and shares, on
//! GTK4/libadwaita with GStreamer.


/// Test and measuring hooks (environment variables) exist only in builds with the `testhooks`
/// feature; in a normal build they read as unset and their names aren't in the program.
#[cfg(feature = "testhooks")]
macro_rules! hook {
    ($n:expr) => {
        std::env::var($n)
    };
}
#[cfg(not(feature = "testhooks"))]
macro_rules! hook {
    ($n:expr) => {{
        let _ = &$n;
        Err::<String, std::env::VarError>(std::env::VarError::NotPresent)
    }};
}
#[cfg(feature = "testhooks")]
#[allow(unused_macros)]
macro_rules! hook_os {
    ($n:expr) => {
        std::env::var_os($n)
    };
}
#[cfg(not(feature = "testhooks"))]
#[allow(unused_macros)]
macro_rules! hook_os {
    ($n:expr) => {{
        let _ = &$n;
        None::<std::ffi::OsString>
    }};
}

mod app;
mod data;
mod events;
mod haptic;
mod i18n;
mod intact;
mod media;
mod picsize;
mod player;
mod rt;
mod saved;
mod theme;
mod ui;


use adw::prelude::*;
use gtk::{gio, glib};

pub const APP_ID: &str = "com.vknxworks.ReelCtrl";

/// REELCTRL_TEST=1: a separate instance for testing, with its own app id, keyring items and MPRIS
/// name (point HOME and the XDG folders at a temporary folder too). It never talks to the ReelCtrl
/// you use.
pub fn test_mode() -> bool {
    if !cfg!(feature = "testhooks") {
        return false;
    }
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| hook!("REELCTRL_TEST").map(|v| !v.is_empty() && v != "0").unwrap_or(false))
}

pub fn app_id() -> &'static str {
    if test_mode() { "com.vknxworks.ReelCtrl.Test" } else { APP_ID }
}

/// More on stderr with REELCTRL_DEBUG=1.
pub fn debug_on() -> bool {
    if !cfg!(feature = "testhooks") {
        return false;
    }
    static D: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *D.get_or_init(|| hook_os!("REELCTRL_DEBUG").is_some())
}

const HELP: &str = "Usage: reelctrl [FILE|ADDRESS...] [options]

  FILE|ADDRESS     play videos, music or playlists (M3U, PLS): files, http(s), HLS, DASH,
                   RTSP, RTMP, and network places such as smb:// or sftp://
  --videos         open the Videos tab
  --audio          open the Audio tab
  --browse         open the Browse tab
  --playlists      open the Playlists tab
  --stream [URL]   open \"Open a network stream\" (with URL filled in)
  --now-playing    open Now playing
  --history        open History
";

fn main() -> glib::ExitCode {
    // The main thread owns the main context from here on: a thread that is ready before run() starts would take it otherwise, and the app wouldn't open.
    let context = gtk::glib::MainContext::default();
    let _main = context.acquire();
    // No core dumps: they would hold the lock key and whatever is on screen.
    data::guard::harden_process();
    let _ = rt::rt();
    // How the lock's file is, before anything is written.
    data::lock::init();
    // "Forgot PIN?": what it started is finished before anything shows.
    data::reset::finish();
    gio::resources_register_include!("reelctrl.gresource").expect("bundled resources");
    let app = adw::Application::builder().application_id(app_id()).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE | gio::ApplicationFlags::HANDLES_OPEN).build();
    app.connect_startup(|app| {
        app::set(app);
        events::init();
        player::brightness::recover();
        // The app lock's state in the keyring and in the app's files are brought in line, off the
        // start path (it asks the keyring). A lock taken off by deleting a file comes back on.
        rt::spawn_local(async {
            ui::lock::settled(rt::run(data::lock::reconcile()).await);
        });
        // The phone locks its screen or goes to sleep: ReelCtrl locks with it, unless it is playing.
        data::guard::on_screen_lock(|| {
            if data::lock::enabled() && !player::active().is_some_and(|p| p.is_playing()) {
                if let Some(w) = ui::window::Window::current() {
                    w.show_lock();
                }
            }
        });
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::IconTheme::for_display(&display).add_resource_path("/com/vknxworks/ReelCtrl/icons");
        }
        let s = data::settings::load();
        // For checking screens on a device: REELCTRL_THEME=light|dark|black overrides the setting.
        let theme = hook!("REELCTRL_THEME").unwrap_or(s.theme.clone());
        // Test hook: REELCTRL_TEST_FONT / CTRL_FONT_SCALE=1.25 scales every text like the phone's text size setting.
        #[cfg(feature = "testhooks")]
        ui::soak::font("REELCTRL_TEST_FONT");
        theme::init("/com/vknxworks/ReelCtrl", &theme, s.wallpaper_colour, s.reduce_transparency);
        let quit = gio::SimpleAction::new("quit", None);
        quit.connect_activate(|_, _| {
            if let Some(p) = player::active() {
                p.stop();
            }
            if let Some(a) = app::get() {
                a.quit();
            }
        });
        app.add_action(&quit);
        app.set_accels_for_action("app.quit", &["<Ctrl>q"]);
    });
    app.connect_shutdown(|_| {
        if let Some(p) = player::active() {
            p.stop();
        }
        player::brightness::restore();
    });
    app.connect_open(|app, files, _| {
        let uris: Vec<String> = files.iter().map(|f| f.uri().to_string()).collect();
        activate(app, vec![ui::window::Pending::Open(uris)]);
    });
    app.connect_command_line(|app, cl| {
        let args: Vec<String> = cl.arguments().iter().skip(1).map(|a| a.to_string_lossy().to_string()).collect();
        let mut pending = vec![];
        let mut opens: Vec<String> = vec![];
        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--help" | "-h" => {
                    cl.print_literal(HELP);
                    return glib::ExitCode::SUCCESS;
                }
                "--videos" => pending.push(ui::window::Pending::Tab("videos")),
                "--audio" => pending.push(ui::window::Pending::Tab("audio")),
                "--browse" => pending.push(ui::window::Pending::Tab("browse")),
                "--playlists" => pending.push(ui::window::Pending::Tab("playlists")),
                "--now-playing" => pending.push(ui::window::Pending::NowPlaying),
                "--history" => pending.push(ui::window::Pending::History),
                "--stream" => {
                    let url = args.get(i + 1).filter(|a| !a.starts_with("--")).cloned();
                    if url.is_some() {
                        i += 1;
                    }
                    pending.push(ui::window::Pending::Stream(url));
                }
                a if a.starts_with("--") => {}
                a => {
                    // Addresses stay as they are; file names become file:// addresses.
                    if a.contains("://") {
                        opens.push(a.to_string());
                    } else {
                        opens.push(cl.create_file_for_arg(a).uri().to_string());
                    }
                }
            }
            i += 1;
        }
        if !opens.is_empty() {
            pending.push(ui::window::Pending::Open(opens));
        }
        activate(app, pending);
        glib::ExitCode::SUCCESS
    });
    let args: Vec<String> = std::env::args().collect();
    app.run_with_args(&args)
}

fn activate(app: &adw::Application, pending: Vec<ui::window::Pending>) {
    if let Some(w) = ui::window::Window::current() {
        w.present();
        for p in pending {
            w.open(p);
        }
        return;
    }
    let w = ui::window::Window::new(app);
    for p in pending {
        w.queue(p);
    }
    // Stays alive while the window is hidden and music plays; quits when nothing keeps it.
    std::mem::forget(app.hold());
    w.start();
    w.present();
    let a = app.clone();
    glib::timeout_add_seconds_local(10, move || {
        let visible = ui::window::Window::current().is_some_and(|w| w.widget().is_visible());
        if !visible && !player::is_running() {
            a.quit();
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}

