// SPDX-License-Identifier: GPL-3.0-only
//! File types: which files are videos, music, subtitles and playlists (by their extension, which is
//! quick for thousands of files), and the types the desktop entry declares.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Video,
    Audio,
}

fn ext(name: &str) -> Option<String> {
    Some(name.rsplit_once('.')?.1.to_ascii_lowercase())
}

/// The MIME type and kind of a video or audio file by its name; None for anything else.
pub fn of_name(name: &str) -> Option<(&'static str, Kind)> {
    use Kind::*;
    Some(match ext(name)?.as_str() {
        "mp4" | "m4v" => ("video/mp4", Video),
        "mkv" => ("video/x-matroska", Video),
        "webm" => ("video/webm", Video),
        "mov" | "qt" => ("video/quicktime", Video),
        "avi" => ("video/x-msvideo", Video),
        "wmv" | "asf" => ("video/x-ms-wmv", Video),
        "flv" => ("video/x-flv", Video),
        "3gp" | "3gpp" => ("video/3gpp", Video),
        "3g2" => ("video/3gpp2", Video),
        "ogv" => ("video/ogg", Video),
        "ts" | "mts" | "m2ts" | "m2t" => ("video/mp2t", Video),
        "mpg" | "mpeg" | "vob" | "m2v" | "mpe" => ("video/mpeg", Video),
        "divx" | "xvid" => ("video/x-msvideo", Video),
        "rm" | "rmvb" => ("application/vnd.rn-realmedia", Video),
        "mxf" => ("application/mxf", Video),
        "y4m" => ("video/x-raw", Video),
        "mp3" => ("audio/mpeg", Audio),
        "m4a" | "m4b" | "aac" => ("audio/mp4", Audio),
        "flac" => ("audio/flac", Audio),
        "ogg" | "oga" => ("audio/ogg", Audio),
        "opus" => ("audio/x-opus+ogg", Audio),
        "wav" => ("audio/x-wav", Audio),
        "aif" | "aiff" | "aifc" => ("audio/x-aiff", Audio),
        "wma" => ("audio/x-ms-wma", Audio),
        "ape" => ("audio/x-ape", Audio),
        "wv" => ("audio/x-wavpack", Audio),
        "mka" => ("audio/x-matroska", Audio),
        "ac3" => ("audio/ac3", Audio),
        "dts" => ("audio/vnd.dts", Audio),
        "amr" => ("audio/amr", Audio),
        "mid" | "midi" => ("audio/midi", Audio),
        "mod" | "xm" | "it" | "s3m" => ("audio/x-mod", Audio),
        "spx" => ("audio/x-speex", Audio),
        "dsf" | "dff" => ("audio/x-dsf", Audio),
        _ => return None,
    })
}

/// A subtitle file (loaded with a video, or added to it).
pub fn is_subtitle(name: &str) -> bool {
    matches!(ext(name).as_deref(), Some("srt" | "ass" | "ssa" | "vtt" | "sub" | "smi" | "sami" | "txt" | "mpl" | "dks" | "qttext" | "ttml" | "dfxp"))
}

/// A playlist file (M3U, PLS).
pub fn is_playlist(name: &str) -> bool {
    matches!(ext(name).as_deref(), Some("m3u" | "m3u8" | "pls"))
}

/// Whether a MIME type (from a file chooser or another app) is something ReelCtrl plays.
pub fn playable_type(mime: &str) -> bool {
    mime.starts_with("video/") || mime.starts_with("audio/") || PLAYLIST_TYPES.contains(&mime) || matches!(mime, "application/ogg" | "application/x-matroska" | "application/vnd.rn-realmedia" | "application/mxf" | "application/x-flash-video")
}

/// The types the .desktop entry declares and "Use as default" sets.
pub const VIDEO_TYPES: [&str; 22] = [
    "video/mp4", "video/x-m4v", "video/x-matroska", "video/webm", "video/quicktime", "video/x-msvideo", "video/avi", "video/x-ms-wmv", "video/x-ms-asf", "video/x-flv", "video/3gpp", "video/3gpp2", "video/ogg", "video/x-ogm+ogg", "video/mp2t", "video/mpeg", "video/x-mpeg2", "video/vnd.avi", "video/x-theora+ogg", "video/x-matroska-3d", "application/vnd.rn-realmedia", "application/mxf",
];
pub const AUDIO_TYPES: [&str; 26] = [
    "audio/mpeg", "audio/mp3", "audio/x-mp3", "audio/mp4", "audio/x-m4a", "audio/x-m4b", "audio/aac", "audio/flac", "audio/x-flac", "audio/ogg", "audio/x-vorbis+ogg", "audio/x-opus+ogg", "audio/opus", "audio/x-wav", "audio/wav", "audio/x-aiff", "audio/x-ms-wma", "audio/x-ape", "audio/x-wavpack", "audio/x-matroska", "audio/ac3", "audio/vnd.dts", "audio/amr", "audio/midi", "audio/x-mod", "audio/webm",
];
pub const PLAYLIST_TYPES: [&str; 5] = ["audio/x-mpegurl", "audio/mpegurl", "application/vnd.apple.mpegurl", "application/x-mpegurl", "audio/x-scpls"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(of_name("a.MKV"), Some(("video/x-matroska", Kind::Video)));
        assert_eq!(of_name("song.flac").map(|x| x.1), Some(Kind::Audio));
        assert_eq!(of_name("notes.txt"), None);
        assert!(is_subtitle("film.en.srt") && !is_subtitle("film.mkv"));
        assert!(is_playlist("x.m3u8") && playable_type("audio/x-mpegurl"));
    }
}
