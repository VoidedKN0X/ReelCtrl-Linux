# Developing ReelCtrl for Linux

Notes for building and testing ReelCtrl. For what the app does and how to install it, see
[README.md](README.md).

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

**Testing**: the hooks below exist only in builds with the `testhooks` cargo feature (off by default,
never in a release): `sh scripts/build-phone.sh --release --features testhooks`. `REELCTRL_TEST=1` runs a separate instance (`com.vknxworks.ReelCtrl.Test`, its own keyring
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

`REELCTRL_TEST_FRAMES=12` scrolls the visible list for 4 s after 12 s and prints the frame times
(`CTRL_BLUR=0` turns the blur behind the tab bar off, `CTRL_BLUR_RADIUS=<px>` changes its radius).

`CTRL_FONT_SCALE=1.25` scales every text as the phone's text size setting would (GtkSettings gtk-xft-dpi), for
checking layouts with large text.

### Long runs and large text (test builds)

`REELCTRL_TEST_SOAK=5` goes back to the first screen and opens the next tab or screen every 5 s, round and
round (`REELCTRL_TEST_SOAK_ONLY=a,b` only those steps; `blank` is a plain page to compare with), to watch
memory, threads and file descriptors over long runs. `REELCTRL_TEST_FONT=1.25` or `CTRL_FONT_SCALE=1.25` scales
text like the system's text size and prints `TEST overflow` lines for anything wider than the window.
`CTRL_TEST_RELEASE=1` reports whether closed screens are freed (release.rs; `=0` keeps their handlers).
Run these in a private headless phoc (WLR_BACKENDS=headless, temp HOME/XDG, private D-Bus, throwaway keyring).

## Releases

Releases are built by GitHub Actions, not on the PC (`.github/workflows/ci.yml`): bump `version` in
`Cargo.toml`, write the release note as the commit message's body, push to main. The tests run first;
then `scripts/make-release.sh` builds the tarball natively on aarch64 in Alpine edge, and the release is
published with the tarball, its SHA-256 and a build attestation.
