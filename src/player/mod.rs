// SPDX-License-Identifier: GPL-3.0-only
//! What plays: one player for videos and music, with a queue, shuffle and repeat, positions to
//! resume from, a sleep timer, A-B repeat, the equalizer and delays. Videos show full screen
//! (screen.rs); music (and videos played as audio) carries on in the background with the mini
//! player, the Now playing screen and the media controls on Phosh's lock screen (MPRIS).
//!
//! The engine (engine.rs) is JellyCtrl's: its own thread for state changes and seeks, hardware
//! decoding with a software fallback, a deep buffer for streams. The watchdog here makes sure a
//! stuck pipeline never leaves an endless spinner: it starts the item again where it was with a
//! fresh engine (in software when the hardware decoder was the one stuck), then gives up with a
//! message and "Try again".

mod ass;
mod bar;
pub mod brightness;
pub mod diag;
pub mod engine;
mod hand;
mod hwgate;
pub mod mpris;
mod nowplaying;
mod place;
pub mod screen;
mod sheets;
pub mod view;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use gtk::glib;
use gtk::prelude::*;

use crate::data::{playlists, resume, settings};
use crate::events::{self, Event};
use crate::i18n::{f, t};
use crate::media::library::{self, Media};
use crate::media::mime::{self, Kind};
use crate::ui::window::Window;
use engine::{Engine, EngineState, LoadRequest, SubSelection};

pub use nowplaying::{mini_player, open_now_playing, open_queue};
pub use sheets::{equalizer_page, info_sheet, preset_name as sheets_preset_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

static KEYS: AtomicU64 = AtomicU64::new(1);

/// One thing in the queue: a file or a stream.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Unique in the queue (the same file can be in it twice).
    pub key: u64,
    pub uri: String,
    pub title: String,
    /// A stream's own name once it says so (a radio station): what the lists remember it by.
    pub stream_name: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub art: Option<PathBuf>,
    /// A video (else music); for streams a guess until it plays.
    pub video: bool,
    pub duration_ms: i64,
    /// The file's date (thumbnails).
    pub mtime: i64,
}

impl Item {
    pub fn from_media(m: &Media) -> Item {
        Item { key: KEYS.fetch_add(1, Ordering::SeqCst), uri: m.uri.clone(), title: m.title(), stream_name: None, artist: m.artist().or(m.meta.album_artist.clone()), album: m.meta.album.clone(), art: m.meta.art.clone(), video: m.kind == Kind::Video, duration_ms: m.meta.duration_ms, mtime: m.mtime }
    }

    /// Any address: from the library when it's there, else what its name says (a stream that
    /// doesn't say counts as a video until it plays).
    pub fn from_uri(uri: &str) -> Item {
        if let Some(m) = library::by_uri(uri) {
            return Item::from_media(&m);
        }
        let name = uri.split(['?', '#']).next().unwrap_or(uri);
        let video = !matches!(mime::of_name(name), Some((_, Kind::Audio)));
        let mtime = gtk::glib::filename_from_uri(uri).ok().and_then(|(p, _)| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
        Item { key: KEYS.fetch_add(1, Ordering::SeqCst), uri: uri.to_string(), title: crate::media::title_from_uri(uri), stream_name: None, artist: None, album: None, art: None, video, duration_ms: 0, mtime }
    }

    pub fn from_entry(e: &playlists::Entry) -> Item {
        let mut i = Item::from_uri(&e.uri);
        if library::by_uri(&e.uri).is_none() {
            if !e.title.is_empty() {
                i.title = e.title.clone();
            }
            i.artist = e.artist.clone();
            i.duration_ms = e.duration_ms;
        }
        i
    }

    pub fn to_entry(&self) -> playlists::Entry {
        let (title, artist) = self.kept_as();
        playlists::Entry { uri: self.uri.clone(), title, artist, duration_ms: self.duration_ms }
    }

    /// Title and artist for the history and playlists: a radio station by its name, not by the song
    /// it happened to play.
    pub fn kept_as(&self) -> (String, Option<String>) {
        match &self.stream_name {
            Some(n) => (n.clone(), None),
            None => (self.title.clone(), self.artist.clone()),
        }
    }

    pub fn path(&self) -> Option<PathBuf> {
        glib::filename_from_uri(&self.uri).ok().map(|(p, _)| p)
    }

    pub fn is_stream(&self) -> bool {
        !self.uri.starts_with("file:")
    }
}

/// How to start.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Some(0): from the start; None: where you left off (when that's on).
    pub start_ms: Option<i64>,
    /// A video plays as audio only.
    pub audio_only: bool,
    pub shuffle: bool,
}

/// A notice over the picture, and the position "Start over" goes back to.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    pub start_over: bool,
}

/// A screen's listener: emptied when its screen closes (events::while_shown), so the player, which
/// outlives screens, doesn't keep every screen that ever followed it.
type Listener = (glib::WeakRef<gtk::Widget>, Rc<RefCell<Option<Rc<dyn Fn()>>>>);

pub struct Player {
    engine: RefCell<Rc<Engine>>,
    queue: RefCell<Vec<Item>>,
    /// The order before shuffling, to go back to.
    original: RefCell<Option<Vec<Item>>>,
    index: Cell<usize>,
    repeat: Cell<Repeat>,
    pub audio_only: Cell<bool>,
    /// A-B repeat: loops between the two positions (ms) once both are set.
    pub ab: Cell<(Option<i64>, Option<i64>)>,
    pub sleep_at: Cell<Option<i64>>,
    pub sleep_at_end: Cell<bool>,
    pub sub_delay_ms: Cell<i64>,
    pub audio_delay_ms: Cell<i64>,
    /// The subtitle file loaded with this video (found next to it, or added), if any.
    pub sub_file: RefCell<Option<String>>,
    pub notice: RefCell<Option<Notice>>,
    pub error: RefCell<Option<String>>,
    pub speed: Cell<f64>,
    pub finished: Cell<bool>,
    /// The end of the current item was dealt with (it isn't again until something new loads).
    ended_handled: Cell<bool>,
    listeners: RefCell<Vec<Listener>>,
    inhibit: Cell<u32>,
    // Per item
    tracks_done: Cell<bool>,
    /// The audio track to pick again once a reload is ready.
    wanted_audio: Cell<Option<i32>>,
    speed_done: Cell<bool>,
    advances_seen: Cell<u64>,
    last_note: Cell<i64>,
    // The watchdog
    progress_at: Cell<i64>,
    progress_sig: Cell<(i64, i32)>,
    recoveries: Cell<u32>,
    kicked_at: Cell<i64>,
    software_only: Cell<bool>,
    /// The video the hardware decoder gave up on: only that one is decoded in software.
    software_for: RefCell<Option<String>>,
}

/// No progress for this long while it should play: the stream or the pipeline is stuck.
const STALL_MS: i64 = 20_000;
/// A state change or seek this long on the engine's thread doesn't come back.
const STUCK_MS: i64 = 12_000;
/// Asked to play, ready to, but standing still in PAUSED this long: push it to PLAYING.
const KICK_MS: i64 = 3_000;
/// Audio files this long or longer resume (audio books, podcasts).
const LONG_AUDIO_MS: i64 = 600_000;

thread_local! {
    static CURRENT: RefCell<Option<Rc<Player>>> = const { RefCell::new(None) };
}

fn now_ms() -> i64 {
    glib::monotonic_time() / 1000
}

/// The player, while something is loaded.
/// The window is there and the compositor draws it (not closed, not behind another app, screen on).
fn on_screen() -> bool {
    use gtk::gdk::prelude::ToplevelExt;
    let Some(w) = crate::ui::window::Window::current() else { return false };
    let w = w.widget();
    w.is_mapped() && !w.surface().and_then(|s| s.downcast::<gtk::gdk::Toplevel>().ok()).is_some_and(|t| t.state().contains(gtk::gdk::ToplevelState::SUSPENDED))
}

pub fn active() -> Option<Rc<Player>> {
    CURRENT.try_with(|c| c.borrow().clone()).ok().flatten()
}

/// Something is loaded (keeps ReelCtrl running with the window closed while it's music).
pub fn is_running() -> bool {
    active().is_some()
}

fn toast(text: &str) {
    if let Some(w) = Window::current() {
        w.toast(text);
    }
}

// ---------------------------------------------------------------- the interface for the screens

/// Plays `items` from `index`.
pub fn play(items: Vec<Item>, index: usize, opts: Options) {
    if items.is_empty() {
        return;
    }
    let p = match active() {
        Some(p) => p,
        None => match Player::new() {
            Some(p) => p,
            None => return,
        },
    };
    let index = index.min(items.len() - 1);
    p.audio_only.set(opts.audio_only);
    if opts.shuffle {
        use rand::seq::SliceRandom;
        let mut rest = items.clone();
        let first = rest.remove(index);
        rest.shuffle(&mut rand::thread_rng());
        let mut q = vec![first];
        q.extend(rest);
        p.original.replace(Some(items));
        p.queue.replace(q);
        p.load_index(0, opts.start_ms, true);
    } else {
        p.original.replace(None);
        p.queue.replace(items);
        p.load_index(index, opts.start_ms, true);
    }
}

/// Plays library files from `index`.
pub fn play_media(list: &[Media], index: usize, opts: Options) {
    play(list.iter().map(Item::from_media).collect(), index, opts);
}

/// Opens addresses another app or the file chooser handed over: playlists are read, the rest play
/// in order.
pub fn open_uris(uris: Vec<String>) {
    let mut items = vec![];
    for u in uris {
        let name = u.split(['?', '#']).next().unwrap_or(&u).to_string();
        let remote = !u.starts_with("file:");
        // An .m3u8 on a server is an HLS stream (GStreamer plays it); other playlists are read.
        if mime::is_playlist(&name) && !(remote && name.to_ascii_lowercase().ends_with(".m3u8")) {
            let file = gtk::gio::File::for_uri(&u);
            if let Ok((bytes, _)) = file.load_contents(gtk::gio::Cancellable::NONE) {
                let text = String::from_utf8_lossy(&bytes);
                if !text.contains("#EXT-X-") {
                    let base = file.parent().map(|p| format!("{}/", p.uri().trim_end_matches('/')));
                    let (_, entries) = playlists::parse_playlist(&text, base.as_deref());
                    items.extend(entries.iter().map(Item::from_entry));
                    continue;
                }
            }
        }
        items.push(Item::from_uri(&u));
    }
    if items.is_empty() {
        toast(t("Nothing to play"));
        return;
    }
    let audio = !items[0].video;
    play(items, 0, Options::default());
    if audio {
        if let Some(w) = Window::current() {
            open_now_playing(&w);
        }
    }
}

/// Adds to the queue: right after the current item (`next`) or at the end; plays if nothing does.
pub fn enqueue(items: Vec<Item>, next: bool) {
    if items.is_empty() {
        return;
    }
    let n = items.len();
    match active() {
        Some(p) if !p.queue.borrow().is_empty() => {
            {
                let mut q = p.queue.borrow_mut();
                let at = if next { (p.index.get() + 1).min(q.len()) } else { q.len() };
                for (k, it) in items.iter().enumerate() {
                    q.insert(at + k, it.clone());
                }
            }
            if let Some(o) = p.original.borrow_mut().as_mut() {
                o.extend(items);
            }
            p.update_next();
            p.changed();
            toast(&if next { crate::i18n::p("Plays next", "{n} play next", n as i64) } else { crate::i18n::p("Added to the queue", "{n} added to the queue", n as i64) });
        }
        _ => play(items, 0, Options::default()),
    }
}

/// Runs `f` on every change of whichever player is loaded (a new queue may bring a new one),
/// while `owner` is alive.
pub fn follow(owner: &impl IsA<gtk::Widget>, f: Rc<dyn Fn()>) {
    let owner = owner.upcast_ref::<gtk::Widget>().clone();
    let watched: Rc<RefCell<Option<std::rc::Weak<Player>>>> = Rc::new(RefCell::new(None));
    let hook = {
        let (owner, watched, f) = (owner.clone(), watched.clone(), f.clone());
        move || {
            if let Some(p) = active() {
                let same = watched.borrow().as_ref().and_then(|w| w.upgrade()).is_some_and(|w| Rc::ptr_eq(&w, &p));
                if !same {
                    watched.replace(Some(Rc::downgrade(&p)));
                    let f2 = f.clone();
                    p.watch(&owner, move || f2());
                }
            }
            f();
        }
    };
    hook();
    events::on(Event::Playback, &owner, hook);
}

impl Player {
    fn new() -> Option<Rc<Player>> {
        let s = settings::load();
        let hw = s.hardware_decoding && hook!("REELCTRL_HW_DECODE").map(|v| v != "0").unwrap_or(true);
        let engine = match Engine::new(hw) {
            Ok(e) => e,
            Err(e) => {
                toast(&f("Playback error: {error}", &[("error", &e)]));
                return None;
            }
        };
        let p = Rc::new(Player {
            engine: RefCell::new(engine),
            queue: RefCell::new(vec![]),
            original: RefCell::new(None),
            index: Cell::new(0),
            repeat: Cell::new(Repeat::Off),
            audio_only: Cell::new(false),
            ab: Cell::new((None, None)),
            sleep_at: Cell::new(None),
            sleep_at_end: Cell::new(false),
            sub_delay_ms: Cell::new(0),
            audio_delay_ms: Cell::new(0),
            sub_file: RefCell::new(None),
            notice: RefCell::new(None),
            error: RefCell::new(None),
            speed: Cell::new(1.0),
            finished: Cell::new(false),
            ended_handled: Cell::new(false),
            listeners: RefCell::new(vec![]),
            inhibit: Cell::new(0),
            tracks_done: Cell::new(false),
            wanted_audio: Cell::new(None),
            speed_done: Cell::new(true),
            advances_seen: Cell::new(0),
            last_note: Cell::new(0),
            progress_at: Cell::new(now_ms()),
            progress_sig: Cell::new((0, 0)),
            recoveries: Cell::new(0),
            kicked_at: Cell::new(0),
            software_only: Cell::new(!hw),
            software_for: RefCell::new(None),
        });
        CURRENT.with(|c| c.replace(Some(p.clone())));
        p.wire_engine();
        p.test_hooks();
        let w = Rc::downgrade(&p);
        glib::timeout_add_local(std::time::Duration::from_millis(500), move || match w.upgrade() {
            Some(p) if !p.finished.get() => {
                p.watchdog();
                p.tick();
                glib::ControlFlow::Continue
            }
            _ => glib::ControlFlow::Break,
        });
        mpris::start();
        Some(p)
    }

    /// For checking on a device (test instance only): REELCTRL_TEST_SEEKS="8:60000" seeks to 60 s
    /// after 8 s; REELCTRL_TEST_HANG=20 hangs the engine's thread after 20 s (for the watchdog).
    fn test_hooks(self: &Rc<Self>) {
        if !crate::test_mode() {
            return;
        }
        for (secs, ms) in hook!("REELCTRL_TEST_SEEKS").unwrap_or_default().split(',').filter_map(|s| s.split_once(':')).filter_map(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<i64>().ok()?))) {
            let w = Rc::downgrade(self);
            glib::timeout_add_local_once(std::time::Duration::from_secs(secs), move || {
                if let Some(p) = w.upgrade() {
                    p.seek_to(ms);
                }
            });
        }
        // REELCTRL_TEST_DO="6:screenshot,8:speed=1.5,10:state": player actions at given seconds,
        // for checking features on a device without touching the screen.
        for (secs, action) in hook!("REELCTRL_TEST_DO").unwrap_or_default().split(',').filter_map(|s| s.split_once(':')).filter_map(|(a, b)| Some((a.parse::<u64>().ok()?, b.to_string()))) {
            glib::timeout_add_local_once(std::time::Duration::from_secs(secs), move || {
                if let Some(p) = active() {
                    p.test_action(&action);
                }
            });
        }
        if let Some(secs) = hook!("REELCTRL_TEST_HANG").ok().and_then(|v| v.parse::<u64>().ok()) {
            let w = Rc::downgrade(self);
            glib::timeout_add_local_once(std::time::Duration::from_secs(secs), move || {
                if let Some(p) = w.upgrade() {
                    eprintln!("reelctrl: test: engine hangs");
                    p.engine().test_hang();
                }
            });
        }
    }

    fn test_action(self: &Rc<Self>, action: &str) {
        let (name, value) = action.split_once('=').unwrap_or((action, ""));
        let num = || value.parse::<f64>().unwrap_or(0.0);
        let e = self.engine();
        match name {
            "screenshot" => eprintln!("reelctrl: test: screenshot {:?}", self.screenshot()),
            "speed" => self.set_speed(num()),
            "again" => e.test_again(),
            "audioonly" => self.set_audio_only(true),
            "video" => self.set_audio_only(false),
            "ab" => eprintln!("reelctrl: test: ab {:?}", self.ab_step()),
            "sleep" => self.set_sleep(Some(num() as u32), false),
            "sleepend" => self.set_sleep(None, true),
            "subdelay" => self.set_subtitle_delay(num() as i64),
            "audiodelay" => self.set_audio_delay(num() as i64),
            "audio" => self.select_audio(num() as i32),
            "sub" => self.select_subtitle(match value {
                "off" => SubSelection::Off,
                "ext" => SubSelection::External,
                v => SubSelection::Track(v.parse().unwrap_or(0)),
            }),
            "aspect" => screen::set_aspect(value),
            "seek" => self.seek_to(num() as i64),
            "next" => self.next(),
            "fail" => self.on_error("test".into()),
            "prev" => self.previous(),
            "pause" => self.set_playing(false),
            "play" => self.set_playing(true),
            "repeat" => self.set_repeat(match value {
                "all" => Repeat::All,
                "one" => Repeat::One,
                _ => Repeat::Off,
            }),
            "shuffle" => self.set_shuffle(value == "on"),
            "eq" => {
                if let Some((_, bands)) = settings::EQ_PRESETS.iter().find(|(n, _)| *n == value) {
                    settings::update(|s| {
                        s.eq_on = true;
                        s.eq_preset = value.to_string();
                        s.eq_bands = bands.to_vec();
                    });
                    self.apply_equalizer();
                }
            }
            "volume" => e.set_volume(num() as i32),
            "brightness" => eprintln!("reelctrl: test: brightness set={} now={:?}", brightness::set(num()), brightness::get()),
            "stop" => self.stop(),
            _ => {}
        }
        let st = self.state();
        eprintln!(
            "reelctrl: test: after {action}: item={}/{} {:?} pos={} dur={} playing={} speed={} audio={}/{} text={} sub={:?} chapters={} hw={} audio_only={} shows_video={} repeat={:?} shuffled={} volume={} ab={:?} sleep={:?} error={:?}",
            self.index() + 1,
            self.queue().len(),
            self.current().map(|i| i.title),
            st.position_ms,
            st.duration_ms,
            st.play_when_ready,
            st.speed,
            e.current_audio(),
            e.audio_tracks().len(),
            e.text_tracks().len(),
            e.subtitle(),
            self.chapters().len(),
            e.uses_hw_decoder(),
            self.audio_only.get(),
            self.shows_video(),
            self.repeat(),
            self.shuffled(),
            e.volume(),
            self.ab.get(),
            self.sleep_left_ms(),
            self.error.borrow(),
        );
    }

    pub fn engine(&self) -> Rc<Engine> {
        self.engine.borrow().clone()
    }

    pub fn state(&self) -> EngineState {
        self.engine().state()
    }

    /// Calls `f` after every change while `owner` is alive (and twice a second while playing).
    pub fn watch(&self, owner: &impl IsA<gtk::Widget>, f: impl Fn() + 'static) {
        let owner = owner.upcast_ref::<gtk::Widget>();
        let slot = crate::events::while_shown(owner, Rc::new(f) as Rc<dyn Fn()>);
        self.listeners.borrow_mut().push((owner.downgrade(), slot));
    }

    pub fn changed(&self) {
        let list: Vec<Rc<dyn Fn()>> = {
            let mut l = self.listeners.borrow_mut();
            l.retain(|(w, f)| w.upgrade().is_some() && f.borrow().is_some());
            l.iter().filter_map(|(_, f)| f.borrow().clone()).collect()
        };
        for f in list {
            f();
        }
        mpris::update(self);
    }

    fn wire_engine(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        let e = self.engine();
        e.set_on_change(move || {
            if let Some(p) = w.upgrade() {
                p.on_engine_change();
            }
        });
        let s = settings::load();
        e.set_subtitle_style(s.subtitle_size as f64 / 100.0, settings::subtitle_rgb(&s.subtitle_colour));
        e.set_equalizer(s.eq_on, &s.eq_bands, s.eq_preamp);
    }

    // ---------------------------------------------------------------- the queue

    pub fn queue(&self) -> Vec<Item> {
        self.queue.borrow().clone()
    }
    pub fn index(&self) -> usize {
        self.index.get()
    }
    pub fn current(&self) -> Option<Item> {
        self.queue.borrow().get(self.index.get()).cloned()
    }
    pub fn repeat(&self) -> Repeat {
        self.repeat.get()
    }
    pub fn shuffled(&self) -> bool {
        self.original.borrow().is_some()
    }
    /// The current item shows pictures (a video not played as audio).
    pub fn shows_video(&self) -> bool {
        self.current().is_some_and(|i| i.video) && !self.audio_only.get()
    }

    fn next_index(&self) -> Option<usize> {
        let (i, len) = (self.index.get(), self.queue.borrow().len());
        if len == 0 {
            return None;
        }
        match self.repeat.get() {
            Repeat::One => Some(i),
            _ if i + 1 < len => Some(i + 1),
            Repeat::All => Some(0),
            Repeat::Off => None,
        }
    }

    /// Where `item` starts: from `start` when given, else where it was left off (when that's on).
    fn resume_point(item: &Item) -> Option<i64> {
        let s = settings::load();
        let rec = resume::get(&item.uri)?;
        let ok = if item.video { s.resume_video } else { s.resume_audio && rec.duration_ms.max(item.duration_ms) >= LONG_AUDIO_MS };
        if ok { rec.resume_at() } else { None }
    }

    /// Whether this item's position is remembered.
    fn remembers(&self, item: &Item, duration_ms: i64) -> bool {
        let s = settings::load();
        if self.engine().is_live() {
            return false;
        }
        if item.video { s.resume_video } else { s.resume_audio && duration_ms.max(item.duration_ms) >= LONG_AUDIO_MS }
    }

    /// Notes where the current item is (positions and history).
    fn note(&self) {
        let Some(item) = self.current() else { return };
        let st = self.state();
        if st.duration_ms <= 0 && st.position_ms <= 0 {
            return;
        }
        let remember = self.remembers(&item, st.duration_ms);
        resume::note(&item.uri, &item.kept_as().0, item.kept_as().1, item.video, st.position_ms, st.duration_ms, remember, settings::load().history);
        self.last_note.set(now_ms());
    }

    /// Subtitle files next to a video: same name, any language suffix (film.srt, film.en.srt).
    pub fn subtitle_files(item: &Item) -> Vec<PathBuf> {
        let Some(path) = item.path() else { return vec![] };
        let (Some(dir), Some(stem)) = (path.parent(), path.file_stem().map(|s| s.to_string_lossy().to_lowercase())) else { return vec![] };
        let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
        let mut v: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                mime::is_subtitle(&n) && !n.ends_with(".txt") && (n.starts_with(&format!("{stem}.")))
            })
            .collect();
        v.sort();
        v
    }

    /// The subtitle file to load with `item`: the preferred language first.
    fn auto_subtitle(item: &Item) -> Option<String> {
        let s = settings::load();
        if !s.subtitles_autoload || !item.video {
            return None;
        }
        let files = Self::subtitle_files(item);
        let lang = s.subtitle_language.to_lowercase();
        let pick = files.iter().find(|p| !lang.is_empty() && p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&format!(".{lang}.")))).or(files.first())?;
        glib::filename_to_uri(pick, None).ok().map(|u| u.to_string())
    }

    /// Loads the queue's item at `index`.
    fn load_index(self: &Rc<Self>, index: usize, start: Option<i64>, play: bool) {
        if self.current().is_some() && !self.finished.get() && self.error.borrow().is_none() {
            self.note();
        }
        let Some(item) = self.queue.borrow().get(index).cloned() else { return };
        self.index.set(index);
        self.ended_handled.set(false);
        self.error.replace(None);
        self.notice.replace(None);
        self.ab.set((None, None));
        self.sub_delay_ms.set(0);
        self.audio_delay_ms.set(0);
        self.tracks_done.set(false);
        self.wanted_audio.set(None);
        self.speed_done.set((self.speed.get() - 1.0).abs() < 0.001);
        self.recoveries.set(0);
        self.progress_at.set(now_ms());
        let start_ms = match start {
            Some(ms) => ms,
            None => match Self::resume_point(&item) {
                Some(ms) => {
                    if item.video {
                        self.notice.replace(Some(Notice { text: f("Resumed at {time}", &[("time", &crate::ui::util::duration(ms))]), start_over: true }));
                    }
                    ms
                }
                None => 0,
            },
        };
        let sub = Self::auto_subtitle(&item);
        self.sub_file.replace(sub.clone());
        if self.software_for.borrow().as_ref().is_some_and(|u| *u != item.uri) {
            self.software_for.replace(None);
            self.software_only.set(false);
            diag::log("decoder", "another video: hardware again");
            self.replace_engine();
        }
        let e = self.engine();
        e.set_subtitle_delay(0);
        e.set_audio_delay(0);
        e.load(LoadRequest {
            uri: item.uri.clone(),
            start_ms,
            subtitle: if sub.is_some() { SubSelection::External } else { SubSelection::Off },
            suburi: sub,
            audio_track: None,
            video: item.video && !self.audio_only.get(),
            paused: !play,
        });
        self.advances_seen.set(e.state().advances);
        self.update_next();
        if settings::load().history {
            resume::note(&item.uri, &item.kept_as().0, item.kept_as().1, item.video, start_ms, item.duration_ms, false, true);
        }
        self.screens();
        self.keep_awake();
        events::emit(Event::Playback);
        self.changed();
    }

    /// The video screen shows while a video plays with pictures.
    fn screens(self: &Rc<Self>) {
        if self.shows_video() {
            screen::show(self);
        } else {
            screen::hide();
        }
    }

    /// The next song goes in just before this one ends (no gap), when both are music.
    fn update_next(&self) {
        let cur = self.current();
        let next = self.next_index().and_then(|i| self.queue.borrow().get(i).cloned());
        let gapless = match (&cur, &next) {
            (Some(c), Some(n)) => !c.video && !n.video && self.repeat.get() != Repeat::One && self.ab.get() == (None, None) && Self::resume_point(n).is_none() && !self.sleep_at_end.get(),
            _ => false,
        };
        self.engine().set_next(if gapless { next.map(|n| n.uri) } else { None });
    }

    pub fn skip_to(self: &Rc<Self>, index: usize) {
        self.load_index(index, None, true);
    }

    pub fn next(self: &Rc<Self>) {
        let len = self.queue.borrow().len();
        let i = self.index.get();
        if i + 1 < len {
            self.load_index(i + 1, None, true);
        } else if self.repeat.get() != Repeat::Off && len > 0 {
            self.load_index(0, None, true);
        }
    }

    pub fn has_next(&self) -> bool {
        self.index.get() + 1 < self.queue.borrow().len() || (self.repeat.get() == Repeat::All && !self.queue.borrow().is_empty())
    }

    pub fn previous(self: &Rc<Self>) {
        if self.state().position_ms > 3000 {
            self.seek_to(0);
            return;
        }
        let i = self.index.get();
        let len = self.queue.borrow().len();
        if i > 0 {
            self.load_index(i - 1, Some(0), true);
        } else if self.repeat.get() == Repeat::All && len > 0 {
            self.load_index(len - 1, Some(0), true);
        } else {
            self.seek_to(0);
        }
    }

    /// Removes the queue's item at `index` (not the one playing).
    pub fn remove_at(&self, index: usize) {
        {
            let mut q = self.queue.borrow_mut();
            if index >= q.len() || index == self.index.get() {
                return;
            }
            let e = q.remove(index);
            if index < self.index.get() {
                self.index.set(self.index.get() - 1);
            }
            if let Some(o) = self.original.borrow_mut().as_mut() {
                o.retain(|x| x.key != e.key);
            }
        }
        self.update_next();
        self.changed();
    }

    pub fn move_item(&self, from: usize, to: usize) {
        {
            let mut q = self.queue.borrow_mut();
            if from >= q.len() || to >= q.len() || from == to {
                return;
            }
            let current = q.get(self.index.get()).map(|x| x.key);
            let e = q.remove(from);
            q.insert(to, e);
            self.index.set(current.and_then(|k| q.iter().position(|x| x.key == k)).unwrap_or(0));
        }
        self.update_next();
        self.changed();
    }

    pub fn set_shuffle(&self, on: bool) {
        if on == self.shuffled() || self.queue.borrow().is_empty() {
            return;
        }
        let Some(current) = self.current() else { return };
        if on {
            use rand::seq::SliceRandom;
            let q = self.queue.borrow().clone();
            self.original.replace(Some(q.clone()));
            let mut rest: Vec<Item> = q.into_iter().filter(|e| e.key != current.key).collect();
            rest.shuffle(&mut rand::thread_rng());
            let mut nq = vec![current];
            nq.extend(rest);
            self.queue.replace(nq);
            self.index.set(0);
        } else if let Some(o) = self.original.take() {
            self.index.set(o.iter().position(|e| e.key == current.key).unwrap_or(0));
            self.queue.replace(o);
        }
        self.update_next();
        self.changed();
    }

    pub fn set_repeat(&self, r: Repeat) {
        self.repeat.set(r);
        self.update_next();
        self.changed();
    }

    /// Off, then all, then this one.
    pub fn cycle_repeat(&self) {
        self.set_repeat(match self.repeat.get() {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        });
    }

    // ---------------------------------------------------------------- playing

    pub fn is_playing(&self) -> bool {
        let st = self.state();
        st.play_when_ready && !st.ended
    }

    pub fn set_playing(self: &Rc<Self>, on: bool) {
        let st = self.state();
        if on && (st.ended || self.error.borrow().is_some()) {
            // Ended: the item again from the start.
            self.load_index(self.index.get(), Some(0), true);
            return;
        }
        if on {
            self.engine().play();
        } else {
            self.engine().pause();
            self.note();
        }
        self.keep_awake();
        self.changed();
    }

    pub fn toggle(self: &Rc<Self>) {
        self.set_playing(!self.is_playing());
    }

    pub fn seek_to(&self, ms: i64) {
        let dur = self.state().duration_ms;
        let ms = if dur > 0 { ms.clamp(0, dur) } else { ms.max(0) };
        self.engine().seek_to(ms);
        mpris::seeked(ms);
        self.progress_at.set(now_ms());
        self.changed();
    }

    pub fn seek_by(&self, delta: i64) {
        self.seek_to(self.state().position_ms + delta);
    }

    pub fn set_speed(&self, speed: f64) {
        let s = speed.clamp(0.25, 4.0);
        self.speed.set(s);
        self.speed_done.set(true);
        self.engine().set_speed(s);
        self.changed();
    }

    /// A video plays as audio only (and back): picked up where it was.
    pub fn set_audio_only(self: &Rc<Self>, on: bool) {
        if self.audio_only.get() == on {
            return;
        }
        self.audio_only.set(on);
        let Some(item) = self.current() else { return };
        if !item.video {
            return;
        }
        self.reload_here(|r| r.video = !on);
        self.screens();
        self.keep_awake();
        events::emit(Event::Playback);
        self.changed();
    }

    pub fn select_audio(&self, track: i32) {
        self.engine().select_audio(track);
        self.changed();
    }

    /// Off, an embedded track, or the subtitle file. Switching between the film's own tracks happens in
    /// place; everything else loads the item again where it is (a moment's pause).
    pub fn select_subtitle(self: &Rc<Self>, sel: SubSelection) {
        let e = self.engine();
        if e.subtitle() == sel || matches!((e.subtitle(), sel), (SubSelection::Track(_), SubSelection::Track(_))) {
            e.select_subtitle(sel);
            self.changed();
            return;
        }
        self.reload_here(|r| r.subtitle = sel);
    }

    /// Loads the current item again at the same spot, with a change to what is loaded.
    fn reload_here(self: &Rc<Self>, change: impl FnOnce(&mut LoadRequest)) {
        let e = self.engine();
        let Some(mut req) = e.request() else { return };
        let st = e.state();
        req.start_ms = st.position_ms;
        req.paused = !st.play_when_ready;
        req.audio_track = Some(e.current_audio());
        self.wanted_audio.set(req.audio_track);
        self.tracks_done.set(false);
        change(&mut req);
        e.load(req);
        e.set_subtitle_delay(self.sub_delay_ms.get());
        e.set_audio_delay(self.audio_delay_ms.get());
        self.speed_done.set((self.speed.get() - 1.0).abs() < 0.001);
        self.changed();
    }

    /// Loads a subtitle file for this video (picked, or found next to it) and shows it.
    pub fn add_subtitle(self: &Rc<Self>, uri: &str) {
        self.sub_file.replace(Some(uri.to_string()));
        let u = uri.to_string();
        self.reload_here(move |r| {
            r.suburi = Some(u);
            r.subtitle = SubSelection::External;
        });
    }

    pub fn set_subtitle_delay(&self, ms: i64) {
        self.sub_delay_ms.set(ms);
        self.engine().set_subtitle_delay(ms);
        self.changed();
    }

    pub fn set_audio_delay(&self, ms: i64) {
        self.audio_delay_ms.set(ms);
        self.engine().set_audio_delay(ms);
        self.changed();
    }

    pub fn apply_subtitle_style(&self) {
        let s = settings::load();
        self.engine().set_subtitle_style(s.subtitle_size as f64 / 100.0, settings::subtitle_rgb(&s.subtitle_colour));
    }

    pub fn apply_equalizer(&self) {
        let s = settings::load();
        self.engine().set_equalizer(s.eq_on, &s.eq_bands, s.eq_preamp);
    }

    /// Minutes from now (None: off).
    pub fn set_sleep(&self, minutes: Option<u32>, at_end: bool) {
        self.sleep_at.set(minutes.map(|m| now_ms() + m as i64 * 60_000));
        self.sleep_at_end.set(at_end);
        self.update_next();
        self.changed();
    }

    pub fn sleep_left_ms(&self) -> Option<i64> {
        self.sleep_at.get().map(|at| (at - now_ms()).max(0))
    }

    /// A-B repeat: the first tap sets A, the second B, the third clears it.
    pub fn ab_step(&self) -> (Option<i64>, Option<i64>) {
        let pos = self.state().position_ms;
        let next = match self.ab.get() {
            (None, _) => (Some(pos), None),
            (Some(a), None) if pos > a + 500 => (Some(a), Some(pos)),
            (Some(_), None) => (Some(pos), None),
            _ => (None, None),
        };
        self.ab.set(next);
        self.update_next();
        self.changed();
        next
    }

    pub fn chapters(&self) -> Vec<engine::Chapter> {
        self.engine().chapters()
    }

    pub fn chapter_at(&self, pos: i64) -> Option<usize> {
        let c = self.chapters();
        c.iter().rposition(|c| c.start_ms <= pos)
    }

    pub fn next_chapter(&self) {
        let pos = self.state().position_ms;
        if let Some(c) = self.chapters().into_iter().find(|c| c.start_ms > pos + 500) {
            self.seek_to(c.start_ms);
        }
    }

    pub fn previous_chapter(&self) {
        let pos = self.state().position_ms;
        let cs = self.chapters();
        if let Some(i) = self.chapter_at(pos) {
            // Within 3 s of a chapter's start: the one before.
            let to = if pos - cs[i].start_ms < 3000 && i > 0 { cs[i - 1].start_ms } else { cs[i].start_ms };
            self.seek_to(to);
        }
    }

    /// Saves the picture on screen to Pictures/ReelCtrl; returns the file.
    pub fn screenshot(&self) -> Option<PathBuf> {
        let png = self.engine().snapshot_png()?;
        let dir = library::pictures_dir().join("ReelCtrl");
        std::fs::create_dir_all(&dir).ok()?;
        let title: String = self.current().map(|i| i.title).unwrap_or_default().chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).take(60).collect();
        let pos = crate::ui::util::duration(self.state().position_ms).replace(':', "-");
        let stamp = glib::DateTime::now_local().ok().and_then(|d| d.format("%Y%m%d-%H%M%S").ok()).map(|s| s.to_string()).unwrap_or_default();
        let file = dir.join(format!("{}_{pos}_{stamp}.png", title.trim()));
        std::fs::write(&file, png).ok()?;
        Some(file)
    }

    /// Picks up again after an error.
    pub fn retry(self: &Rc<Self>) {
        let pos = self.state().position_ms;
        self.error.replace(None);
        if self.engine().stuck_ms() > 0 {
            self.replace_engine();
        }
        self.recoveries.set(0);
        self.load_index(self.index.get(), Some(pos), true);
    }

    /// Stops and clears the queue (the mini player and the media controls go).
    pub fn stop(&self) {
        if self.finished.replace(true) {
            return;
        }
        if self.error.borrow().is_none() {
            self.note();
        }
        self.engine().release();
        self.sleep_at.set(None);
        let cookie = self.inhibit.replace(0);
        if cookie != 0 {
            if let Some(app) = crate::app::get() {
                app.uninhibit(cookie);
            }
        }
        CURRENT.with(|c| {
            let mut c = c.borrow_mut();
            if c.as_ref().is_some_and(|p| std::ptr::eq(p.as_ref(), self)) {
                *c = None;
            }
        });
        screen::hide();
        mpris::stop();
        self.changed();
        events::emit(Event::Playback);
    }

    /// Left the video screen: carries on as audio (when that's on) or stops.
    pub fn left_screen(self: &Rc<Self>) {
        if self.finished.get() || !self.shows_video() {
            return;
        }
        if settings::load().background_video && self.error.borrow().is_none() {
            self.set_audio_only(true);
        } else {
            self.stop();
        }
    }

    /// Keeps the screen on while a video plays, and the phone awake while anything plays.
    fn keep_awake(&self) {
        let Some(app) = crate::app::get() else { return };
        let cookie = self.inhibit.replace(0);
        if cookie != 0 {
            app.uninhibit(cookie);
        }
        let st = self.state();
        if !st.play_when_ready || st.ended || self.finished.get() {
            return;
        }
        let flags = if self.shows_video() && settings::load().keep_screen_on { gtk::ApplicationInhibitFlags::IDLE | gtk::ApplicationInhibitFlags::SUSPEND } else { gtk::ApplicationInhibitFlags::SUSPEND };
        let win = Window::current().map(|w| w.widget().clone().upcast::<gtk::Window>());
        let c = app.inhibit(win.as_ref(), flags, Some(t("Playing")));
        self.inhibit.set(c);
    }

    // ---------------------------------------------------------------- engine events, tick

    fn on_engine_change(self: &Rc<Self>) {
        let e = self.engine();
        let st = e.state();
        if st.advances > self.advances_seen.get() {
            self.advanced(st.advances);
        }
        if let Some(err) = st.error.clone() {
            self.on_error(err);
        } else if st.ended && !self.finished.get() {
            if !self.ended_handled.replace(true) {
                self.on_ended();
            }
            return;
        } else {
            self.ended_handled.set(false);
        }
        self.name_stream();
        self.no_picture();
        if !st.buffering && st.duration_ms > 0 && !self.tracks_done.replace(true) {
            self.apply_language_prefs();
        }
        if !st.buffering && !self.speed_done.get() && st.duration_ms > 0 {
            self.speed_done.set(true);
            e.set_speed(self.speed.get());
        }
        self.changed();
    }

    /// An address doesn't tell whether there's a picture (radio stations often end in "/live"): once
    /// it plays and has only sound, the music page takes the place of the black video page.
    fn no_picture(self: &Rc<Self>) {
        if !self.current().is_some_and(|i| i.video && crate::media::names_itself(&i.uri)) {
            return;
        }
        let e = self.engine();
        let st = e.state();
        if st.buffering || st.ended || st.position_ms <= 0 || !e.video_tracks().is_empty() || e.audio_tracks().is_empty() {
            return;
        }
        let shown = self.shows_video();
        if let Some(i) = self.queue.borrow_mut().get_mut(self.index.get()) {
            i.video = false;
        }
        self.screens();
        self.keep_awake();
        if let Some(w) = Window::current().filter(|_| shown) {
            open_now_playing(&w);
        }
        events::emit(Event::Playback);
        self.changed();
    }

    /// A stream that says what it is gets that name instead of a piece of its address, here and in
    /// "Recent streams". (Files, also on network places, keep their file name, as elsewhere.)
    fn name_stream(&self) {
        let Some(item) = self.current().filter(|i| crate::media::names_itself(&i.uri)) else { return };
        let (title, station) = self.engine().names();
        if title.is_none() && station.is_none() {
            return;
        }
        let known = item.stream_name.clone();
        let (new_title, artist) = match (&title, &station) {
            (Some(t), Some(s)) if t != s => (t.clone(), Some(s.clone())),
            (Some(t), _) | (None, Some(t)) => (t.clone(), None),
            (None, None) => return,
        };
        let name = station.or(title);
        if item.title == new_title && item.artist == artist && known == name {
            return;
        }
        if let Some(i) = self.queue.borrow_mut().get_mut(self.index.get()) {
            i.title = new_title;
            i.artist = artist;
            i.stream_name = name.clone();
        }
        if known != name {
            if let Some(n) = name {
                settings::name_stream(&item.uri, &n);
                events::emit(Event::Settings);
            }
        }
        events::emit(Event::Playback);
    }

    /// The preferred audio and subtitle languages, once the tracks are known.
    fn apply_language_prefs(self: &Rc<Self>) {
        let s = settings::load();
        let e = self.engine();
        if let Some(a) = self.wanted_audio.take() {
            if a != e.current_audio() {
                e.select_audio(a);
            }
            return;
        }
        if !s.audio_language.is_empty() {
            if let Some(tr) = e.audio_tracks().into_iter().find(|tr| tr.language.as_deref().is_some_and(|l| same_language(l, &s.audio_language))) {
                if tr.index != e.current_audio() {
                    e.select_audio(tr.index);
                }
            }
        }
        if self.sub_file.borrow().is_none() && !s.subtitle_language.is_empty() && self.shows_video() {
            if let Some(tr) = e.text_tracks().into_iter().find(|tr| tr.language.as_deref().is_some_and(|l| same_language(l, &s.subtitle_language))) {
                e.select_subtitle(SubSelection::Track(tr.index));
            }
        }
    }

    /// playbin moved on to the next song by itself (gapless).
    fn advanced(self: &Rc<Self>, advances: u64) {
        if crate::debug_on() {
            eprintln!("reelctrl: gapless hand-over to the next item");
        }
        self.advances_seen.set(advances);
        if let Some(cur) = self.current() {
            let remember = self.remembers(&cur, cur.duration_ms);
            resume::note(&cur.uri, &cur.kept_as().0, cur.kept_as().1, cur.video, cur.duration_ms.max(1), cur.duration_ms, remember, settings::load().history);
        }
        if let Some(n) = self.next_index() {
            self.index.set(n);
        }
        if let Some(item) = self.current() {
            if settings::load().history {
                resume::note(&item.uri, &item.kept_as().0, item.kept_as().1, false, 0, item.duration_ms, false, true);
            }
        }
        self.tracks_done.set(false);
        self.update_next();
        events::emit(Event::Playback);
    }

    fn on_error(self: &Rc<Self>, message: String) {
        if self.error.borrow().is_some() {
            return;
        }
        let e = self.engine();
        diag::log("error", &format!("pos={}s {}", e.state().position_ms / 1000, e.diag_stats()));
        diag::decoder_said();
        let Some(item) = self.current() else { return };
        // The phone's hardware decoder gave up on this video (its VP9 decoder does on some files):
        // the same spot again, decoded in software. The next video tries the hardware again.
        if !self.software_only.get() && e.uses_hw_decoder() {
            self.software_only.set(true);
            self.software_for.replace(Some(item.uri.clone()));
            diag::log("error", "action=software-decoding");
            let pos = e.state().position_ms;
            self.replace_engine();
            self.load_index(self.index.get(), Some(pos), true);
            self.notice.replace(Some(Notice { text: t("The hardware decoder failed - decoding in software").into(), start_over: false }));
            self.changed();
            return;
        }
        if self.shows_video() {
            self.error.replace(Some(message));
            self.changed();
            return;
        }
        // Music: a song that can't be played is skipped.
        toast(&f("Can't play {title}", &[("title", &item.title)]));
        match self.next_index().filter(|n| *n != self.index.get()) {
            Some(n) => self.load_index(n, None, true),
            None => {
                self.error.replace(Some(message));
                self.engine().pause();
                self.changed();
            }
        }
    }

    fn on_ended(self: &Rc<Self>) {
        let Some(item) = self.current() else { return };
        let st = self.state();
        let remember = self.remembers(&item, st.duration_ms);
        if remember {
            resume::finished(&item.uri);
        }
        if settings::load().history {
            resume::note(&item.uri, &item.kept_as().0, item.kept_as().1, item.video, 0, st.duration_ms, false, true);
        }
        if self.sleep_at_end.replace(false) {
            self.sleep_now();
            return;
        }
        if self.repeat.get() == Repeat::One {
            self.load_index(self.index.get(), Some(0), true);
            return;
        }
        let autoplay = !item.video || settings::load().autoplay_next;
        match self.next_index() {
            Some(n) if autoplay => self.load_index(n, None, true),
            _ => {
                if self.shows_video() {
                    self.stop();
                } else {
                    self.engine().pause();
                    self.keep_awake();
                    self.changed();
                }
            }
        }
    }

    fn sleep_now(self: &Rc<Self>) {
        self.sleep_at.set(None);
        self.sleep_at_end.set(false);
        self.engine().pause();
        self.note();
        toast(t("Sleep timer: paused"));
        // With the window away, nothing more to show: stop.
        if Window::current().is_none_or(|w| !w.widget().is_visible()) {
            self.stop();
        }
        self.keep_awake();
        self.changed();
    }

    fn tick(self: &Rc<Self>) {
        self.no_picture();
        let st = self.state();
        if let Some(at) = self.sleep_at.get() {
            if now_ms() >= at {
                self.sleep_now();
                return;
            }
        }
        if let (Some(a), Some(b)) = self.ab.get() {
            if st.position_ms >= b && !st.buffering {
                self.engine().seek_to(a);
            }
        }
        if st.play_when_ready && !st.ended && now_ms() - self.last_note.get() > 5000 {
            self.note();
        }
        // The position on screen moves on; nobody sees it while the window is closed, behind another
        // app or the screen is off (what changes then - the next song, a pause - reports itself).
        if st.play_when_ready && !st.ended && on_screen() {
            self.changed();
        }
    }

    /// Leaves the current engine behind (its thread may never come back from a stuck decoder; it
    /// stops on its own if it does) and starts over with a new one: same volume, nothing loaded.
    fn replace_engine(self: &Rc<Self>) {
        let old = self.engine();
        let new = match Engine::new(!self.software_only.get()) {
            Ok(e) => e,
            Err(_) => return,
        };
        new.set_volume(old.volume());
        new.set_muted(old.muted());
        old.release();
        self.engine.replace(new);
        self.wire_engine();
        self.progress_at.set(now_ms());
        self.advances_seen.set(0);
        self.changed();
    }

    /// Never an endless spinner: no progress for 20 s while it should play (or the engine's
    /// thread hangs in a seek or state change for 12 s) starts the item again where it was with a
    /// fresh engine; a second time in software; then the error screen says so with "Try again".
    fn watchdog(self: &Rc<Self>) {
        let now = now_ms();
        let e = self.engine();
        let active = self.current().is_some() && self.error.borrow().is_none() && !self.finished.get();
        let stuck = e.stuck_ms();
        let st = e.state();
        let waiting = active && st.play_when_ready && !st.ended && st.error.is_none();
        let (pos, best) = self.progress_sig.get();
        if !waiting || st.position_ms != pos || st.buffer_percent > best {
            self.progress_sig.set((st.position_ms, if st.position_ms != pos { st.buffer_percent } else { st.buffer_percent.max(best) }));
            self.progress_at.set(now);
        }
        let idle = now - self.progress_at.get();
        if waiting && stuck == 0 && idle > KICK_MS && e.paused_but_ready() && self.kicked_at.get() < self.progress_at.get() {
            self.kicked_at.set(now);
            diag::log("watchdog", &format!("reason=paused-while-ready action=play pos={}s {}", st.position_ms / 1000, e.diag_stats()));
            e.play();
            return;
        }
        let stalled = active && (stuck > STUCK_MS || (waiting && idle > STALL_MS));
        if !stalled {
            return;
        }
        let reason = if stuck > STUCK_MS {
            "engine-busy"
        } else if st.buffering {
            "network"
        } else {
            "frozen"
        };
        let step = self.recoveries.get();
        let action = if step < 2 { "restart" } else { "give-up" };
        diag::log("watchdog", &format!("reason={reason} action={action} pos={}s busy={stuck}ms no_progress={idle}ms {}", st.position_ms / 1000, e.diag_stats()));
        diag::decoder_said();
        self.recoveries.set(step + 1);
        if reason != "network" && !self.software_only.get() && (e.uses_hw_decoder() || step > 0) {
            self.software_only.set(true);
            self.software_for.replace(None);
            diag::log("watchdog", "decoder=software from now on");
        }
        self.replace_engine();
        if action == "restart" {
            let pos = st.position_ms;
            let recoveries = self.recoveries.get();
            self.load_index(self.index.get(), Some(pos), true);
            self.recoveries.set(recoveries);
            self.notice.replace(Some(Notice { text: t("Playback got stuck - starting again").into(), start_over: false }));
            self.changed();
        } else {
            self.error.replace(Some(t("Playback got stuck. Check the file or the connection and try again.").into()));
            self.changed();
        }
    }
}

/// Whether a track's language tag matches a preferred language (ISO 639-1 or -2 codes, any case).
pub fn same_language(tag: &str, want: &str) -> bool {
    let norm = |s: &str| -> String {
        let s = s.trim().to_lowercase();
        let s = s.split(['-', '_']).next().unwrap_or("").to_string();
        match s.as_str() {
            "eng" => "en",
            "nld" | "dut" => "nl",
            "fra" | "fre" => "fr",
            "deu" | "ger" => "de",
            "spa" => "es",
            "ita" => "it",
            "por" => "pt",
            "jpn" => "ja",
            "zho" | "chi" => "zh",
            "kor" => "ko",
            "rus" => "ru",
            "pol" => "pl",
            "swe" => "sv",
            "dan" => "da",
            "nor" | "nob" => "no",
            "fin" => "fi",
            "tur" => "tr",
            "ara" => "ar",
            x => x,
        }
        .to_string()
    };
    !want.is_empty() && norm(tag) == norm(want)
}

/// Languages offered as preferences: (ISO 639-1 code, name).
pub fn languages() -> Vec<(&'static str, &'static str)> {
    vec![
        ("en", t("English")),
        ("nl", t("Dutch")),
        ("fr", t("French")),
        ("de", t("German")),
        ("es", t("Spanish")),
        ("it", t("Italian")),
        ("pt", t("Portuguese")),
        ("ja", t("Japanese")),
        ("zh", t("Chinese")),
        ("ko", t("Korean")),
        ("ru", t("Russian")),
        ("pl", t("Polish")),
        ("sv", t("Swedish")),
        ("da", t("Danish")),
        ("no", t("Norwegian")),
        ("fi", t("Finnish")),
        ("tr", t("Turkish")),
        ("ar", t("Arabic")),
    ]
}

/// A language code as a name ("eng" → English), or the code itself.
pub fn language_name(code: &str) -> String {
    languages().into_iter().find(|(c, _)| same_language(code, c)).map(|(_, n)| n.to_string()).unwrap_or_else(|| code.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_match() {
        assert!(same_language("eng", "en"));
        assert!(same_language("nl-BE", "dut"));
        assert!(!same_language("fre", "de"));
        assert!(!same_language("en", ""));
    }
}
