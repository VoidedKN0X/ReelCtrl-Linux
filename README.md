# ReelCtrl for Linux phones

[![Tests](https://github.com/VoidedKN0X/ReelCtrl-Linux/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/VoidedKN0X/ReelCtrl-Linux/actions/workflows/ci.yml) [![Latest release](https://img.shields.io/github/v/release/VoidedKN0X/ReelCtrl-Linux?label=release)](https://github.com/VoidedKN0X/ReelCtrl-Linux/releases/latest) [![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

**A native video and music player for postmarketOS / Phosh, in the Ctrl series: your videos and music,
network streams and shares, with the gestures, subtitles, equalizer and background playback you know from
VLC on Android.**

ReelCtrl is written in Rust with GTK4/libadwaita and plays through GStreamer. It has no Android original:
it replaces VLC on a Linux phone. It works fully offline and only goes online for the streams and network
places you open. English, Dutch, French and German, following the phone's language.

## Screenshots

<p><img src="data/screenshots/1-videos.png" width="200" alt="Your videos"> <img src="data/screenshots/2-album.png" width="200" alt="Music by album"> <img src="data/screenshots/3-now-playing.png" width="200" alt="Now playing"></p>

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
- **Subtitles**: embedded tracks and subtitle files (.srt, .vtt, .ass/.ssa and more; of separate
  .ass/.ssa files the words, without their styles and places), loaded automatically
  when they sit next to the video with the same name (film.srt, film.en.srt), or added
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
  never leaves an endless spinner. With **Save playback diagnostics** on (Settings, off by default) a
  small technical log (no names, addresses or titles) is kept in `~/.local/state/reelctrl/playback.log`;
  **Save the log to a file** puts it where you can attach it to a bug report, and turning the switch off deletes it.

**Streams, network shares, files**
- **Open a network stream**: http and https files, **HLS** (.m3u8) and **DASH** (.mpd), **RTSP** and
  RTMP, internet radio (the station and the song now); recent streams to tap again, by the name the
  stream gives itself.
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
  unlock through fprintd; lock again after a chosen time away, and when the phone locks its screen
  or goes to sleep (not while something plays). Music keeps playing while ReelCtrl is locked. The
  lock stays on when its file is deleted, and the wait after wrong PINs can't be reset that way.
  "Forgot PIN?" asks for your phone's own password before it resets the lock.
- **Back up and restore** the settings as a JSON file (never the PIN, history, positions or playlists).
- You page with the library's size, History, Settings and About.

## Install

**With apk (recommended).** Add the [Ctrl apk repository](https://github.com/VoidedKN0X/ctrl-apk) to the phone once (three commands, in its README), then:

```sh
sudo apk add reelctrl
```

It installs in `/usr` with everything it needs, and updates with the rest of the system (`sudo apk upgrade`, or GNOME Software's updates).

**Or by hand, from a release:**

On the phone (postmarketOS / Alpine edge, aarch64):

```sh
sudo apk add gtk4.0 libadwaita gnome-keyring gst-plugins-base gst-plugins-good gst-plugins-bad \
    gst-plugins-ugly gst-libav gst-plugins-rs-gtk4
tar xzf ReelCtrl-Linux-<version>-aarch64-alpine.tar.gz && cd ReelCtrl-Linux-<version>-aarch64-alpine
sh install.sh
```

Optional: `gvfs-smb`, `gvfs-dav`, `gvfs-nfs` for network places, `fprintd` for fingerprint unlock.
`install.sh` installs into `~/.local` (no root) and never stops a ReelCtrl that's running.

## Built by GitHub

**Built by GitHub, not on a personal computer.** Releases are built by [GitHub Actions](.github/workflows/ci.yml)
from the code in this repository, natively on aarch64 in Alpine edge, after the tests pass; the job that
builds has no secrets and the job that publishes runs none of the app's code.

**Check a download.** Compare `sha256sum ReelCtrl-Linux-<version>-aarch64-alpine.tar.gz` with the SHA-256 in
the release notes, and check where it was built with the [GitHub CLI](https://cli.github.com/):
`gh attestation verify ReelCtrl-Linux-<version>-aarch64-alpine.tar.gz -R VoidedKN0X/ReelCtrl-Linux --signer-workflow VoidedKN0X/ctrl-apk/.github/workflows/app-release.yml`
(the release workflow is shared by all Ctrl apps and lives in the Ctrl apk repository).

## Privacy

ReelCtrl has no server of its own and no analytics. It only talks to:

- **the streams and network places you open**

Everything else works offline. The links on the You page open in your browser, only when you tap them.

## Security

Found a security problem? Please don't open a public issue: [report it privately](https://github.com/VoidedKN0X/ReelCtrl-Linux/security/advisories/new). [SECURITY.md](SECURITY.md) says what counts, which versions get fixes and how releases are built and protected.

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
wallpaper, so "Colour from wallpaper" works the tones out from that accent.

## Building

See [DEVELOPMENT.md](DEVELOPMENT.md) for building from source.

## Support the project

ReelCtrl is free and open source. If it's useful to you, you can support development on [GitHub Sponsors](https://github.com/sponsors/VoidedKN0X). Bugs and ideas are welcome in the [issue tracker](https://github.com/VoidedKN0X/ReelCtrl-Linux/issues). Starring the repo helps too.

## The Ctrl series

Native apps for self-hosted services and everyday tools, all with the same design. Most of them exist for Android and for Linux phones (postmarketOS / Phosh). The Android apps install from their Releases page or the [CtrlF-Droid](https://github.com/VoidedKN0X/CtrlF-Droid) F-Droid repo, the Linux apps with apk from the [Ctrl apk repository](https://github.com/VoidedKN0X/ctrl-apk).

| App | What it's for | Android | Linux |
| --- | --- | --- | --- |
| AdCtrl | Control your AdGuard Home DNS server | [AdCtrl](https://github.com/VoidedKN0X/AdCtrl) | [AdCtrl-Linux](https://github.com/VoidedKN0X/AdCtrl-Linux) |
| ArrCtrl | Radarr, Sonarr, Prowlarr, Bazarr, qBittorrent, autobrr and Cleanuparr in one app | [ArrCtrl](https://github.com/VoidedKN0X/ArrCtrl) | [ArrCtrl-Linux](https://github.com/VoidedKN0X/ArrCtrl-Linux) |
| AskCtrl | Chat with Claude, OpenAI and your own AI servers, with your own keys | [AskCtrl](https://github.com/VoidedKN0X/AskCtrl) | [AskCtrl-Linux](https://github.com/VoidedKN0X/AskCtrl-Linux) |
| AuthCtrl | Offline two-factor authenticator with an encrypted vault | [AuthCtrl](https://github.com/VoidedKN0X/AuthCtrl) | [AuthCtrl-Linux](https://github.com/VoidedKN0X/AuthCtrl-Linux) |
| BeamCtrl | TV remote for phones with an IR blaster | [BeamCtrl](https://github.com/VoidedKN0X/BeamCtrl) | – |
| BinCtrl | Waste collection calendar for Belgium, with reminders | [BinCtrl](https://github.com/VoidedKN0X/BinCtrl) | [BinCtrl-Linux](https://github.com/VoidedKN0X/BinCtrl-Linux) |
| CallCtrl | Phone app: dialer, call history and in-call screen | [CallCtrl](https://github.com/VoidedKN0X/CallCtrl) | – |
| CameraCtrl | Private camera with RAW (DNG) on every lens | [CameraCtrl](https://github.com/VoidedKN0X/CameraCtrl) | [CameraCtrl-Linux](https://github.com/VoidedKN0X/CameraCtrl-Linux) |
| ChatCtrl | Matrix chat client for matrix.org and self-hosted Synapse | [ChatCtrl](https://github.com/VoidedKN0X/ChatCtrl) | [ChatCtrl-Linux](https://github.com/VoidedKN0X/ChatCtrl-Linux) |
| ClockCtrl | Alarms, timers, stopwatch and world clock | [ClockCtrl](https://github.com/VoidedKN0X/ClockCtrl) | [ClockCtrl-Linux](https://github.com/VoidedKN0X/ClockCtrl-Linux) |
| ContactCtrl | Contacts: browse, edit, import and export | [ContactCtrl](https://github.com/VoidedKN0X/ContactCtrl) | – |
| CordCtrl | Unofficial, native Discord client | [CordCtrl](https://github.com/VoidedKN0X/CordCtrl) | [CordCtrl-Linux](https://github.com/VoidedKN0X/CordCtrl-Linux) |
| CraftyCtrl | Manage Minecraft servers on Crafty Controller | [CraftyCtrl](https://github.com/VoidedKN0X/CraftyCtrl) | [CraftyCtrl-Linux](https://github.com/VoidedKN0X/CraftyCtrl-Linux) |
| DateCtrl | Calendar for the calendars on your phone and your accounts | [DateCtrl](https://github.com/VoidedKN0X/DateCtrl) | [DateCtrl-Linux](https://github.com/VoidedKN0X/DateCtrl-Linux) |
| DiagCtrl | Offline phone tests and reports | [DiagCtrl](https://github.com/VoidedKN0X/DiagCtrl) | – |
| DocCtrl | Private, offline viewer for PDFs, e-books and comics | [DocCtrl](https://github.com/VoidedKN0X/DocCtrl) | [DocCtrl-Linux](https://github.com/VoidedKN0X/DocCtrl-Linux) |
| FilesCtrl | File manager with NFS, SMB, SFTP, FTP and WebDAV | [FilesCtrl](https://github.com/VoidedKN0X/FilesCtrl) | [FilesCtrl-Linux](https://github.com/VoidedKN0X/FilesCtrl-Linux) |
| FluxCtrl | Native Fluxer chat client with voice and video calls | [FluxCtrl](https://github.com/VoidedKN0X/FluxCtrl) | [FluxCtrl-Linux](https://github.com/VoidedKN0X/FluxCtrl-Linux) |
| FrigateCtrl | Watch and review your Frigate NVR cameras | [FrigateCtrl](https://github.com/VoidedKN0X/FrigateCtrl) | [FrigateCtrl-Linux](https://github.com/VoidedKN0X/FrigateCtrl-Linux) |
| GalleryCtrl | Private, offline gallery with an encrypted vault | [GalleryCtrl](https://github.com/VoidedKN0X/GalleryCtrl) | [GalleryCtrl-Linux](https://github.com/VoidedKN0X/GalleryCtrl-Linux) |
| HomeCtrl | Native app for your Home Assistant | [HomeCtrl](https://github.com/VoidedKN0X/HomeCtrl) | [HomeCtrl-Linux](https://github.com/VoidedKN0X/HomeCtrl-Linux) |
| ImmichCtrl | Photos and backup for your Immich server | [ImmichCtrl](https://github.com/VoidedKN0X/ImmichCtrl) | [ImmichCtrl-Linux](https://github.com/VoidedKN0X/ImmichCtrl-Linux) |
| JellyCtrl | Movies, shows, music and Live TV from Jellyfin | [JellyCtrl](https://github.com/VoidedKN0X/JellyCtrl) | [JellyCtrl-Linux](https://github.com/VoidedKN0X/JellyCtrl-Linux) |
| LijnCtrl | Live De Lijn bus and tram departures | [LijnCtrl](https://github.com/VoidedKN0X/LijnCtrl) | [LijnCtrl-Linux](https://github.com/VoidedKN0X/LijnCtrl-Linux) |
| LinkCtrl | Connect your phone and computer (KDE Connect) | [LinkCtrl](https://github.com/VoidedKN0X/LinkCtrl) | [LinkCtrl-Linux](https://github.com/VoidedKN0X/LinkCtrl-Linux) |
| LumenCtrl | Private, offline photo and video editor | [LumenCtrl](https://github.com/VoidedKN0X/LumenCtrl) | [LumenCtrl-Linux](https://github.com/VoidedKN0X/LumenCtrl-Linux) |
| MailCtrl | Email for Gmail and Proton Mail | [MailCtrl](https://github.com/VoidedKN0X/MailCtrl) | [MailCtrl-Linux](https://github.com/VoidedKN0X/MailCtrl-Linux) |
| MapsCtrl | Private, offline maps and navigation | [MapsCtrl](https://github.com/VoidedKN0X/MapsCtrl) | [MapsCtrl-Linux](https://github.com/VoidedKN0X/MapsCtrl-Linux) |
| MemoCtrl | Notes on your Memos server | [MemoCtrl](https://github.com/VoidedKN0X/MemoCtrl) | [MemoCtrl-Linux](https://github.com/VoidedKN0X/MemoCtrl-Linux) |
| NaviCtrl | Music player for Navidrome servers | [NaviCtrl](https://github.com/VoidedKN0X/NaviCtrl) | [NaviCtrl-Linux](https://github.com/VoidedKN0X/NaviCtrl-Linux) |
| NtfyCtrl | Shared ntfy push service for the Ctrl apps, with topics and history | – | [NtfyCtrl-Linux](https://github.com/VoidedKN0X/NtfyCtrl-Linux) |
| PaperCtrl | Scan and browse documents on Paperless-ngx | [PaperCtrl](https://github.com/VoidedKN0X/PaperCtrl) | [PaperCtrl-Linux](https://github.com/VoidedKN0X/PaperCtrl-Linux) |
| PrintCtrl | Bambu Lab printers through Bambuddy, and Spoolman spools | [PrintCtrl](https://github.com/VoidedKN0X/PrintCtrl) | [PrintCtrl-Linux](https://github.com/VoidedKN0X/PrintCtrl-Linux) |
| ProxCtrl | Manage your Proxmox VE server | [ProxCtrl](https://github.com/VoidedKN0X/ProxCtrl) | [ProxCtrl-Linux](https://github.com/VoidedKN0X/ProxCtrl-Linux) |
| RecorderCtrl | Private, offline voice recorder | [RecorderCtrl](https://github.com/VoidedKN0X/RecorderCtrl) | [RecorderCtrl-Linux](https://github.com/VoidedKN0X/RecorderCtrl-Linux) |
| **ReelCtrl** (this app) | Video and music player for the files on your phone and network streams | [ReelCtrl](https://github.com/VoidedKN0X/ReelCtrl) | [ReelCtrl-Linux](https://github.com/VoidedKN0X/ReelCtrl-Linux) |
| RideCtrl | Offline maintenance, fuel and mod log for your vehicles | [RideCtrl](https://github.com/VoidedKN0X/RideCtrl) | [RideCtrl-Linux](https://github.com/VoidedKN0X/RideCtrl-Linux) |
| SeerrCtrl | Request movies and shows on Seerr / Jellyseerr | [SeerrCtrl](https://github.com/VoidedKN0X/SeerrCtrl) | [SeerrCtrl-Linux](https://github.com/VoidedKN0X/SeerrCtrl-Linux) |
| SendCtrl | Send files and text to nearby devices with LocalSend | [SendCtrl](https://github.com/VoidedKN0X/SendCtrl) | [SendCtrl-Linux](https://github.com/VoidedKN0X/SendCtrl-Linux) |
| ShutterCtrl | Remote control and photo transfer for Canon cameras | [ShutterCtrl](https://github.com/VoidedKN0X/ShutterCtrl) | – |
| SkyCtrl | Weather, air quality, pollen and warnings for your places | [SkyCtrl](https://github.com/VoidedKN0X/SkyCtrl) | [SkyCtrl-Linux](https://github.com/VoidedKN0X/SkyCtrl-Linux) |
| SoundCtrl | JBL headphones and speakers, without the account | [SoundCtrl](https://github.com/VoidedKN0X/SoundCtrl) | – |
| SumCtrl | Offline calculator, unit converter and work tools | [SumCtrl](https://github.com/VoidedKN0X/SumCtrl) | [SumCtrl-Linux](https://github.com/VoidedKN0X/SumCtrl-Linux) |
| SynapseCtrl | Administer your Matrix Synapse server | [SynapseCtrl](https://github.com/VoidedKN0X/SynapseCtrl) | [SynapseCtrl-Linux](https://github.com/VoidedKN0X/SynapseCtrl-Linux) |
| TalkCtrl | Cardo intercom settings, radio and updates | [TalkCtrl](https://github.com/VoidedKN0X/TalkCtrl) | – |
| TapoCtrl | Tapo plugs, bulbs and cameras on your home network | [TapoCtrl](https://github.com/VoidedKN0X/TapoCtrl) | [TapoCtrl-Linux](https://github.com/VoidedKN0X/TapoCtrl-Linux) |
| TextCtrl | Private SMS and MMS messaging | [TextCtrl](https://github.com/VoidedKN0X/TextCtrl) | – |
| TrueCtrl | Monitor and manage your TrueNAS server | [TrueCtrl](https://github.com/VoidedKN0X/TrueCtrl) | [TrueCtrl-Linux](https://github.com/VoidedKN0X/TrueCtrl-Linux) |
| TubeCtrl | YouTube without ads, with SponsorBlock, Return YouTube Dislike and DeArrow | [TubeCtrl](https://github.com/VoidedKN0X/TubeCtrl) | [TubeCtrl-Linux](https://github.com/VoidedKN0X/TubeCtrl-Linux) |
| VaultCtrl | Bitwarden and Vaultwarden password manager | [VaultCtrl](https://github.com/VoidedKN0X/VaultCtrl) | [VaultCtrl-Linux](https://github.com/VoidedKN0X/VaultCtrl-Linux) |
| WakeCtrl | Keep the screen awake, per app or while charging | [WakeCtrl](https://github.com/VoidedKN0X/WakeCtrl) | – |
| WrtCtrl | Manage your OpenWrt router | [WrtCtrl](https://github.com/VoidedKN0X/WrtCtrl) | [WrtCtrl-Linux](https://github.com/VoidedKN0X/WrtCtrl-Linux) |

## License

GPL-3.0-only.
