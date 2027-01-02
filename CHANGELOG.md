# Changelog

What changed in each release of ReelCtrl for Linux, newest first. Every release on the [Releases page](https://github.com/VoidedKN0X/ReelCtrl-Linux/releases) has the same notes, with the download and its SHA-256.

This file follows the release list in the app's AppStream metadata (`data/com.vknxworks.ReelCtrl.metainfo.xml`), which is what GNOME Software shows.

## v1.0.30 (2027-01-02)

**Fixed:** scrolling with a finger that began on a slider no longer changes it on the way: the preamp in the equalizer and the place on the "now playing" page.

**Improved:** With the phone on its side and the keyboard open, a long title takes one line instead of two, and the field you type in stays in sight in a few more cases.

**Under the hood:** the libraries for the connection to the keyring are up to date.

## v1.0.29 (2027-01-01)

**Fixed:** **A playlist or network place without a name can't be saved by mistake.** With an empty field the window closed without a word and nothing was saved. Now the button waits until there is a text.

- The sound settings write 1,5 dB and 0,5 s with a comma in Dutch, French and German.
- Long German words break where a syllable ends.
- A file read at the very moment it is saved for the first time no longer counts as damaged.


Tested on a PC in the phone's system (PIN after a damaged and a missing lock file, locked starts from cold, all pages in German with larger text, a queue saved as a playlist with and without a name). On a Fairphone 6: the update from 1.0.28 with a PIN, a wrong and the right one, locked again when covered. Not tried: the name window of a network place itself.

## v1.0.28 (2026-12-31)

**Fixed:** **Jumping in films the phone's video decoder can't jump in.** In some films a jump to another place gave an error or left the picture standing: VP9 films, 4K films in HEVC, and many small H.264 films from the web. ReelCtrl now starts such a film again at the new place, which takes a moment longer and plays on.

- "Jump to time" says so when what you typed is no time. Before, it did nothing.
- The app could, rarely, close by itself while a window to choose or save a file closed (a fault in GTK). It no longer does.

Tested on a Fairphone 6: a VP9 film, a 4K film in HEVC and a small H.264 film, each with four jumps forward and back, all played on; the update from 1.0.27 with a PIN, a wrong and the right PIN, and locking again. On a PC with the phone's system: every setting changed and kept after ending the app, a queue saved as a playlist and written as an M3U file, the log saved, "Jump to time" with a right and a wrong time in the music and the film player.

## v1.0.27 (2026-12-30)

**Fixed: "Forgot PIN?" asks the keyring first.** When the phone's keyring stayed shut, what ReelCtrl keeps on the phone could already be erased although the app lock stayed on. Now nothing is erased until the keyring is open.

**Better on narrow screens:** at a width of 360 points the names in the tab bar are shown whole.

Checked on a PC with the phone's system and made-up data: "Forgot PIN?" with the phone's question refused, the keyring's question closed, not answered, and answered after 25 seconds, and with the PIN typed in the meantime; the pages on a screen of 360 points, in German and French, also with large text. The tab bar was tapped through at that size too. On a Fairphone 6: updated from the last version with an app PIN, a wrong and the right PIN, five starts. Not tried: a real finger on the screen.

## v1.0.26 (2026-12-30)

**Better:** in Settings the switches have the same icons, in the same place, as the other rows.

**Better with large text:** the words in empty text fields are shown whole, a file's size stays on one line with its unit, and short messages no longer break a word.

Checked on a PC with the phone's system and made-up data: a song from an address that stops answering, with other places asked for meanwhile; the pages in German and French with large text and long names; the app lock turned on and off with both keyring services; 400 starts one after another, half of them with the app lock on and half on one processor core. On a Fairphone 6: updated from the last version with an app PIN, a wrong and the right PIN, five starts. Not tried: a real finger on the screen.

## v1.0.25 (2026-12-30)

**Fixed:** a PIN typed while the phone asks for the keyring's password now says "Waiting for the keyring", and ReelCtrl opens by itself after the answer. Before, the page could stand still.

**Better with large text:** the names in the tab bar are shown whole.

Checked on a PC with the phone's system and made-up data: the keyring's password asked and answered late, also with a PIN typed in the meantime; the pages in German with large text and long names; 400 starts one after another, half of them with the app lock on and half on one processor core. On a Fairphone 6: updated from the last version with an app PIN, a wrong and the right PIN, five starts. Not tried: a real finger on the screen.

## v1.0.24 (2026-12-30)

**The player with very large text.** A long chapter name made the player wider than the screen, so that "Lock", "Forward" and "Playback options" could be out of reach. It is cut now, and everything stays in sight, also with the phone on its side. "Resumed at …" and "Start over" no longer lie over the pause and forward buttons there.

**Long names go on in the next line** instead of being cut: titles of videos, albums, playlists and pages, in normal and very large text.

**Damaged pictures.** JPEG XL covers aren't opened any more, whatever their name says: a damaged one could keep a processor core busy until ReelCtrl was closed. Covers of an enormous size aren't opened either. The usual symbol shows instead, and only a checked cover goes to your phone's lock screen.

**The lock page on its side.** It starts at its top and goes back there after a wrong PIN, so "Wrong PIN" is in sight. With a keyboard, Enter gives your PIN also when a digit button has the focus; before, it typed that digit. And "Forgot PIN?" erases nothing any more if you opened the app with your finger while your phone was still asking for its password.

Tested on a PC with the phone's system and made-up videos and music: the pages in German and French in very large text and with long names; the player upright and on its side; damaged and enormous covers and stored thumbnails; the PIN page with a keyboard and by touch, "Forgot PIN?" refused and agreed to; 400 starts, half of them locked. On a Fairphone 6: the update from 1.0.23 with a PIN, a wrong and the right PIN, a video without sound, "Forgot PIN?" refused, five starts while locked. Not tried: the phone's own password prompt and fingerprint reader.

## v1.0.23 (2026-12-29)

Dragging a finger to the right over the film now seeks forward; only the way back worked. With the controls locked, a swipe or the Escape key no longer leaves the film, and "Controls locked" is shown instead. A second finger that comes later during a drag now only changes the picture's size and no longer makes the film jump. The film strip in the app icon no longer runs into one of the reel's holes.

## v1.0.22 (2026-12-29)

**Fixed:** The password in a stream's address (http://name:password@...) and keys in it were shown in "Recent streams", in "Information" and in the phone's media controls; they show as dots now. The address itself is still kept in the app's own files. The Videos page no longer keeps its old rows in memory each time you change the order. While you type, the text field stays in sight in a low window (the phone on its side, with the keyboard open), and there the tab bar steps aside; an empty page's text ends above the tab bar. Tested on a PC with the phone's system and made-up streams and music; the update from 1.0.21 with PIN unlock, the lists and "Recent streams" were also checked on a Fairphone 6.

## v1.0.21 (2026-12-28)

**Better:** The PIN of the app lock is kept more carefully. When the phone's storage is full or its keyring doesn't take a new PIN, ReelCtrl says so and your old PIN keeps working. Your PIN also stays when the phone's keyring service, gnome-keyring, is replaced by its successor oo7. With large text, questions such as "Move to the wastebasket" show their buttons whole, on two lines when needed.

Found by testing on a PC with the phone's system, and checked there: a full storage, the change of keyring service, "Forgot PIN?", 100 starts in a row, and the questions at twice the text size in German and French. Checked on a Fairphone 6 with made-up videos: the update from 1.0.20 with an app PIN and a stand-in for the fingerprint reader, a wrong PIN, and changing the PIN. Not tried: a real finger.

## v1.0.20 (2026-12-27)

**Changed:** Artists, albums and genres on the Audio page: a picture now loads when you get near it, instead of all of them at once. (Seen on a Fairphone 6 with made-up music: 150 artists and albums and 40 genres, to the end of each list.)

## v1.0.19 (2026-12-27)

Leaving Settings while ReelCtrl asked for your finger could still turn fingerprint unlock on. The question now ends when you leave the page. (Seen on a Fairphone 6 with a stand-in fingerprint reader; not tried with a real finger.)

## v1.0.18 (2026-12-26)

Better:

- Pages no longer run off the screen with very large text in German and French: the tab bar, the equalizer and the buttons of an album or playlist.
- The dots of a long PIN stay on the screen.
- A screen reader reads the delete key of the PIN pad by its name.
- The corners of a long message no longer cut into its words.

Security: stricter checks when you change the PIN, turn on the fingerprint or turn off the app lock. When a finger is added to the phone or removed, the app asks for the PIN. If you use the fingerprint, ReelCtrl asks for the PIN once after this update.

Tried on a Fairphone 6 with made-up videos and music and a stand-in fingerprint reader, with the update from 1.0.17; the PIN and the settings stay. French, and the names for a screen reader, on a PC with the phone's system. Not tried with a real finger.

## v1.0.17 (2026-12-26)

**Fixed:** ReelCtrl now says so when something can't be saved, for example because the phone's storage is full, and no longer says "History cleared" or "Saved as" when it wasn't. Turning on fingerprint unlock asks for your PIN first. With "Save playback diagnostics" on, the log now also keeps the last lines of the video decoder when a video fails or gets stuck, without file names or addresses; off, nothing is collected. Tried on the phone with test videos: a setting that couldn't be saved, playing and jumping with the diagnostics on, going on where you left off, and the update from 1.0.16 with a PIN. A decoder that really fails, and clearing the history or saving a playlist on a full phone, were not tried on the phone. The fingerprint part was tried with a stand-in reader, not with a real finger.

## v1.0.16 (2026-12-26)

**New:** Separate .ass and .ssa subtitle files show their lines. They could be chosen before, but nothing appeared (seen with an .ass file). The words and their times are shown, lines that overlap one below the other; styles, positions and drawings are left out. Seen on a phone from the start of a film, after dragging the bar, after resuming, after switching subtitles off and on, and with a 16 MB file of 100,000 lines (larger files aren't read). Files in UTF-8, UTF-16 and Windows-1252 are read; other old encodings, and the last two on a phone, were not tried. **Fixed:** After a jump, the lines of a separate subtitle file could come too late or too early by the whole jump, until the next one (seen once by eye; a script on a phone found it after 6 of 68 single or paired jumps with 1.0.15 and an .srt file, and never in 307 jumps with this version, .srt and .ass). If a jump of the subtitle file ever takes longer than two seconds, no lines are shown until the next one (only seen in an automatic test). When the phone's video decoder fails, ReelCtrl goes on with that video in software, as before; now the next video uses the hardware again, instead of staying in software until the player was closed. (Once in these jumps the decoder did stop, and ReelCtrl went on by itself with the right lines; it isn't known whether the jumps caused it: once in 489 jumps with the new code, never in 220 with the old.)

## v1.0.15 (2026-12-26)

**Fixed:** After dragging the bar, a film or song goes to where you let go. A film used to stop at a place earlier along the drag, while the bar and the time stood still at the end of it. A quick double tap on forward no longer stops the picture: in a 1080p film it stood still for about 12 seconds before it started again. Subtitles from a separate .srt file are on time when a film resumes further in; they used to come as late as the place it started from. In a film with subtitles of its own, choosing the separate file shows that file's lines, not the film's. Choosing another sound track while a film is paused and then jumping no longer stops it for about 12 seconds with a black picture, and your choice is kept. A video now pauses when the app lock or another app covers it; before, it kept playing behind the lock, where nothing of it was shown or saved (with "Keep playing in the background" on it goes on, as before). A damaged settings, playlist or history file is kept under another name and you are told once; it used to be treated as empty. If the app lock can't be read, the app asks for the lock first. A sound service that doesn't answer no longer freezes the app. The lock covers the whole window, open dialogs too, and opening a menu no longer counts as leaving. The PIN keys stay where they are when a message appears. Buttons and PIN keys give a short vibration, if your phone's feedback settings allow it. If a jump in a film never ends, the film is opened again at the wanted place with its sound track, subtitle and speed (tried with a test command only). Known: separate .ass and .ssa subtitle files can be chosen, but their lines aren't shown (seen with an .ass file, in 1.0.13 too). Subtitle lines inside an .mkv film that already started before the place you resume at appear from the next line on. Not tried: 4K films, and online streams with subtitles of their own plus a separate file.

## v1.0.13 (2026-12-24)

the brightness you set by swiping in the player is put back when something else is in front, when ReelCtrl is ended, and at the next start if it was killed or crashed.
Fixed: a PIN that couldn't be checked because this phone's keyring didn't answer no longer counts as a wrong one, and the app says so.
Fixed: turning the app lock off can no longer leave a lock that no PIN opens.
Fixed: the wait after wrong PINs goes on while the app is closed, and doesn't start again.

## v1.0.12 (2026-12-24)

**New:** save the playback log to a file, to attach to a bug report (Settings, with "Save playback diagnostics" on). Turning that switch off now deletes the log.

## v1.0.11 (2026-12-23)

With large text, a folder of music or videos fits the screen in German.

## v1.0.10 (2026-12-23)

Forgot the PIN: your history, positions and playlists are deleted before the lock comes off, asked twice, and an interrupted reset is finished at the next start. The page for choosing a PIN says so. Your videos and music are never touched. French titles of the lock no longer run off the screen.

## v1.0.9 (2026-12-22)

**New:** Internet radio and other streams go by their own name: the song and station show while playing, and Recent streams and History remember the station instead of a piece of its address. A radio address opens the Now playing page instead of a black video page.

## v1.0.8 (2026-12-22)

A message no longer covers the mini player: it sits above it. In small videos that the phone's decoder cannot seek in, every seek after the first now takes about 0.1 s instead of 0.6 s. While music plays with the window closed or the screen off, ReelCtrl no longer redraws the position twice a second.

## v1.0.7 (2026-12-22)

The app lock is harder to get around: it stays on if its file is deleted, wrong-PIN waits can no longer be reset that way, ReelCtrl locks when the phone locks or sleeps (not while something plays), and Forgot PIN asks for the phone password first. Tapping the tab you are already on scrolls its list back to the top, and messages wrap instead of being cut off.

## v1.0.6 (2026-12-17)

Videos in some picture sizes (854x480, 640x480, 1920x800 and others) no longer freeze when you jump to another spot, resume or change the speed. Messages appear above the tab bar.

## v1.0.5 (2026-12-16)

Maintenance release: the blurred bottom bar now uses the same source as the other Ctrl apps and the repository has a security policy. Nothing changes in how the app works.

## v1.0.4 (2026-12-16)

Final review on a real phone: layout and text fixes (labels no longer cut off, in all four languages), lower idle CPU use where found, and screenshots for GNOME Software. Details in the commits.

## v1.0.3 (2026-12-15)

The floating tab bar sits lower: 12 px above the bottom edge instead of higher up, with lists, mini player, buttons and toasts moved along.

## v1.0.2 (2026-12-15)

Fixes from a security review and testing on a real phone: the app lock checks one PIN at a time (also for Enter on a keyboard), plus app-specific fixes listed in the commits.

## v1.0.1 (2026-12-15)

Full review: memory leaks fixed, lower idle battery use, smoother scrolling with the Android blur, text grows with the system text size, no keyboard popping up on page open, a "Run in the background" switch where the app can run in the background, translations and dates in your language, and many smaller look and stability fixes.

## v1.0.0 (2026-12-14)

First release.
