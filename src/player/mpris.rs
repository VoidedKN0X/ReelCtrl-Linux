// SPDX-License-Identifier: GPL-3.0-only
//! MPRIS 2 on the session bus (org.mpris.MediaPlayer2.reelctrl): Phosh shows what plays on its
//! lock screen and in quick settings with play/pause, previous and next, and Bluetooth headsets'
//! buttons reach it through the same interface. Only there while something is loaded. A test
//! instance (REELCTRL_TEST=1) uses its own name.

use std::cell::RefCell;

use gtk::gio;
use gtk::glib;
use gtk::glib::prelude::*;
use gtk::prelude::TextureExt;

use super::{Player, Repeat};

const PATH: &str = "/org/mpris/MediaPlayer2";
fn name() -> &'static str {
    if crate::test_mode() { "org.mpris.MediaPlayer2.reelctrl.test" } else { "org.mpris.MediaPlayer2.reelctrl" }
}

const XML: &str = r#"<node>
 <interface name="org.mpris.MediaPlayer2">
  <method name="Raise"/>
  <method name="Quit"/>
  <property name="CanQuit" type="b" access="read"/>
  <property name="CanRaise" type="b" access="read"/>
  <property name="HasTrackList" type="b" access="read"/>
  <property name="Identity" type="s" access="read"/>
  <property name="DesktopEntry" type="s" access="read"/>
  <property name="SupportedUriSchemes" type="as" access="read"/>
  <property name="SupportedMimeTypes" type="as" access="read"/>
 </interface>
 <interface name="org.mpris.MediaPlayer2.Player">
  <method name="Next"/>
  <method name="Previous"/>
  <method name="Pause"/>
  <method name="PlayPause"/>
  <method name="Stop"/>
  <method name="Play"/>
  <method name="Seek"><arg direction="in" name="Offset" type="x"/></method>
  <method name="SetPosition"><arg direction="in" name="TrackId" type="o"/><arg direction="in" name="Position" type="x"/></method>
  <method name="OpenUri"><arg direction="in" name="Uri" type="s"/></method>
  <signal name="Seeked"><arg name="Position" type="x"/></signal>
  <property name="PlaybackStatus" type="s" access="read"/>
  <property name="LoopStatus" type="s" access="readwrite"/>
  <property name="Rate" type="d" access="readwrite"/>
  <property name="Shuffle" type="b" access="readwrite"/>
  <property name="Metadata" type="a{sv}" access="read"/>
  <property name="Volume" type="d" access="readwrite"/>
  <property name="Position" type="x" access="read"/>
  <property name="MinimumRate" type="d" access="read"/>
  <property name="MaximumRate" type="d" access="read"/>
  <property name="CanGoNext" type="b" access="read"/>
  <property name="CanGoPrevious" type="b" access="read"/>
  <property name="CanPlay" type="b" access="read"/>
  <property name="CanPause" type="b" access="read"/>
  <property name="CanSeek" type="b" access="read"/>
  <property name="CanControl" type="b" access="read"/>
 </interface>
</node>"#;

#[derive(Default)]
struct Bus {
    owner: Option<gio::OwnerId>,
    conn: Option<gio::DBusConnection>,
    regs: Vec<gio::RegistrationId>,
    /// What was last announced: status, track, shuffle, loop, volume, rate.
    last: Option<(String, u64, bool, String, i32, i32)>,
    /// A video's thumbnail saved for the lock screen (item key → file URI).
    art: Option<(u64, String)>,
}

/// What MPRIS needs to know, from the player (or nothing loaded).
#[derive(Default)]
struct State {
    has_media: bool,
    playing: bool,
    key: u64,
    uri: String,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    art: Option<String>,
    video: bool,
    mtime: i64,
    duration_ms: i64,
    position_ms: i64,
    shuffle: bool,
    repeat: Repeat,
    volume: i32,
    muted: bool,
    rate: f64,
    can_next: bool,
}

/// Whether the phone's own shell may read this cover: never one the app itself wouldn't open. (Asked at every change of the
/// player, so the last answer is kept.)
fn for_the_shell(art: &std::path::Path) -> bool {
    thread_local! {
        static LAST: RefCell<Option<(std::path::PathBuf, bool)>> = const { RefCell::new(None) };
    }
    LAST.with(|l| {
        let mut l = l.borrow_mut();
        match &*l {
            Some((p, ok)) if p == art => *ok,
            _ => {
                let ok = crate::picsize::file_opens(art, crate::picsize::SENT);
                *l = Some((art.to_path_buf(), ok));
                ok
            }
        }
    })
}

fn state_of(p: Option<&Player>) -> State {
    let Some(p) = p.filter(|p| !p.finished.get()) else { return State::default() };
    let Some(item) = p.current() else { return State::default() };
    let st = p.state();
    let e = p.engine();
    State {
        has_media: true,
        playing: st.play_when_ready && !st.ended,
        key: item.key,
        uri: item.uri.clone(),
        title: item.title.clone(),
        artist: item.artist.clone(),
        album: item.album.clone(),
        art: item.art.as_ref().filter(|a| for_the_shell(a)).and_then(|a| glib::filename_to_uri(a, None).ok()).map(|u| u.to_string()),
        video: item.video,
        mtime: item.mtime,
        duration_ms: if st.duration_ms > 0 { st.duration_ms } else { item.duration_ms },
        position_ms: st.position_ms,
        shuffle: p.shuffled(),
        repeat: p.repeat(),
        volume: e.volume(),
        muted: e.muted(),
        rate: p.speed.get(),
        can_next: p.has_next(),
    }
}

fn current() -> State {
    state_of(super::active().as_deref())
}

thread_local! {
    static BUS: RefCell<Bus> = RefCell::new(Bus::default());
}

fn status(s: &State) -> &'static str {
    if !s.has_media {
        "Stopped"
    } else if s.playing {
        "Playing"
    } else {
        "Paused"
    }
}

fn loop_status(r: Repeat) -> &'static str {
    match r {
        Repeat::Off => "None",
        Repeat::All => "Playlist",
        Repeat::One => "Track",
    }
}

fn track_path(key: u64) -> glib::variant::ObjectPath {
    let p = if key == 0 { "/org/mpris/MediaPlayer2/TrackList/NoTrack".to_string() } else { format!("/com/vknxworks/ReelCtrl/track/t{key}") };
    glib::variant::ObjectPath::try_from(p).unwrap_or_else(|_| glib::variant::ObjectPath::try_from("/org/mpris/MediaPlayer2/TrackList/NoTrack".to_string()).unwrap())
}

fn metadata(s: &State) -> glib::Variant {
    let d = glib::VariantDict::new(None);
    if s.has_media {
        d.insert_value("mpris:trackid", &track_path(s.key).to_variant());
        d.insert_value("mpris:length", &(s.duration_ms * 1000).to_variant());
        d.insert_value("xesam:title", &s.title.to_variant());
        // (Every program of the phone can read this: no address with a password in it.)
        if crate::media::shown_address(&s.uri) == s.uri {
            d.insert_value("xesam:url", &s.uri.to_variant());
        }
        if let Some(a) = &s.artist {
            d.insert_value("xesam:artist", &vec![a.clone()].to_variant());
        }
        if let Some(a) = &s.album {
            d.insert_value("xesam:album", &a.to_variant());
        }
        let art = s.art.clone().or_else(|| BUS.with(|b| b.borrow().art.as_ref().filter(|(k, _)| *k == s.key).map(|(_, u)| u.clone())));
        if let Some(u) = art.filter(|u| !u.is_empty()) {
            d.insert_value("mpris:artUrl", &u.to_variant());
        }
    }
    d.end()
}

fn property(iface: &str, name: &str) -> glib::Variant {
    let s = current();
    match (iface, name) {
        (_, "CanQuit") => false.to_variant(),
        (_, "CanRaise") => true.to_variant(),
        (_, "HasTrackList") => false.to_variant(),
        (_, "Identity") => "ReelCtrl".to_variant(),
        (_, "DesktopEntry") => "com.vknxworks.ReelCtrl".to_variant(),
        (_, "SupportedUriSchemes") => vec!["file", "http", "https", "rtsp", "rtmp", "smb", "sftp", "ftp", "dav", "davs", "nfs"].to_variant(),
        (_, "SupportedMimeTypes") => crate::media::mime::VIDEO_TYPES.iter().chain(crate::media::mime::AUDIO_TYPES.iter()).map(|s| s.to_string()).collect::<Vec<_>>().to_variant(),
        (_, "PlaybackStatus") => status(&s).to_variant(),
        (_, "LoopStatus") => loop_status(s.repeat).to_variant(),
        (_, "Rate") => s.rate.to_variant(),
        (_, "MinimumRate") => 0.25f64.to_variant(),
        (_, "MaximumRate") => 4.0f64.to_variant(),
        (_, "Shuffle") => s.shuffle.to_variant(),
        (_, "Metadata") => metadata(&s),
        (_, "Volume") => (if s.muted { 0.0 } else { s.volume as f64 / 100.0 }).to_variant(),
        (_, "Position") => (s.position_ms * 1000).to_variant(),
        (_, "CanGoNext") => s.can_next.to_variant(),
        (_, "CanGoPrevious") | (_, "CanPlay") | (_, "CanPause") | (_, "CanSeek") | (_, "CanControl") => s.has_media.to_variant(),
        _ => false.to_variant(),
    }
}

fn method(name: &str, params: &glib::Variant) {
    if name == "Raise" {
        if let Some(w) = crate::ui::window::Window::current() {
            w.present();
            if super::active().is_some_and(|p| !p.shows_video()) {
                super::open_now_playing(&w);
            }
        }
        return;
    }
    if name == "OpenUri" {
        if let Some((u,)) = params.get::<(String,)>() {
            super::open_uris(vec![u]);
        }
        return;
    }
    let Some(p) = super::active() else { return };
    match name {
        "Next" => p.next(),
        "Previous" => p.previous(),
        "Pause" => p.set_playing(false),
        "Play" => p.set_playing(true),
        "PlayPause" => p.toggle(),
        "Stop" => p.stop(),
        "Seek" => {
            if let Some((off,)) = params.get::<(i64,)>() {
                p.seek_by(off / 1000);
            }
        }
        "SetPosition" => {
            if let Some((_, pos)) = params.get::<(glib::variant::ObjectPath, i64)>() {
                p.seek_to(pos / 1000);
            }
        }
        _ => {}
    }
}

fn set(name: &str, value: &glib::Variant) -> bool {
    let Some(p) = super::active() else { return true };
    match name {
        "LoopStatus" => {
            let r = match value.str() {
                Some("Track") => Repeat::One,
                Some("Playlist") => Repeat::All,
                _ => Repeat::Off,
            };
            p.set_repeat(r);
        }
        "Shuffle" => p.set_shuffle(value.get::<bool>().unwrap_or(false)),
        "Volume" => {
            let v = value.get::<f64>().unwrap_or(1.0);
            p.engine().set_volume((v * 100.0).round() as i32);
            p.changed();
        }
        "Rate" => p.set_speed(value.get::<f64>().unwrap_or(1.0)),
        _ => {}
    }
    true
}

fn register(conn: &gio::DBusConnection) {
    let Ok(node) = gio::DBusNodeInfo::for_xml(XML) else { return };
    let mut regs = vec![];
    for iface in ["org.mpris.MediaPlayer2", "org.mpris.MediaPlayer2.Player"] {
        let Some(info) = node.lookup_interface(iface) else { continue };
        let r = conn
            .register_object(PATH, &info)
            .method_call(|_, _, _, _, method_name, params, inv| {
                // Answer first: a method may close windows or stop the bus name.
                inv.return_value(None);
                let (m, p) = (method_name.to_string(), params.clone());
                glib::idle_add_local_once(move || method(&m, &p));
            })
            .property(|_, _, _, iface, name| property(iface, name))
            .set_property(|_, _, _, _, name, value| {
                let (n, v) = (name.to_string(), value.clone());
                glib::idle_add_local_once(move || {
                    set(&n, &v);
                });
                true
            })
            .build();
        if let Ok(id) = r {
            regs.push(id);
        }
    }
    BUS.with(|b| {
        let mut b = b.borrow_mut();
        b.conn = Some(conn.clone());
        b.regs = regs;
        b.last = None;
    });
}

/// Puts the player on the bus (when music starts).
pub fn start() {
    if BUS.with(|b| b.borrow().owner.is_some()) {
        return;
    }
    let id = gio::bus_own_name(
        gio::BusType::Session,
        name(),
        gio::BusNameOwnerFlags::NONE,
        |conn, _| register(&conn),
        |_, _| announce(),
        |_, _| {},
    );
    BUS.with(|b| b.borrow_mut().owner = Some(id));
}

/// Takes the player off the bus (music stopped).
pub fn stop() {
    let (owner, conn, regs) = BUS.with(|b| {
        let mut b = b.borrow_mut();
        b.last = None;
        b.art = None;
        (b.owner.take(), b.conn.take(), std::mem::take(&mut b.regs))
    });
    if let Some(c) = conn {
        for r in regs {
            let _ = c.unregister_object(r);
        }
    }
    if let Some(o) = owner {
        gio::bus_unown_name(o);
    }
}

/// Saves a video's thumbnail as a file for the lock screen (MPRIS wants a file:// address).
fn video_art(s: &State) {
    let Some(path) = glib::filename_from_uri(&s.uri).ok().map(|(p, _)| p) else { return };
    let (key, mtime) = (s.key, s.mtime);
    BUS.with(|b| b.borrow_mut().art = Some((key, String::new())));
    crate::media::thumbs::request(&crate::media::thumbs::Source::video(&path, mtime), 256, Default::default(), move |tex| {
        let dir = crate::data::paths::cache_dir().join("mpris");
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let _ = std::fs::remove_file(e.path());
            }
        }
        let file = dir.join(format!("{key}.png"));
        if tex.save_to_png(&file).is_err() {
            return;
        }
        let uri = glib::filename_to_uri(&file, None).map(|u| u.to_string()).unwrap_or_default();
        BUS.with(|b| {
            let mut b = b.borrow_mut();
            b.art = Some((key, uri));
            b.last = None;
        });
        announce();
    });
}

fn announce() {
    let p = super::active();
    if let Some(p) = p {
        update(&p);
    }
}

/// Announces what changed (PropertiesChanged).
pub fn update(p: &Player) {
    let Some(conn) = BUS.with(|b| b.borrow().conn.clone()) else { return };
    let s = state_of(Some(p));
    if s.has_media && s.video && s.art.is_none() {
        let have = BUS.with(|b| b.borrow().art.as_ref().is_some_and(|(k, _)| *k == s.key));
        if !have {
            video_art(&s);
        }
    }
    let now = (status(&s).to_string(), s.key, s.shuffle, loop_status(s.repeat).to_string(), if s.muted { 0 } else { s.volume }, (s.rate * 100.0) as i32);
    let last = BUS.with(|b| b.borrow().last.clone());
    if last.as_ref() == Some(&now) {
        return;
    }
    let changed = glib::VariantDict::new(None);
    let l = last.unwrap_or_default();
    if l.0 != now.0 {
        changed.insert_value("PlaybackStatus", &now.0.to_variant());
    }
    if l.1 != now.1 || l.0 != now.0 {
        changed.insert_value("Metadata", &metadata(&s));
        changed.insert_value("CanGoNext", &s.can_next.to_variant());
        changed.insert_value("CanGoPrevious", &s.has_media.to_variant());
    }
    if l.2 != now.2 {
        changed.insert_value("Shuffle", &now.2.to_variant());
    }
    if l.3 != now.3 {
        changed.insert_value("LoopStatus", &now.3.to_variant());
    }
    if l.4 != now.4 {
        changed.insert_value("Volume", &(now.4 as f64 / 100.0).to_variant());
    }
    if l.5 != now.5 {
        changed.insert_value("Rate", &s.rate.to_variant());
    }
    BUS.with(|b| b.borrow_mut().last = Some(now));
    let args = ("org.mpris.MediaPlayer2.Player", changed.end(), Vec::<String>::new()).to_variant();
    let _ = conn.emit_signal(None, PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged", Some(&args));
}

/// Tells MPRIS clients the position jumped.
pub fn seeked(ms: i64) {
    let Some(conn) = BUS.with(|b| b.borrow().conn.clone()) else { return };
    let _ = conn.emit_signal(None, PATH, "org.mpris.MediaPlayer2.Player", "Seeked", Some(&((ms * 1000),).to_variant()));
}
