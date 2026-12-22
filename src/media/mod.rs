// SPDX-License-Identifier: GPL-3.0-only
//! Your videos and music: the library (scanning folders, reading tags), thumbnails and album art.

pub mod library;
pub mod meta;
pub mod mime;
pub mod thumbs;
pub mod video;

/// A readable name for an address: the file name without its extension, unescaped; for a stream
/// without a file name, its host.
pub fn title_from_uri(uri: &str) -> String {
    let no_query = uri.split(['?', '#']).next().unwrap_or(uri);
    let last = no_query.trim_end_matches('/').rsplit('/').next().unwrap_or(no_query);
    let last = gtk::glib::Uri::unescape_string(last, None::<&str>).map(|s| s.to_string()).unwrap_or_else(|| last.to_string());
    let stem = match last.rsplit_once('.') {
        Some((s, ext)) if !s.is_empty() && ext.len() <= 5 => s.to_string(),
        _ => last,
    };
    if stem.is_empty() || (uri.contains("://") && !no_query.trim_end_matches('/').contains('/')) {
        return uri.to_string();
    }
    if !uri.starts_with("file:") && no_query.matches('/').count() <= 2 {
        // http://host only
        return gtk::glib::Uri::parse(uri, gtk::glib::UriFlags::NONE).ok().and_then(|u| u.host().map(|h| h.to_string())).unwrap_or(stem);
    }
    stem
}

/// Whether what `uri` plays can say what it is: a stream, not a file on this phone or a network place.
pub fn names_itself(uri: &str) -> bool {
    let scheme = uri.split_once("://").map(|(s, _)| s.to_ascii_lowercase()).unwrap_or_default();
    matches!(scheme.as_str(), "http" | "https" | "rtsp" | "rtsps" | "rtmp" | "rtmps" | "mms" | "mmsh" | "srt" | "udp" | "rtp")
}

/// A name from a stream's tags, fit to show: one line, not endless, and something in it (radio
/// stations send " - " between songs).
pub fn clean_name(s: &str) -> Option<String> {
    let one = s.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let one: String = one.chars().take(200).collect();
    one.chars().any(char::is_alphanumeric).then_some(one)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_names() {
        assert_eq!(clean_name("  The Placeholders -\n Slow  Morning\u{0} "), Some("The Placeholders - Slow Morning".into()));
        assert_eq!(clean_name(" - "), None);
        assert_eq!(clean_name(&"a".repeat(500)).unwrap().len(), 200);
        assert!(names_itself("HTTPS://radio.example.org/live") && names_itself("rtsp://192.168.0.10/cam"));
        assert!(!names_itself("smb://192.168.0.10/films/a.mkv") && !names_itself("file:///home/alice/a.mp3"));
    }

    #[test]
    fn titles() {
        assert_eq!(title_from_uri("file:///home/a/Videos/My%20Film.mkv"), "My Film");
        assert_eq!(title_from_uri("https://example.org/live/stream.m3u8?token=1"), "stream");
        assert_eq!(title_from_uri("https://radio.example.org"), "radio.example.org");
        assert_eq!(title_from_uri("smb://nas/share/show.s01e01.mp4"), "show.s01e01");
    }
}
