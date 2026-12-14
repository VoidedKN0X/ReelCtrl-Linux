# ReelCtrl for Linux phones

**A native video and music player for postmarketOS / Phosh, in the Ctrl series: your videos and music,
network streams and shares, with the gestures, subtitles, equalizer and background playback you know from
VLC on Android.**

ReelCtrl is written in Rust with GTK4/libadwaita and plays through GStreamer. It has no Android original:
it replaces VLC on a Linux phone. It works fully offline and only goes online for the streams and network
places you open. English, Dutch, French and German, following the phone's language.

## Features

**Videos**
- Every video in your Videos folder and the folders you add, as a grid of thumbnails or a list, or grouped
  by folder; sorted by name, date, length or size (either way round); search.
- Thumbnails from the shared thumbnail store (`~/.cache/thumbnails`, made with GStreamer when missing),
  each with its length, a bar of how far you got, and a mark once watched.
- **Continue watching** at the top, and **resume where you left off** (with "Start over" for a moment
  after it resumed). Mark as played or unplayed.
- Each video's menu: play, play from the start, play as audio, play next, add to the queue or a
  playlist, information (file, size, length, picture size, codecs, decoders in use), move to the
  wastebasket.

**Music**
- Your Music folder (and added folders) by **artist, album, song or genre**, with the tags (title,
  artist, album artist, album, track and disc number, year, genre) and **album art** (embedded, or
  cover.jpg / folder.png next to the music); search, sort songs, Shuffle all.
- Artist, album and genre pages with Play and Shuffle; albums play in track order, without gaps
  (the next song is handed over before the current one ends).
- **Background playback**: the mini player floats above the tabs, **Now playing** has the art, seek bar,
  shuffle, previous/next, repeat (off/all/one), queue, equalizer and options. Closing the window while
  music plays only hides it.
- **Media controls on Phosh's lock screen** and in quick settings, and for Bluetooth headsets, through
  MPRIS (title, artist, album, art, play/pause, previous, next, seek, shuffle, repeat, speed, volume).
- Long audio (audio books, podcasts of 10 minutes or more) resumes where you left off.

**The player**
- Full screen and always dark. **Gestures**: swipe up and down on the left for **brightness** (the
  screen's own backlight through logind, put back when you leave; the picture is dimmed when there's no
  backlight to set), on the right for **volume** (up to 200 % when you allow it), sideways to **seek**,
  **double-tap** a side to jump 5/10/20/30 s, double-tap the middle to pause, **pinch to zoom** and move
  with two fingers. Every gesture can be turned off.
- **Lock the controls** (nothing reacts until you tap the lock again).
- **Aspect ratio**: best fit, fill the screen (cropped), stretch, 16:9, 4:3, 2.35:1, 1:1, original size.
- **Speed** 0.25× to 4× (presets and 0.05 steps), with the pitch kept.
- **A-B repeat**, **jump to a time**, **chapters** (from the file, with previous/next chapter),
  **sleep timer** (minutes, or at the end of this item), repeat and shuffle, previous and next.
- **Subtitles**: embedded tracks and subtitle files (.srt, .ass/.ssa, .vtt and more), loaded
  automatically when they sit next to the video with the same name (film.srt, film.en.srt), or added
  from anywhere; size, colour and **subtitle delay**. **Audio track** selection and **audio delay**.
  Preferred subtitle and audio languages.
- **Equalizer** (GStreamer's 10-band equalizer) with 18 presets and a **preamp**.
- **Screenshot** of the picture into Pictures/ReelCtrl.
- **Play as audio**: a video carries on with the sound only, with the mini player and lock-screen
  controls; optionally whenever you leave the player.
- **Keeps the screen awake** while a video plays (and the phone awake while anything plays).
- The engine is JellyCtrl's: state changes and seeks on its own thread (never the window's), the phone's
  **hardware decoder** for H.264 and HEVC with a **software fallback** (when a hardware decoder fails or
  gets stuck, the same spot plays again in software), a 30 s buffer for streams, and a **watchdog** that
  never leaves an endless spinner. A technical log (no names, addresses or titles) is kept in
  `~/.local/state/reelctrl/playback.log`.

**Streams, network shares, files**
- **Open a network stream**: http and https files, **HLS** (.m3u8) and **DASH** (.mpd), **RTSP** and
  RTMP, internet radio; recent streams to tap again.
- **Browse**: the phone's folders (Videos, Music, Downloads, added folders, all files, SD cards and USB
  sticks) and **network places through GVfs**: Windows shares (smb://), WebDAV (dav://, davs://), SFTP,
  FTP and NFS, mounted when needed (passwords asked by GTK and kept in the keyring if you want). Tapping
  a file plays its folder from there; any local folder can be added to the library.
- **Open a file** (or several) from anywhere, including M3U/M3U8 and PLS playlists.
- **Default app for videos and music** (Settings > Default apps, set through GIO as GNOME Settings does);
  the desktop entry also opens rtsp:// and rtmp:// links and playlists, and has shortcuts for a network
  stream, music and history.

**Playlists and queue**
- Playlists made here, from the queue ("Save as playlist"), or imported from M3U/PLS; play or shuffle,
  move and remove items, rename, delete, save as an M3U file.
- The queue: tap to play, move up or down, play next, remove.
- **History** of what you played, with positions; clear it or turn it off.

**Ctrl series**
- The Ctrl Tonal look in ReelCtrl's fuchsia (#E879F9), or **Colour from wallpaper** (the phone's accent
  colour, on by default); theme System, Light, Dark or Pure black; Reduce transparency; the floating
  tab bar; light vibrations on taps (feedbackd).
- **App lock**: an app PIN (PBKDF2, 600,000 rounds, the key kept in gnome-keyring) and **fingerprint**
  unlock through fprintd; lock again after a chosen time away. Music keeps playing while ReelCtrl is
  locked.
- **Back up and restore** the settings as a JSON file (never the PIN, history, positions or playlists).
- You page with the library's size, History, Settings and About.

## Install

On the phone (postmarketOS / Alpine edge, aarch64):

```sh
sudo apk add gtk4.0 libadwaita gnome-keyring gst-plugins-base gst-plugins-good gst-plugins-bad \
    gst-plugins-ugly gst-libav gst-plugins-rs-gtk4
tar xzf ReelCtrl-Linux-1.0.0-aarch64-alpine.tar.gz && cd ReelCtrl-Linux-1.0.0-aarch64-alpine
sh install.sh
```

Optional: `gvfs-smb`, `gvfs-dav`, `gvfs-nfs` for network places, `fprintd` for fingerprint unlock.
`install.sh` installs into `~/.local` (no root) and never stops a ReelCtrl that's running.

## Build

Cross-compiled on a PC for `aarch64-unknown-linux-musl` against an Alpine sysroot (never built on the phone):

```sh
sh scripts/make-sysroot.sh            # once: ~/.cache/chatctrl-linux/sysroot-aarch64
sh scripts/build-phone.sh --release   # target/aarch64-unknown-linux-musl/release/reelctrl
sh scripts/make-release.sh            # the release tarball
PHONE=user@phone sh scripts/install-phone.sh
cargo test                            # on the PC
```

`python3 -I scripts/i18n.py` builds the translation tables from `data/i18n/manual-*.json` (0 missing),
`python3 -I scripts/make-icon.py data/icons/com.vknxworks.ReelCtrl.png` draws the app icon and
`sh scripts/gresource.sh` lists the bundled CSS and icons.

**Testing**: `REELCTRL_TEST=1` runs a separate instance (`com.vknxworks.ReelCtrl.Test`, its own keyring
items and MPRIS name `org.mpris.MediaPlayer2.reelctrl.test`); point `HOME` and the `XDG_*` folders at a
temporary folder too. `REELCTRL_TAB=videos|audio|browse|playlists` and `REELCTRL_PAGE=` (several steps
with commas: `you`, `settings`, `settings:middle`, `settings:end`, `folders`, `history`, `stream`,
`equalizer`, `nowplaying`, `queue`, `back`, `tab:<name>`, `album:<n>`, `playlist:<n>`, `info:<n>`,
`browse:<folder>`, `play:<n>`, `song:<n>`, `lockon`, `lockoff`) open screens; `REELCTRL_PLAYER_SHEET=
tracks|options|chapters|info|lock`, `REELCTRL_PIN`, `REELCTRL_LANG`, `REELCTRL_THEME`; in a test instance
`REELCTRL_TEST_DO="6:speed=1.5,8:screenshot,10:state"` runs player actions (speed, audio, sub, subdelay,
audiodelay, ab, sleep, sleepend, aspect, seek, next, prev, pause, play, repeat, shuffle, eq, volume,
brightness, audioonly, video, stop) and prints the player's state, `REELCTRL_TEST_SEEKS` and
`REELCTRL_TEST_HANG` exercise seeking and the watchdog, `REELCTRL_HW_DECODE=0` decodes in software.
Tested with synthetic media made with ffmpeg (H.264, HEVC with two audio tracks and two subtitle tracks
and chapters, VP9 with external SRT/VTT, AV1, MPEG-2, tagged MP3/FLAC/Opus/Vorbis/AAC with and without
covers, HLS and DASH from a local server).

## Licence

GPL-3.0-only.

## What can't exist on Phosh

**Picture-in-picture**: Wayland has no floating always-on-top windows for apps, and Phosh shows one app
at a time, so a video can't keep playing in a small window over other apps; "Play as audio" (or "Keep
playing in the background") carries the sound on instead. **Casting** (Chromecast, DLNA/UPnP renderers):
left out on purpose; ReelCtrl doesn't send anything to other devices. **Discovering shares on the local
network** (VLC's automatic SMB/UPnP list) isn't offered: you add network places by address and GVfs opens
them. **Locking the screen orientation for the player**: Phosh decides the rotation for the whole phone
(its auto-rotate switch); apps can't lock it per window. **The system volume**: the right-side swipe sets
ReelCtrl's own stream volume (what the phone's mixer shows for ReelCtrl), not the master volume.
**Brightness only while the player shows**: Android gives an app a per-window brightness; on Linux the
backlight is the whole screen's, so ReelCtrl sets it through logind and puts it back when you leave the
player. **Hiding from screenshots and recent apps** and **Android's per-app language** don't exist on
Wayland/Phosh; ReelCtrl follows the phone's language. **Themed (monochrome) launcher icons** don't exist
in Phosh. **Wallpaper colours**: Phosh offers one accent colour rather than a palette taken from the
wallpaper, so "Colour from wallpaper" works the tones out from that accent. **The blur under the tab
bar**: GTK can't blur what lies under a widget, so the bar is see-through without the blur.
