// SPDX-License-Identifier: GPL-3.0-only
//! The playback engine (from JellyCtrl's, proven on this phone): one GStreamer playbin drawing into
//! a gtk4paintablesink. gst-libav, dav1d, libvpx and the phone's parsers play nearly every format;
//! text subtitles are drawn by textoverlay (size and colour from the settings), ASS by assrender,
//! PGS/DVD as pictures.
//!
//! - Video is decoded by the phone's hardware (V4L2 stateful decoders, Qualcomm iris) when it can;
//!   an engine that gets stuck is replaced by one that decodes in software (the watchdog in
//!   player/mod.rs). Settings > Hardware decoding off always decodes in software.
//! - State changes, seeks and track switches run in order on the engine's own thread, never on the
//!   main loop: a V4L2 decoder can block there until GTK hands back the frames it shows, which it
//!   can only do from the main loop (that was a frozen window for good in JellyCtrl 1.0.2). A seek waits
//!   for the one before it (hand.rs).
//! - A deep network buffer (30 s, at most 96 MB) for streams and network shares.
//! - The sound goes through scaletempo (speed without the chipmunk voice), the 10-band equalizer and
//!   a preamp. The next song is handed over just before the current one ends, so albums play
//!   without gaps.

use std::cell::{Cell, RefCell};
use std::io::Read;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gst::prelude::*;

use super::hand::Hand;
use super::place::Jump;
use gtk::gdk;
use gtk::prelude::{FileExt, InputStreamExtManual, PaintableExt, TextureExt};
use gtk::glib;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EngineState {
    pub position_ms: i64,
    pub duration_ms: i64,
    pub play_when_ready: bool,
    pub buffering: bool,
    pub ended: bool,
    pub error: Option<String>,
    pub speed: f64,
    /// How full the network buffer is (0..=100).
    pub buffer_percent: i32,
    /// Songs handed over without a gap so far (each one moves the queue on).
    pub advances: u64,
}

/// Which subtitle shows: off, the nth of the film's own text tracks, or the file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SubSelection {
    Off,
    Track(i32),
    /// The side-loaded file (playbin takes one at a time).
    External,
}

/// What to load.
#[derive(Clone, Debug)]
pub struct LoadRequest {
    pub uri: String,
    pub start_ms: i64,
    /// A subtitle file to load with it.
    pub suburi: Option<String>,
    pub subtitle: SubSelection,
    pub audio_track: Option<i32>,
    /// Show pictures (false: audio only, for music and "Play as audio").
    pub video: bool,
    pub paused: bool,
}

/// A track's description from its tags.
#[derive(Clone, Debug, Default)]
pub struct TrackInfo {
    pub index: i32,
    pub language: Option<String>,
    pub title: Option<String>,
    pub codec: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Chapter {
    pub start_ms: i64,
    pub title: Option<String>,
}

const FLAG_VIDEO: u32 = 0x1;
const FLAG_TEXT: u32 = 0x4;
const NET_BUFFER_NS: i64 = 30_000_000_000;
const NET_BUFFER_BYTES: i32 = 96 * 1024 * 1024;
/// Playback starts (and goes on after running dry) once this share of the buffer is filled (3 s).
const NET_HIGH_WATERMARK: f64 = 0.10;
const NET_LOW_WATERMARK: f64 = 0.01;

/// An .ass/.ssa file's lines as .srt (ass.rs), on the engine's thread. None for other files, and for one that
/// can't be read or has nothing to show.
fn ass_text(uri: &str) -> Option<(std::fs::File, String)> {
    let file = gio::File::for_uri(uri);
    if !super::ass::is(&file.basename()?.to_string_lossy()) {
        return None;
    }
    debug_assert!(!glib::MainContext::default().is_owner(), "not on the window's thread");
    let mut bytes = vec![];
    file.read(gio::Cancellable::NONE).ok()?.into_read().take(super::ass::MAX_BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
    let t = std::time::Instant::now();
    let text = super::ass::in_memory(&bytes);
    super::diag::log("subtitle-text", &format!("bytes={} shown={} ms={}", bytes.len(), text.is_some(), t.elapsed().as_millis()));
    text
}

/// The engine's thread stopped what played before: the main loop starts the new address (going
/// from NULL needs the main loop: gtk4paintablesink waits for it there), then lets the thread go on.
struct Start {
    generation: u64,
    uri: String,
    suburi: Option<String>,
    flags: Option<(u32, glib::Type)>,
    offset: i64,
    done: std::sync::mpsc::Sender<()>,
}

pub struct Engine {
    playbin: gst::Element,
    /// The engine's thread, and where it is in the file. None: closed.
    hand: RefCell<Option<Hand>>,
    sink: gst::Element,
    paintable: gdk::Paintable,
    eq: Option<gst::Element>,
    preamp: Option<gst::Element>,
    state: RefCell<EngineState>,
    on_change: RefCell<Option<Rc<dyn Fn()>>>,
    req: RefCell<Option<LoadRequest>>,
    pending_seek: Cell<Option<i64>>,
    /// The start seek (the gate's, which Hand doesn't know of) is on its way: until this goes, the place is where it leads.
    starting: RefCell<Option<(i64, Jump)>>,
    /// The load that the pipeline was started for; 0 until it is.
    started: Cell<u64>,
    pending_tracks: Cell<bool>,
    selection: Cell<SubSelection>,
    audio_track: Cell<Option<i32>>,
    /// The tracks were chosen while it's paused: they are switched once it plays.
    tracks_wait: Cell<bool>,
    /// The sound and text tracks playbin was last told, by its own numbers.
    switched: Cell<(Option<i32>, Option<i32>)>,
    overlays: RefCell<Vec<glib::WeakRef<gst::Element>>>,
    style: Cell<(f64, u32)>,
    sub_delay_ms: Cell<i64>,
    audio_delay_ms: Cell<i64>,
    is_live: Cell<bool>,
    buffering_pct: Cell<i32>,
    chapters: RefCell<Vec<Chapter>>,
    /// What the stream says it is: the title (radio: the song now) and the station.
    names: RefCell<(Option<String>, Option<String>)>,
    _bus: RefCell<Option<gst::bus::BusWatchGuard>>,
    starts: async_channel::Sender<Start>,
    load_gen: Cell<u64>,
    elements: Arc<Mutex<Vec<String>>>,
    want_playing: Arc<AtomicBool>,
    targets_queued: Arc<AtomicUsize>,
    gate: Arc<super::hwgate::Gate>,
    /// The lines of the .ass/.ssa file that plays, kept in memory for as long as it's needed.
    sub_text: Arc<Mutex<Option<std::fs::File>>>,
    /// The next song for a gapless hand-over, and whether playbin took it.
    next_uri: Arc<Mutex<Option<String>>>,
    advanced: Arc<AtomicBool>,
}

/// Lets playbin pick the V4L2 hardware video decoders, or keeps it away from them.
fn set_hw_decoding(on: bool) {
    static RANKS: std::sync::OnceLock<Vec<(gst::ElementFactory, gst::Rank)>> = std::sync::OnceLock::new();
    let ranks = RANKS.get_or_init(|| {
        gst::Registry::get()
            .features_by_plugin("video4linux2")
            .into_iter()
            .chain(gst::Registry::get().features_by_plugin("v4l2codecs"))
            .filter_map(|f| f.downcast::<gst::ElementFactory>().ok())
            .filter(|ef| ef.klass().contains("Decoder") && ef.klass().contains("Video"))
            .map(|ef| {
                let r = ef.rank();
                (ef, r)
            })
            .collect()
    });
    for (ef, rank) in ranks {
        // H.264 and HEVC only: the phone's VP9 decoder fails on ordinary files (poll errors).
        let name = ef.name();
        let trusted = name.contains("h264") || name.contains("h265") || name.contains("hevc");
        ef.set_rank(if on && trusted { *rank } else { gst::Rank::NONE });
    }
}

/// scaletempo, the equalizer and the preamp, as playbin's audio filter.
fn audio_filter() -> Option<(gst::Element, gst::Element, gst::Element)> {
    let bin = gst::Bin::with_name("reelctrl-audio");
    let make = |f: &str| gst::ElementFactory::make(f).build().ok();
    let (c1, tempo, c2, eq, preamp, c3) = (make("audioconvert")?, make("scaletempo")?, make("audioconvert")?, make("equalizer-10bands")?, make("volume")?, make("audioconvert")?);
    bin.add_many([&c1, &tempo, &c2, &eq, &preamp, &c3]).ok()?;
    gst::Element::link_many([&c1, &tempo, &c2, &eq, &preamp, &c3]).ok()?;
    let sink = gst::GhostPad::with_target(&c1.static_pad("sink")?).ok()?;
    let src = gst::GhostPad::with_target(&c3.static_pad("src")?).ok()?;
    bin.add_pad(&sink).ok()?;
    bin.add_pad(&src).ok()?;
    Some((bin.upcast(), eq, preamp))
}

impl Engine {
    /// `hw`: the hardware video decoders may be used.
    pub fn new(hw: bool) -> anyhow_lite::Result<Rc<Engine>> {
        // Set up with the first video, not before the app's first window (16 ms on the phone).
        gst::init().map_err(|_| anyhow_lite::Error("gstreamer"))?;
        super::diag::watch_decoder();
        set_hw_decoding(hw);
        let playbin = gst::ElementFactory::make("playbin").build().map_err(|_| anyhow_lite::Error("playbin"))?;
        let sink = gst::ElementFactory::make("gtk4paintablesink").build().map_err(|_| anyhow_lite::Error("gtk4paintablesink"))?;
        let paintable: gdk::Paintable = sink.property("paintable");
        // With a GL context the frames stay on the GPU.
        let gl = paintable.find_property("gl-context").is_some() && paintable.property::<Option<gdk::GLContext>>("gl-context").is_some();
        let video_sink = if gl { gst::ElementFactory::make("glsinkbin").property("sink", &sink).build().unwrap_or_else(|_| sink.clone()) } else { sink.clone() };
        playbin.set_property("video-sink", &video_sink);
        playbin.set_property("buffer-duration", NET_BUFFER_NS);
        playbin.set_property("buffer-size", NET_BUFFER_BYTES);
        let (eq, preamp) = match audio_filter() {
            Some((bin, eq, preamp)) => {
                playbin.set_property("audio-filter", &bin);
                (Some(eq), Some(preamp))
            }
            None => (None, None),
        };
        let next_uri: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let advanced = Arc::new(AtomicBool::new(false));
        {
            let (next, adv) = (next_uri.clone(), advanced.clone());
            playbin.connect("about-to-finish", false, move |args| {
                let pb = args[0].get::<gst::Element>().ok()?;
                if let Some(u) = next.lock().ok().and_then(|mut n| n.take()) {
                    pb.set_property("uri", &u);
                    pb.set_property("suburi", None::<String>);
                    adv.store(true, Ordering::SeqCst);
                }
                None
            });
        }
        let hand = Hand::new(&playbin).ok_or(anyhow_lite::Error("thread"))?;
        let (stx, srx) = async_channel::unbounded::<Start>();
        let e = Rc::new(Engine {
            playbin,
            hand: RefCell::new(Some(hand)),
            sink: sink.clone(),
            paintable,
            eq,
            preamp,
            state: RefCell::new(EngineState { speed: 1.0, ..Default::default() }),
            on_change: RefCell::new(None),
            req: RefCell::new(None),
            pending_seek: Cell::new(None),
            starting: RefCell::new(None),
            started: Cell::new(0),
            pending_tracks: Cell::new(false),
            selection: Cell::new(SubSelection::Off),
            audio_track: Cell::new(None),
            tracks_wait: Cell::new(false),
            switched: Cell::new((None, None)),
            overlays: RefCell::new(vec![]),
            style: Cell::new((1.0, 0xFFFFFF)),
            sub_delay_ms: Cell::new(0),
            audio_delay_ms: Cell::new(0),
            is_live: Cell::new(false),
            buffering_pct: Cell::new(100),
            chapters: RefCell::new(vec![]),
            names: RefCell::default(),
            _bus: RefCell::new(None),
            starts: stx,
            load_gen: Cell::new(0),
            elements: Arc::new(Mutex::new(vec![])),
            want_playing: Arc::new(AtomicBool::new(false)),
            targets_queued: Arc::new(AtomicUsize::new(0)),
            gate: Arc::default(),
            sub_text: Arc::default(),
            next_uri,
            advanced,
        });
        let weak = Rc::downgrade(&e);
        glib::MainContext::default().spawn_local(async move {
            while let Ok(st) = srx.recv().await {
                let Some(e) = weak.upgrade() else { break };
                // Only the newest load starts (an older one was replaced while it waited).
                if st.generation == e.load_gen.get() && e.hand.borrow().is_some() {
                    let pb = &e.playbin;
                    pb.set_property("uri", &st.uri);
                    pb.set_property("suburi", st.suburi);
                    set_flags(pb, st.flags);
                    if pb.find_property("text-offset").is_some() {
                        pb.set_property("text-offset", st.offset);
                    }
                    pb.set_property("av-offset", e.audio_delay_ms.get() * 1_000_000);
                    e.started.set(st.generation);
                    match pb.set_state(gst::State::Paused) {
                        Ok(gst::StateChangeSuccess::NoPreroll) => e.is_live.set(true),
                        Ok(_) => e.is_live.set(false),
                        Err(_) => e.state.borrow_mut().error = Some(crate::i18n::t("This file can't be played").into()),
                    }
                    e.changed();
                }
                let _ = st.done.send(());
            }
        });
        // Subtitle look: textoverlay elements appear inside playbin as it plugs things together.
        let (tx, rx) = async_channel::unbounded::<gst::Element>();
        if let Some(bin) = e.playbin.downcast_ref::<gst::Bin>() {
            let (elements, gate) = (e.elements.clone(), e.gate.clone());
            bin.connect_deep_element_added(move |_, _, el| {
                let name = el.factory().map(|f| f.name().to_string()).unwrap_or_default();
                let klass = el.factory().map(|f| f.klass().to_string()).unwrap_or_default();
                gate.added(el, &name, &klass);
                if name == "queue2" {
                    el.set_property("high-watermark", NET_HIGH_WATERMARK);
                    el.set_property("low-watermark", NET_LOW_WATERMARK);
                }
                if klass.contains("Decoder") || klass.contains("Demuxer") || name == "queue2" || name.starts_with("v4l2") {
                    if let Ok(mut l) = elements.lock() {
                        if !l.contains(&name) {
                            l.push(name.clone());
                        }
                    }
                }
                if name == "textoverlay" || name == "subtitleoverlay" {
                    let _ = tx.try_send(el.clone());
                }
            });
        }
        let weak = Rc::downgrade(&e);
        glib::MainContext::default().spawn_local(async move {
            while let Ok(el) = rx.recv().await {
                let Some(e) = weak.upgrade() else { break };
                e.overlays.borrow_mut().push(el.downgrade());
                e.apply_style();
            }
        });
        let weak = Rc::downgrade(&e);
        let bus = e.playbin.bus().expect("bus");
        let guard = bus
            .add_watch_local(move |_, msg| {
                if let Some(e) = weak.upgrade() {
                    e.on_message(msg);
                }
                glib::ControlFlow::Continue
            })
            .ok();
        e._bus.replace(guard);
        Ok(e)
    }

    fn set_show_preroll(&self, on: bool) {
        if self.sink.find_property("show-preroll-frame").is_some() && self.sink.property::<bool>("show-preroll-frame") != on {
            self.sink.set_property("show-preroll-frame", on);
        }
    }

    /// Runs `job` on the engine's thread, after what was asked before.
    fn run(&self, job: impl FnOnce(&gst::Element) + Send + 'static) {
        if let Some(h) = self.hand.borrow().as_ref() {
            h.run(job);
        }
    }

    /// Goes to `ms` at `speed`, after the seek it's still at.
    fn seek(&self, speed: f64, ms: i64) {
        if let Some(h) = self.hand.borrow().as_ref() {
            h.seek_with(ms, speed, gst::SeekFlags::ACCURATE);
        }
        // The subtitle file goes along with this one: the start's own would take it back.
        self.starting.take();
    }

    /// Where it is, without waiting for the answer (place.rs).
    fn position(&self, playing: bool) -> Option<i64> {
        self.hand.borrow().as_ref().and_then(|h| h.place.position(playing))
    }

    /// How long the engine's thread has been stuck in one job, in ms; 0 when it isn't busy.
    pub fn stuck_ms(&self) -> i64 {
        self.hand.borrow().as_ref().map_or(0, |h| h.stuck_ms())
    }

    /// For the diagnostics log: the pipeline's state, the decoders in use, what reaches the screen.
    pub fn diag_stats(&self) -> String {
        let (_, cur, pending) = self.playbin.state(gst::ClockTime::ZERO);
        let mut out = format!("state={cur:?}{} buffer={}%", if pending != gst::State::VoidPending { format!(">{pending:?}") } else { String::new() }, self.buffering_pct.get());
        if let Ok(l) = self.elements.lock() {
            out.push_str(&format!(" elements={}", l.join(",")));
        }
        if let Some((w, h)) = self.video_size() {
            out.push_str(&format!(" size={w}x{h}"));
        }
        let (r, d) = self.frame_counts();
        out.push_str(&format!(" rendered={r} dropped={d}"));
        out
    }

    pub fn frame_counts(&self) -> (u64, u64) {
        if self.sink.find_property("stats").is_none() {
            return (0, 0);
        }
        let st: gst::Structure = self.sink.property("stats");
        (st.get::<u64>("rendered").unwrap_or(0), st.get::<u64>("dropped").unwrap_or(0))
    }

    /// A V4L2 hardware decoder is plugged in.
    pub fn uses_hw_decoder(&self) -> bool {
        self.elements.lock().map(|l| l.iter().any(|n| n.starts_with("v4l2"))).unwrap_or(false)
    }

    /// The decoders and demuxers in use (for the information sheet).
    pub fn elements(&self) -> Vec<String> {
        self.elements.lock().map(|l| l.clone()).unwrap_or_default()
    }

    /// Standing in PAUSED although nothing is missing.
    pub fn paused_but_ready(&self) -> bool {
        let (_, cur, pending) = self.playbin.state(gst::ClockTime::ZERO);
        cur == gst::State::Paused && pending == gst::State::VoidPending && self.buffering_pct.get() >= 100 && self.pending_seek.get().is_none() && self.starting.borrow().is_none() && !self.is_live.get()
    }

    /// For tests: the engine's thread hangs for a minute, then the pipeline stops.
    pub fn test_hang(&self) {
        self.run(|pb| {
            std::thread::sleep(std::time::Duration::from_secs(60));
            let _ = pb.set_state(gst::State::Null);
        });
        self.run(|_| {});
    }

    /// For tests: what Hand does when a seek doesn't end. (It holds the place meanwhile.)
    pub fn test_again(&self) {
        let ms = self.state().position_ms;
        self.starting.replace(self.hand.borrow().as_ref().map(|h| (ms, h.place.jump(ms))));
        self.run(|pb| {
            let _ = pb.set_state(gst::State::Ready);
            let _ = pb.set_state(gst::State::Paused);
        });
    }

    pub fn paintable(&self) -> gdk::Paintable {
        self.paintable.clone()
    }

    pub fn set_on_change(&self, f: impl Fn() + 'static) {
        self.on_change.replace(Some(Rc::new(f)));
    }

    fn changed(&self) {
        let f = self.on_change.borrow().clone();
        if let Some(f) = f {
            f();
        }
    }

    pub fn state(&self) -> EngineState {
        let mut s = self.state.borrow().clone();
        if let Some(p) = self.position(s.play_when_ready && !s.buffering && !s.ended) {
            s.position_ms = p;
        }
        if let Some(d) = self.hand.borrow().as_ref().and_then(|h| h.place.duration()) {
            s.duration_ms = d;
        }
        if let Some(p) = self.pending_seek.get() {
            s.position_ms = p;
        }
        s.buffer_percent = self.buffering_pct.get();
        s
    }

    /// What the stream says it is: its title (radio: the song now) and its station.
    pub fn names(&self) -> (Option<String>, Option<String>) {
        self.names.borrow().clone()
    }

    /// Live (a stream without an end: no seeking).
    pub fn is_live(&self) -> bool {
        self.is_live.get()
    }

    /// Loads `req` (stops what played before).
    pub fn load(&self, req: LoadRequest) {
        let generation = self.load_gen.get() + 1;
        self.load_gen.set(generation);
        self.started.set(0);
        self.starting.take();
        self.overlays.borrow_mut().clear();
        self.chapters.borrow_mut().clear();
        self.names.take();
        *self.next_uri.lock().unwrap() = None;
        self.advanced.store(false, Ordering::SeqCst);
        self.selection.set(req.subtitle);
        self.audio_track.set(req.audio_track);
        self.pending_seek.set(if req.start_ms > 0 { Some(req.start_ms) } else { None });
        // Starting further in: the first picture isn't shown before the seek there (a V4L2
        // decoder's flush for that seek waits until GTK gives every picture back).
        self.set_show_preroll(req.start_ms <= 0);
        self.gate.want(req.start_ms > 0 && req.video);
        self.pending_tracks.set(true);
        self.tracks_wait.set(false);
        self.switched.set((None, None));
        {
            let mut s = self.state.borrow_mut();
            let advances = s.advances;
            *s = EngineState { play_when_ready: !req.paused, buffering: true, speed: 1.0, advances, ..Default::default() };
        }
        self.buffering_pct.set(100);
        self.is_live.set(false);
        if let Ok(mut l) = self.elements.lock() {
            l.clear();
        }
        // The file only while it's chosen: next to it, the film's own track sometimes shows the file's lines.
        let (uri, suburi) = (req.uri.clone(), req.suburi.clone().filter(|_| req.subtitle == SubSelection::External));
        let video = req.video;
        self.req.replace(Some(req));
        let flags = self.flags(video);
        let offset = self.sub_delay_ms.get() * 1_000_000;
        let starts = self.starts.clone();
        let (gate, sub_text) = (self.gate.clone(), self.sub_text.clone());
        // (Stopping also forgets a seek that still waits.)
        if let Some(h) = self.hand.borrow().as_ref() {
            h.set_state(gst::State::Null);
        }
        self.run(move |_| {
            gate.stopped();
            gate.with_file(suburi.is_some());
            // GStreamer reads no separate .ass/.ssa files: it gets their lines as .srt.
            let text = suburi.as_deref().and_then(ass_text);
            let suburi = text.as_ref().map(|(_, at)| at.clone()).or(suburi);
            if let Ok(mut t) = sub_text.lock() {
                *t = text.map(|(f, _)| f);
            }
            let (done, wait) = std::sync::mpsc::channel();
            if starts.send_blocking(Start { generation, uri, suburi, flags, offset, done }).is_ok() {
                // Nothing else touches the pipeline until the main loop has started it.
                let _ = wait.recv();
            }
        });
        self.changed();
    }

    /// The song after this one, for a gapless hand-over (None: stop at the end).
    pub fn set_next(&self, uri: Option<String>) {
        *self.next_uri.lock().unwrap() = uri;
    }

    /// playbin's flags: pictures and text on or off.
    fn flags(&self, video: bool) -> Option<(u32, glib::Type)> {
        let flags = self.playbin.property_value("flags");
        let mut bits = flags.transform::<u32>().ok()?.get::<u32>().unwrap_or(0);
        if video {
            bits |= FLAG_VIDEO;
        } else {
            bits &= !FLAG_VIDEO;
        }
        if !video || self.selection.get() == SubSelection::Off {
            bits &= !FLAG_TEXT;
        } else {
            bits |= FLAG_TEXT;
        }
        Some((bits, flags.type_()))
    }

    fn apply_tracks(&self) {
        let audio = self.audio_track.get().filter(|a| *a >= 0 && *a < self.playbin.property::<i32>("n-audio"));
        let n_text: i32 = self.playbin.property("n-text");
        let text = text_track(self.selection.get(), self.file_text(), n_text);
        // Not while it stays paused: GStreamer's switch waits for the next piece of the new track, and a jump before
        // that never comes back (seen with GStreamer 1.28.10, each time).
        let now = self.will_play();
        self.tracks_wait.set(!now);
        let (audio, text) = if now { (audio, text) } else { (None, None) };
        if now {
            self.switched.set((audio, text));
        }
        // Only the tracks: playbin's flags are set when loading (changing them while it plays
        // rebuilds the sinks, which stalled the window).
        self.run(move |pb| {
            if let Some(a) = audio {
                pb.set_property("current-audio", a);
            }
            if let Some(t) = text {
                pb.set_property("current-text", t);
            }
        });
    }

    fn on_message(&self, msg: &gst::Message) {
        use gst::MessageView;
        match msg.view() {
            MessageView::Eos(_) => {
                self.state.borrow_mut().ended = true;
                self.changed();
            }
            MessageView::Error(err) => {
                let text = crate::media::shown_message(&err.error().to_string());
                tracing_lite::warn(&format!("playback error: {text} ({:?})", err.debug().map(|d| crate::media::shown_message(&d))));
                self.state.borrow_mut().error = Some(text);
                self.changed();
            }
            MessageView::StreamStart(_) => {
                if self.advanced.swap(false, Ordering::SeqCst) {
                    if let Some(h) = self.hand.borrow().as_ref() {
                        h.follows();
                    }
                    self.state.borrow_mut().advances += 1;
                    self.chapters.borrow_mut().clear();
                    self.names.take();
                    self.changed();
                }
            }
            MessageView::Toc(toc) => {
                let (toc, _) = toc.toc();
                let mut list = vec![];
                fn walk(entries: &[gst::TocEntry], out: &mut Vec<Chapter>) {
                    for e in entries {
                        if e.entry_type() == gst::TocEntryType::Chapter {
                            let start = e.start_stop_times().map(|(s, _)| s / 1_000_000).unwrap_or(0);
                            let title = e.tags().and_then(|t| t.get::<gst::tags::Title>().map(|v| v.get().to_string()));
                            out.push(Chapter { start_ms: start, title });
                        }
                        walk(&e.sub_entries(), out);
                    }
                }
                walk(&toc.entries(), &mut list);
                list.sort_by_key(|c| c.start_ms);
                if !list.is_empty() {
                    self.chapters.replace(list);
                    self.changed();
                }
            }
            MessageView::AsyncDone(_) => {
                if let Some((ms, _)) = self.starting.take() {
                    let (gate, speed) = (self.gate.clone(), self.state.borrow().speed);
                    self.run(move |_| {
                        let sent = gate.seek_subtitles(speed, ms);
                        super::diag::log("started", &format!("at={ms} subtitles_sent={sent}"));
                    });
                }
                if self.pending_seek.get().is_none() {
                    self.set_show_preroll(true);
                }
                if self.pending_tracks.replace(false) {
                    self.apply_tracks();
                }
                if let Some(ms) = self.pending_seek.take() {
                    if self.restart_at(ms) {
                        return;
                    }
                    self.set_show_preroll(true);
                    let speed = self.state.borrow().speed;
                    self.seek(speed, ms);
                    return;
                }
                self.state.borrow_mut().buffering = false;
                self.update_target();
                self.changed();
            }
            MessageView::Application(m) if m.structure().is_some_and(|s| s.name() == super::hwgate::START) => {
                let Some(ms) = self.pending_seek.take() else {
                    self.gate.open();
                    return;
                };
                self.starting.replace(self.hand.borrow().as_ref().map(|h| (ms, h.place.jump(ms))));
                // (Nothing from before the place gets through the gate. Paused, its picture is the only one that comes.)
                self.set_show_preroll(true);
                let (gate, speed) = (self.gate.clone(), self.state.borrow().speed);
                self.run(move |pb| {
                    gate.seek(pb, speed, ms);
                });
            }
            MessageView::Buffering(b) => {
                if self.is_live.get() {
                    return;
                }
                let pct = b.percent();
                self.buffering_pct.set(pct);
                self.state.borrow_mut().buffering = pct < 100;
                self.update_target();
                self.changed();
            }
            MessageView::StateChanged(sc) => {
                if sc.src().map(|s| s == &self.playbin).unwrap_or(false) {
                    if opened_again(sc.old(), sc.current()) && self.started.get() == self.load_gen.get() {
                        self.again();
                        return;
                    }
                    if sc.current() == gst::State::Playing {
                        self.state.borrow_mut().buffering = false;
                        if self.tracks_wait.get() {
                            self.apply_tracks();
                        }
                    }
                    if sc.pending() == gst::State::VoidPending && sc.current() >= gst::State::Paused {
                        self.update_target();
                    }
                    self.changed();
                }
            }
            MessageView::Tag(t) => {
                let tags = t.tags();
                let title = tags.get::<gst::tags::Title>().and_then(|v| crate::media::clean_name(v.get()));
                let station = tags.get::<gst::tags::Organization>().and_then(|v| crate::media::clean_name(v.get()));
                {
                    let mut n = self.names.borrow_mut();
                    if title.is_some() {
                        n.0 = title;
                    }
                    if station.is_some() {
                        n.1 = station;
                    }
                }
                self.changed();
            }
            MessageView::StreamCollection(_) => self.changed(),
            _ => {}
        }
    }

    /// Nothing keeps it from playing now.
    fn will_play(&self) -> bool {
        let s = self.state.borrow();
        s.play_when_ready && self.pending_seek.get().is_none() && (self.buffering_pct.get() >= 100 || self.is_live.get()) && !s.ended
    }

    /// Playing or paused as wanted (paused while buffering).
    fn update_target(&self) {
        let s = self.state.borrow().clone();
        if s.error.is_some() {
            return;
        }
        // Not before the start position is reached.
        let playing = self.will_play();
        let want = if playing { gst::State::Playing } else { gst::State::Paused };
        self.want_playing.store(playing, Ordering::SeqCst);
        let (_, cur, pending) = self.playbin.state(gst::ClockTime::ZERO);
        let heading = if pending == gst::State::VoidPending { cur } else { pending };
        // A change that is still queued decides with the newest wish when it runs.
        if heading == want && self.targets_queued.load(Ordering::SeqCst) == 0 {
            return;
        }
        self.targets_queued.fetch_add(1, Ordering::SeqCst);
        let wish = self.want_playing.clone();
        let queued = self.targets_queued.clone();
        self.run(move |pb| {
            queued.fetch_sub(1, Ordering::SeqCst);
            let want = if wish.load(Ordering::SeqCst) { gst::State::Playing } else { gst::State::Paused };
            let (_, cur, pending) = pb.state(gst::ClockTime::ZERO);
            let heading = if pending == gst::State::VoidPending { cur } else { pending };
            if heading != want && heading >= gst::State::Paused {
                let _ = pb.set_state(want);
            }
        });
    }

    pub fn play(&self) {
        {
            let mut s = self.state.borrow_mut();
            s.ended = false;
            s.play_when_ready = true;
        }
        self.update_target();
        self.changed();
    }

    pub fn pause(&self) {
        self.state.borrow_mut().play_when_ready = false;
        self.update_target();
        self.changed();
    }

    pub fn seek_to(&self, ms: i64) {
        let ms = ms.max(0);
        self.state.borrow_mut().ended = false;
        let (_, cur, _) = self.playbin.state(gst::ClockTime::ZERO);
        if cur < gst::State::Paused || self.pending_seek.get().is_some() {
            if self.req.borrow().as_ref().is_some_and(|r| r.video) {
                self.gate.late();
            }
            self.pending_seek.set(Some(ms));
            return;
        }
        if self.restart_at(ms) {
            return;
        }
        let speed = self.state.borrow().speed;
        self.seek(speed, ms);
        self.update_target();
        self.changed();
    }

    pub fn set_speed(&self, speed: f64) {
        self.state.borrow_mut().speed = speed;
        // Still starting: the start seek takes the speed along.
        if self.pending_seek.get().is_none() {
            // (While it plays, with the time since it was last heard; else it would go back a little.)
            let going = { let s = self.state.borrow(); s.play_when_ready && !s.buffering && !s.ended };
            let at = self.position(going);
            if let Some(ms) = at.filter(|ms| !self.restart_at(*ms)) {
                self.seek(speed, ms);
            }
        }
        self.changed();
    }

    /// A track was switched and playbin still says the one before, with the film paused by now (it comes with the next
    /// piece of the new one). A jump would never come back from there (seen with GStreamer 1.28.10, each time).
    /// (Films only: of songs the next one may be in already.)
    fn between_tracks(&self) -> bool {
        if !self.req.borrow().as_ref().is_some_and(|r| r.video) {
            return false;
        }
        let old = |name: &str, told: Option<i32>| told.is_some_and(|t| self.playbin.property::<i32>(name) != t);
        let (audio, text) = self.switched.get();
        let plays = self.will_play() && self.playbin.current_state() == gst::State::Playing;
        !plays && (old("current-audio", audio) || old("current-text", text))
    }

    /// Goes to `ms` by starting this file again there, when a flushing seek could hang its decoder
    /// (hwgate.rs); with the tracks and the speed as they are now.
    fn restart_at(&self, ms: i64) -> bool {
        if self.between_tracks() {
            self.load_at(ms);
            return true;
        }
        if !self.gate.risky() {
            return false;
        }
        if self.req.borrow().is_none() {
            return false;
        }
        // A small picture is decoded in software from here on (this video only: the next engine
        // sets the decoders' ranks again): its seeks are ordinary ones then, in a third of the time.
        if self.gate.small() {
            super::diag::log("decoder", "small picture: software from this seek on");
            set_hw_decoding(false);
        }
        self.load_at(ms);
        true
    }

    /// Loads what is there again, to go on at `ms` as it is now.
    fn load_at(&self, ms: i64) {
        let Some(req) = self.req.borrow().clone() else { return };
        let (paused, speed) = (!self.state.borrow().play_when_ready, self.state.borrow().speed);
        // At the very beginning too through the gate: it keeps the speed.
        self.load(LoadRequest { start_ms: ms.max(1), paused, audio_track: self.audio_track.get(), subtitle: self.selection.get(), ..req });
        self.state.borrow_mut().speed = speed;
    }

    /// Hand opened the film again because a seek didn't end. It knows nothing of the tracks and the gate: a
    /// film is loaded here at the place it was sent to. (A song may be the next one already, which Hand
    /// knows: only its track is set again.)
    fn again(&self) {
        super::diag::log("engine", "a seek didn't end: opened again");
        if self.req.borrow().as_ref().is_some_and(|r| r.video) {
            self.load_at(self.state().position_ms);
        } else {
            self.pending_tracks.set(true);
        }
    }

    fn tracks(&self, signal: &str, count: &str) -> Vec<TrackInfo> {
        let n: i32 = self.playbin.property(count);
        (0..n)
            .map(|i| {
                let tags = self.playbin.emit_by_name::<Option<gst::TagList>>(signal, &[&i]);
                let tags = tags.as_ref().map(|t| t.as_ref());
                let s = |f: &dyn Fn(&gst::TagListRef) -> Option<String>| tags.and_then(f).filter(|x| !x.trim().is_empty());
                TrackInfo {
                    index: i,
                    language: s(&|t| t.get::<gst::tags::LanguageCode>().map(|v| v.get().to_string())).or_else(|| s(&|t| t.get::<gst::tags::LanguageName>().map(|v| v.get().to_string()))),
                    title: s(&|t| t.get::<gst::tags::Title>().map(|v| v.get().to_string())),
                    codec: s(&|t| t.get::<gst::tags::AudioCodec>().map(|v| v.get().to_string()))
                        .or_else(|| s(&|t| t.get::<gst::tags::SubtitleCodec>().map(|v| v.get().to_string())))
                        .or_else(|| s(&|t| t.get::<gst::tags::VideoCodec>().map(|v| v.get().to_string())))
                        .or_else(|| s(&|t| t.get::<gst::tags::Codec>().map(|v| v.get().to_string()))),
                }
            })
            .collect()
    }

    pub fn audio_tracks(&self) -> Vec<TrackInfo> {
        self.tracks("get-audio-tags", "n-audio")
    }
    pub fn text_tracks(&self) -> Vec<TrackInfo> {
        self.tracks("get-text-tags", "n-text")
    }
    /// Which text track is the subtitle file's. (playbin lists it with the film's own ones, as the first; the name of
    /// the stream tells what it came from.)
    pub fn file_text(&self) -> Option<i32> {
        self.req.borrow().as_ref().and_then(|r| r.suburi.as_ref())?;
        let id = |signal: &str, i: i32| self.playbin.emit_by_name::<Option<gst::Pad>>(signal, &[&i]).and_then(|p| p.stream_id());
        let film = id("get-video-pad", 0).or_else(|| id("get-audio-pad", 0))?;
        (0..self.playbin.property::<i32>("n-text")).find(|i| id("get-text-pad", *i).is_some_and(|x| !same_source(&x, &film)))
    }
    pub fn video_tracks(&self) -> Vec<TrackInfo> {
        self.tracks("get-video-tags", "n-video")
    }
    pub fn current_audio(&self) -> i32 {
        // (Chosen, and not switched to yet: playbin still says the one before.)
        let chosen = self.audio_track.get().filter(|_| self.tracks_wait.get() || self.pending_tracks.get());
        chosen.unwrap_or_else(|| self.playbin.property("current-audio"))
    }
    pub fn subtitle(&self) -> SubSelection {
        self.selection.get()
    }

    pub fn chapters(&self) -> Vec<Chapter> {
        self.chapters.borrow().clone()
    }

    /// The picture's size as decoded (before the display aspect ratio).
    pub fn video_size(&self) -> Option<(i32, i32)> {
        let (w, h) = (self.paintable.intrinsic_width(), self.paintable.intrinsic_height());
        (w > 0 && h > 0).then_some((w, h))
    }

    pub fn select_audio(&self, track: i32) {
        self.audio_track.set(Some(track));
        self.apply_tracks();
    }

    /// What was loaded last (to load it again elsewhere or with other tracks).
    pub fn request(&self) -> Option<LoadRequest> {
        self.req.borrow().clone()
    }

    /// Another subtitle while subtitles show (turning them on or off loads again: see apply_tracks).
    pub fn select_subtitle(&self, sel: SubSelection) {
        self.selection.set(sel);
        self.apply_tracks();
    }

    /// Size (1 = normal) and colour (RGB) of text subtitles.
    pub fn set_subtitle_style(&self, scale: f64, rgb: u32) {
        self.style.set((scale, rgb));
        self.apply_style();
    }

    fn apply_style(&self) {
        let (scale, rgb) = self.style.get();
        let desc = format!("Sans Bold {}", (18.0 * scale).round().max(6.0));
        if self.playbin.find_property("subtitle-font-desc").is_some() {
            self.playbin.set_property("subtitle-font-desc", &desc);
        }
        let mut list = self.overlays.borrow_mut();
        list.retain(|w| w.upgrade().is_some());
        for w in list.iter() {
            if let Some(el) = w.upgrade() {
                if el.find_property("font-desc").is_some() {
                    el.set_property("font-desc", &desc);
                }
                if el.find_property("color").is_some() {
                    el.set_property("color", 0xFF00_0000u32 | rgb);
                }
                if el.find_property("draw-outline").is_some() {
                    el.set_property("draw-outline", true);
                }
            }
        }
    }

    /// Subtitles `ms` later (positive) or earlier.
    pub fn set_subtitle_delay(&self, ms: i64) {
        self.sub_delay_ms.set(ms);
        if self.playbin.find_property("text-offset").is_some() {
            self.playbin.set_property("text-offset", ms * 1_000_000);
        }
    }

    pub fn supports_subtitle_delay(&self) -> bool {
        self.playbin.find_property("text-offset").is_some()
    }

    /// Sound `ms` later (positive) or earlier than the picture.
    pub fn set_audio_delay(&self, ms: i64) {
        self.audio_delay_ms.set(ms);
        self.playbin.set_property("av-offset", ms * 1_000_000);
    }

    /// The equalizer: off (flat), or ten gains in dB, and the preamp in dB.
    pub fn set_equalizer(&self, on: bool, bands: &[f64], preamp_db: f64) {
        if let Some(eq) = &self.eq {
            for i in 0..10 {
                let g = if on { bands.get(i).copied().unwrap_or(0.0).clamp(-24.0, 12.0) } else { 0.0 };
                eq.set_property(&format!("band{i}"), g);
            }
        }
        if let Some(p) = &self.preamp {
            let gain = if on { 10f64.powf(preamp_db / 20.0) } else { 1.0 };
            p.set_property("volume", gain.clamp(0.0, 10.0));
        }
    }

    /// 0..=200 (percent; over 100 amplifies).
    pub fn volume(&self) -> i32 {
        let v: f64 = self.playbin.property("volume");
        (v.clamp(0.0, 2.0) * 100.0).round() as i32
    }
    pub fn set_volume(&self, v: i32) {
        self.playbin.set_property("volume", (v.clamp(0, 200) as f64) / 100.0);
    }
    pub fn muted(&self) -> bool {
        self.playbin.property("mute")
    }
    pub fn set_muted(&self, m: bool) {
        self.playbin.set_property("mute", m);
    }

    /// The picture on screen now as PNG (what the sink shows; else playbin converts its last frame).
    pub fn snapshot_png(&self) -> Option<Vec<u8>> {
        if let Some(tex) = self.paintable.current_image().downcast::<gdk::Texture>().ok() {
            if tex.width() > 1 {
                return Some(tex.save_to_png_bytes().to_vec());
            }
        }
        let caps = gst::Caps::builder("image/png").build();
        let sample = self.playbin.emit_by_name::<Option<gst::Sample>>("convert-sample", &[&caps])?;
        let buf = sample.buffer()?.map_readable().ok()?;
        Some(buf.as_slice().to_vec())
    }

    /// Stops for good: the engine's thread shuts the pipeline down once it's done with what was
    /// asked before, so a decoder that takes its time to stop never holds up the window.
    pub fn release(&self) {
        self._bus.replace(None);
        self.on_change.replace(None);
        *self.next_uri.lock().unwrap() = None;
        self.starting.take();
        self.hand.replace(None);
    }
}

/// The player went back to READY. A load of ours goes on to NULL at once, where the bus forgets that; so when it's
/// heard, Hand did it.
fn opened_again(old: gst::State, now: gst::State) -> bool {
    old == gst::State::Paused && now == gst::State::Ready
}

/// playbin's number for the chosen subtitles, with the subtitle file's own track at `file` between the film's.
fn text_track(sel: SubSelection, file: Option<i32>, count: i32) -> Option<i32> {
    match sel {
        SubSelection::Off => None,
        SubSelection::Track(i) => Some(if file.is_some_and(|f| f <= i) { i + 1 } else { i }).filter(|i| *i < count),
        SubSelection::External => file,
    }
}

/// Whether two streams come from the same file: "<file>/<stream>".
fn same_source(a: &str, b: &str) -> bool {
    a.split('/').next() == b.split('/').next()
}

fn set_flags(pb: &gst::Element, flags: Option<(u32, glib::Type)>) {
    if let Some(v) = flags.and_then(|(bits, ty)| glib::Value::from(bits).transform_with_type(ty).ok()) {
        pb.set_property_from_value("flags", &v);
    }
}

/// Small error type (no anyhow dependency).
pub mod anyhow_lite {
    #[derive(Debug)]
    pub struct Error(pub &'static str);
    impl std::fmt::Display for Error {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "{} is missing", self.0)
        }
    }
    pub type Result<T> = std::result::Result<T, Error>;
}

/// Warnings on stderr (REELCTRL_DEBUG=1 shows more).
pub mod tracing_lite {
    pub fn warn(msg: &str) {
        eprintln!("reelctrl: {msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subtitle_file_is_told_from_the_films_own_tracks() {
        // As GStreamer 1.28 names them.
        let film = "8a21/001:13182780647623627719";
        assert!(same_source("8a21/004:14887610236781224660", film));
        assert!(!same_source("3471eaee15cc4911da326c12", film));
        assert!(!same_source("3471eaee15cc4911da326c12", "c1d17dfef57ff1e28364/001"));
        // The film's second track, without the file, with it as the first, and as the last.
        let own = SubSelection::Track(1);
        assert_eq!(text_track(own, None, 2), Some(1));
        assert_eq!(text_track(own, Some(0), 3), Some(2));
        assert_eq!(text_track(own, Some(2), 3), Some(1));
        assert_eq!(text_track(own, Some(0), 2), None);
        assert_eq!(text_track(SubSelection::External, Some(0), 3), Some(0));
        assert_eq!(text_track(SubSelection::External, None, 2), None);
        assert_eq!(text_track(SubSelection::Off, Some(0), 3), None);
    }

    #[test]
    fn only_a_reopening_is_heard_as_one() {
        let parts = || {
            gst::init().ok()?;
            let line = gst::Pipeline::new();
            let (src, out) = (gst::ElementFactory::make("fakesrc").build().ok()?, gst::ElementFactory::make("fakesink").build().ok()?);
            line.add_many([&src, &out]).ok()?;
            src.link(&out).ok()?;
            Some(line)
        };
        let Some(line) = parts() else {
            eprintln!("not run: no fakesrc here");
            return;
        };
        let bus = line.bus().unwrap();
        let heard = || {
            let mut n = 0;
            while let Some(m) = bus.pop() {
                if let gst::MessageView::StateChanged(s) = m.view() {
                    n += (s.src().is_some_and(|x| x == &line) && opened_again(s.old(), s.current())) as u32;
                }
            }
            n
        };
        let to = |s: gst::State| {
            line.set_state(s).unwrap();
            line.state(gst::ClockTime::from_seconds(5)).0.unwrap();
        };
        // Started, played, stopped for the next load, started again.
        for s in [gst::State::Paused, gst::State::Playing, gst::State::Null, gst::State::Paused, gst::State::Playing] {
            to(s);
        }
        assert_eq!(heard(), 0);
        // Hand's way.
        to(gst::State::Ready);
        to(gst::State::Paused);
        assert_eq!(heard(), 1);
        // The load that follows leaves nothing behind.
        to(gst::State::Ready);
        to(gst::State::Null);
        assert_eq!(heard(), 0);
        to(gst::State::Null);
    }
}
