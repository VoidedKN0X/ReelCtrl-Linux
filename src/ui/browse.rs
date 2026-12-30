// SPDX-License-Identifier: GPL-3.0-only
//! Browse: the phone's folders and your network places (Windows shares, WebDAV, SFTP, FTP and NFS
//! through GVfs: smb://, dav://, davs://, sftp://, ftp://, nfs://), opening a file or a network
//! stream. Folders list their subfolders and everything playable; tapping a file plays the
//! folder from there.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::data::settings::{self, Place};
use crate::events::Event;
use crate::i18n::{p, t};
use crate::media::library;
use crate::media::mime::{self, Kind};
use crate::player::{self, Item, Options};
use crate::ui::home::{bottom_space, tab_title};
use crate::ui::widgets::*;
use crate::ui::window::Window;

pub fn view(win: &Window) -> gtk::Widget {
    let outer = vbox(0);
    let w = win.clone();
    let open = square_button("document-open-symbolic", t("Open a file"), move || open_file(&w));
    outer.append(&tab_title(t("Browse"), &[open.upcast()]));
    let content = vbox(0);
    outer.append(&scrolled(&content));
    let build: Rc<dyn Fn()> = {
        let (win, content) = (win.clone(), content.clone());
        Rc::new(move || fill(&win, &content))
    };
    build();
    rebuild_on(&content, &[Event::Settings], build);
    outer.upcast()
}

fn folder_row(win: &Window, title: &str, sub: &str, icon_name: &str, uri: String) -> adw::ActionRow {
    let w = win.clone();
    let t2 = title.to_string();
    nav_row(title, Some(sub), Some(icon_name), move || w.push(&folder_page(&w, &uri, &t2)))
}

fn uri_of(p: &std::path::Path) -> String {
    glib::filename_to_uri(p, None).map(|u| u.to_string()).unwrap_or_default()
}

fn fill(win: &Window, content: &gtk::Box) {
    clear(content);
    let col = column();
    content.append(&col);
    let s = settings::load();
    let g = group(Some(t("This phone")), None);
    let home = glib::home_dir();
    let tilde = |p: &std::path::Path| p.strip_prefix(&home).map(|r| format!("~/{}", r.to_string_lossy())).unwrap_or_else(|_| p.to_string_lossy().to_string());
    let v = library::videos_dir();
    g.add(&folder_row(win, t("Videos"), &tilde(&v), "folder-videos-symbolic", uri_of(&v)));
    let m = library::music_dir();
    g.add(&folder_row(win, t("Music"), &tilde(&m), "folder-music-symbolic", uri_of(&m)));
    if let Some(d) = glib::user_special_dir(glib::UserDirectory::Downloads) {
        g.add(&folder_row(win, t("Downloads"), &tilde(&d), "folder-download-symbolic", uri_of(&d)));
    }
    for x in &s.extra_folders {
        let p = std::path::PathBuf::from(x);
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| x.clone());
        g.add(&folder_row(win, &name, &tilde(&p), "folder-symbolic", uri_of(&p)));
    }
    g.add(&folder_row(win, t("All files"), "~", "user-home-symbolic", uri_of(&home)));
    // Mounted drives (SD cards, USB sticks); a test instance leaves the phone's own alone.
    for mnt in gio::VolumeMonitor::get().mounts().into_iter().filter(|_| !crate::test_mode()) {
        let root = mnt.root();
        if root.path().is_some_and(|p| p.starts_with("/run/media") || p.starts_with("/media")) {
            g.add(&folder_row(win, &mnt.name(), &root.parse_name(), "media-removable-symbolic", root.uri().to_string()));
        }
    }
    col.append(&g);

    let g = group(Some(t("Network")), Some(t("Windows shares, WebDAV, SFTP, FTP and NFS open through GVfs (install gvfs-smb, gvfs-dav or gvfs-nfs for them). Passwords are asked when needed and can be kept in the keyring.")));
    for (i, pl) in s.places.iter().enumerate() {
        let (w, w2, uri, name) = (win.clone(), win.clone(), pl.uri.clone(), pl.name.clone());
        let r = nav_row(&pl.name, Some(&pl.uri), Some("folder-remote-symbolic"), move || w.push(&folder_page(&w, &uri, &name)));
        let pl2 = pl.clone();
        let more = crate::ui::cards::menu_button(move |_| place_menu(&w2, i, &pl2));
        r.add_suffix(&more);
        g.add(&r);
    }
    let w = win.clone();
    g.add(&action_row(t("Add a network place"), Some(t("smb://server/share, davs://cloud.example.org/files, sftp://host/videos …")), Some("list-add-symbolic"), move || add_place(&w, None)));
    let w = win.clone();
    g.add(&nav_row(t("Open a network stream"), Some(t("http, https, HLS, DASH, RTSP and more")), Some("network-server-symbolic"), move || w.push(&crate::ui::stream::page(&w, None))));
    col.append(&g);

    let g = group(Some(t("Open")), None);
    let w = win.clone();
    g.add(&action_row(t("Open a file"), Some(t("Videos, music and playlists (M3U, PLS) from anywhere")), Some("document-open-symbolic"), move || open_file(&w)));
    col.append(&g);
    col.append(&bottom_space());
}

fn place_menu(win: &Window, index: usize, pl: &Place) {
    let w = win.clone();
    let pl = pl.clone();
    choice_sheet(win.widget(), &pl.name.clone(), vec![(0u8, t("Edit").to_string()), (1, t("Remove").into())], None, move |o| match o {
        0 => add_place(&w, Some((index, pl.clone()))),
        _ => {
            settings::update(|s| {
                if index < s.places.len() {
                    s.places.remove(index);
                }
            });
            crate::events::emit(Event::Settings);
        }
    });
}

/// Adds (or edits) a network place: its address and a name.
fn add_place(win: &Window, edit: Option<(usize, Place)>) {
    let w = win.clone();
    let initial = edit.as_ref().map(|(_, p)| p.uri.clone()).unwrap_or_default();
    ask_text(win.widget(), if edit.is_some() { t("Edit network place") } else { t("Add a network place") }, Some(t("The address of a shared folder, for example smb://nas.local/films. Leave out passwords: they are asked when needed.")), &initial, "smb://", t("Next"), move |uri| {
        let uri = uri.trim().to_string();
        if !uri.contains("://") {
            w.toast(t("That isn't a network address"));
            return;
        }
        let guess = glib::Uri::parse(&uri, glib::UriFlags::NONE).ok().map(|u| {
            let path = u.path().trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string();
            if path.is_empty() { u.host().map(|h| h.to_string()).unwrap_or_default() } else { glib::Uri::unescape_string(&path, None::<&str>).map(|s| s.to_string()).unwrap_or(path) }
        });
        let name0 = edit.as_ref().map(|(_, p)| p.name.clone()).or(guess).unwrap_or_default();
        let (w2, edit2) = (w.clone(), edit.clone());
        ask_text(w.widget(), t("Name"), None, &name0, t("Name"), t("Save"), move |name| {
            let place = Place { name, uri: uri.clone() };
            settings::update(|s| match &edit2 {
                Some((i, _)) if *i < s.places.len() => s.places[*i] = place.clone(),
                _ => s.places.push(place.clone()),
            });
            crate::events::emit(Event::Settings);
            w2.toast(t("Saved"));
        });
    });
}

/// "Open a file": videos, music or a playlist from anywhere (the file chooser can reach network
/// places too).
pub fn open_file(win: &Window) {
    crate::data::lock::expect_return();
    let filter = gtk::FileFilter::new();
    filter.set_name(Some(t("Videos, music and playlists")));
    filter.add_mime_type("video/*");
    filter.add_mime_type("audio/*");
    for m in mime::PLAYLIST_TYPES {
        filter.add_mime_type(m);
    }
    for ext in ["mkv", "mp4", "webm", "avi", "mov", "ts", "m2ts", "flac", "mp3", "ogg", "opus", "m4a", "m3u", "m3u8", "pls"] {
        filter.add_suffix(ext);
    }
    let all = gtk::FileFilter::new();
    all.set_name(Some(t("All files")));
    all.add_pattern("*");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    filters.append(&all);
    let fd = gtk::FileDialog::builder().title(t("Open a file")).filters(&filters).modal(true).build();
    let w = win.clone();
    fd.open_multiple(Some(win.widget()), gio::Cancellable::NONE, move |r| {
        let Ok(files) = r else { return };
        let uris: Vec<String> = files.iter::<gio::File>().flatten().map(|f| f.uri().to_string()).collect();
        open_uris(&w, uris);
    });
}

/// Plays files or addresses (from another app, the file chooser or the command line). A network
/// address that GVfs serves is mounted first (asking for a password when needed).
pub fn open_uris(win: &Window, uris: Vec<String>) {
    if uris.is_empty() {
        return;
    }
    let first = gio::File::for_uri(&uris[0]);
    let gvfs = !first.has_uri_scheme("file") && gio::Vfs::default().supported_uri_schemes().iter().any(|s| first.has_uri_scheme(s)) && !["http", "https"].iter().any(|s| first.has_uri_scheme(s));
    if gvfs {
        let w = win.clone();
        mount_then(win, &first, move |ok| {
            if ok {
                player::open_uris(uris.clone());
            } else {
                w.toast(t("Couldn't open that place"));
            }
        });
    } else {
        player::open_uris(uris);
    }
}

/// Mounts the network place `file` is on (if it isn't yet), then calls `then`.
fn mount_then(win: &Window, file: &gio::File, then: impl Fn(bool) + 'static) {
    let file2 = file.clone();
    let then = Rc::new(then);
    let op = gtk::MountOperation::new(Some(win.widget()));
    let file = file.clone();
    crate::rt::spawn_local(async move {
        if file.find_enclosing_mount(gio::Cancellable::NONE).is_ok() {
            then(true);
            return;
        }
        file2.mount_enclosing_volume(gio::MountMountFlags::NONE, Some(&op), gio::Cancellable::NONE, move |r| {
            then(match r {
                Ok(()) => true,
                Err(e) => e.matches(gio::IOErrorEnum::AlreadyMounted),
            });
        });
    });
}

struct Entry {
    name: String,
    uri: String,
    dir: bool,
    kind: Option<Kind>,
    size: u64,
}

/// A folder (on the phone or a network place): its subfolders and what plays.
pub fn folder_page(win: &Window, uri: &str, title: &str) -> adw::NavigationPage {
    let content = vbox(0);
    let col = column();
    content.append(&col);
    let spinner = adw::Spinner::builder().halign(gtk::Align::Center).margin_top(48).build();
    spinner.set_size_request(32, 32);
    col.append(&spinner);
    let (w, c, u) = (win.clone(), col.clone(), uri.to_string());
    let file = gio::File::for_uri(uri);
    let local = file.path().is_some();
    let load = Rc::new(move || {
        let (w, c, u) = (w.clone(), c.clone(), u.clone());
        list_folder(gio::File::for_uri(&u), move |res| show_folder(&w, &c, &u, res));
    });
    if local {
        load();
    } else {
        let (l2, c2) = (load.clone(), col.clone());
        mount_then(win, &file, move |ok| {
            if ok {
                l2();
            } else {
                clear(&c2);
                c2.append(&message_view("network-offline-symbolic", t("Couldn't open this place"), Some(t("Check the address, that you're on the same network, and that GVfs can reach it (gvfs-smb for Windows shares).")), None));
            }
        });
    }
    let tv = adw::ToolbarView::new();
    let bar = BackBar::new(title, None);
    if local {
        let p = file.path().unwrap();
        let w2 = win.clone();
        let in_lib = library::roots().iter().any(|r| p.starts_with(r));
        if !in_lib {
            bar.pack_end(&square_button("list-add-symbolic", t("Add to the library"), move || {
                let s = p.to_string_lossy().to_string();
                settings::update(|st| {
                    if !st.extra_folders.contains(&s) {
                        st.extra_folders.push(s.clone());
                    }
                });
                library::reload();
                crate::events::emit(Event::Settings);
                w2.toast(t("Added to the library"));
            }));
        }
    }
    tv.add_top_bar(&bar.hb);
    tv.set_content(Some(&scrolled(&content)));
    adw::NavigationPage::builder().title(title).child(&tv).build()
}

/// Lists a folder off the main loop (network places can be slow).
fn list_folder(file: gio::File, done: impl FnOnce(Result<Vec<Entry>, String>) + 'static) {
    let attrs = "standard::name,standard::display-name,standard::type,standard::size,standard::is-hidden,standard::content-type";
    file.enumerate_children_async(attrs, gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT, gio::Cancellable::NONE, move |r| {
        let en = match r {
            Ok(e) => e,
            Err(e) => {
                done(Err(e.message().to_string()));
                return;
            }
        };
        crate::rt::spawn_local(async move {
            let mut out = vec![];
            loop {
                match en.next_files_future(200, glib::Priority::DEFAULT).await {
                    Ok(list) if !list.is_empty() => {
                        for info in list {
                            if info.is_hidden() {
                                continue;
                            }
                            let name = info.name().to_string_lossy().to_string();
                            let display = info.display_name().to_string();
                            let dir = info.file_type() == gio::FileType::Directory;
                            let kind = if dir {
                                None
                            } else {
                                mime::of_name(&name).map(|m| m.1).or_else(|| {
                                    let ct = info.content_type().map(|c| c.to_string()).unwrap_or_default();
                                    if !mime::playable_type(&ct) || mime::is_playlist(&name) {
                                        None
                                    } else if ct.starts_with("audio/") {
                                        Some(Kind::Audio)
                                    } else {
                                        Some(Kind::Video)
                                    }
                                })
                            };
                            let playlist = !dir && mime::is_playlist(&name);
                            if dir || kind.is_some() || playlist {
                                let uri = en.container().child(&name).uri().to_string();
                                out.push(Entry { name: display, uri, dir, kind, size: info.size().max(0) as u64 });
                            }
                        }
                    }
                    Ok(_) => break,
                    Err(e) => {
                        done(Err(e.message().to_string()));
                        return;
                    }
                }
            }
            done(Ok(out));
        });
    });
}

fn show_folder(win: &Window, col: &gtk::Box, uri: &str, res: Result<Vec<Entry>, String>) {
    clear(col);
    let mut entries = match res {
        Ok(e) => e,
        Err(e) => {
            col.append(&message_view("dialog-warning-symbolic", t("Couldn't open this folder"), Some(&e), None));
            return;
        }
    };
    entries.sort_by_key(|e| (!e.dir, library::sort_key(&e.name)));
    let media: Vec<&Entry> = entries.iter().filter(|e| e.kind.is_some()).collect();
    if entries.is_empty() {
        col.append(&message_view("folder-symbolic", t("Nothing to play here"), Some(t("This folder has no videos, music or subfolders.")), None));
        return;
    }
    let items: Rc<Vec<Item>> = Rc::new(media.iter().map(|e| Item::from_uri(&e.uri)).collect());
    if !items.is_empty() {
        let head = hbox(8);
        head.append(&gtk::Label::builder().label(p("{n} file to play", "{n} files to play", items.len() as i64)).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).hexpand(true).css_classes(["ctrl-label"]).build());
        let (w, it) = (win.clone(), items.clone());
        head.append(&pill_button(t("Play all"), move || {
            player::play(it.to_vec(), 0, Options::default());
            if !it[0].video {
                player::open_now_playing(&w);
            }
        }));
        col.append(&head);
    }
    let lb = list();
    let local = uri.starts_with("file:");
    for e in &entries {
        if e.dir {
            let (w, u, n) = (win.clone(), e.uri.clone(), e.name.clone());
            lb.append(&nav_row(&e.name, None, Some("folder-symbolic"), move || w.push(&folder_page(&w, &u, &n))));
            continue;
        }
        if mime::is_playlist(&e.name) {
            let u = e.uri.clone();
            lb.append(&action_row(&e.name, Some(t("Playlist file")), Some("view-list-ordered-symbolic"), move || player::open_uris(vec![u.clone()])));
            continue;
        }
        let idx = media.iter().position(|m| m.uri == e.uri).unwrap_or(0);
        let lib = if local { library::by_uri(&e.uri) } else { None };
        let row = match &lib {
            Some(m) => {
                let (w1, w2, it) = (win.clone(), win.clone(), items.clone());
                let m2 = m.clone();
                crate::ui::cards::media_row(m, &crate::ui::util::size(m.size), crate::data::resume::get(&m.uri).as_ref(), move || play_from(&w1, &it, idx), move |_| crate::ui::actions::media_menu(&w2, vec![m2.clone()], 0))
            }
            None => {
                let (w1, it) = (win.clone(), items.clone());
                let r = action_row(&e.name, Some(&crate::ui::util::size(e.size)), Some(if e.kind == Some(Kind::Video) { "video-x-generic-symbolic" } else { "audio-x-generic-symbolic" }), move || play_from(&w1, &it, idx));
                let (w2, item) = (win.clone(), items[idx].clone());
                r.add_suffix(&crate::ui::cards::menu_button(move |_| item_menu(&w2, &item)));
                r
            }
        };
        lb.append(&row);
    }
    col.append(&lb);
    col.append(&bottom_space());
}

fn play_from(win: &Window, items: &[Item], index: usize) {
    player::play(items.to_vec(), index, Options::default());
    if !items[index].video {
        player::open_now_playing(win);
    }
}

/// The menu of a file outside the library (a network place).
fn item_menu(win: &Window, item: &Item) {
    let (w, item) = (win.clone(), item.clone());
    let opts = vec![(0u8, t("Play").to_string()), (1, t("Play as audio").into()), (2, t("Play next").into()), (3, t("Add to the queue").into()), (4, t("Add to playlist").into()), (5, t("Information").into())];
    choice_sheet(win.widget(), &item.title.clone(), opts, None, move |o| match o {
        0 => play_from(&w, std::slice::from_ref(&item), 0),
        1 => {
            player::play(vec![item.clone()], 0, Options { audio_only: true, ..Default::default() });
            player::open_now_playing(&w);
        }
        2 => player::enqueue(vec![item.clone()], true),
        3 => player::enqueue(vec![item.clone()], false),
        4 => crate::ui::playlists::add_to_playlist(&w, vec![item.to_entry()]),
        _ => player::info_sheet(&item),
    });
}

