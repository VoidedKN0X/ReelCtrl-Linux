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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(title_from_uri("file:///home/a/Videos/My%20Film.mkv"), "My Film");
        assert_eq!(title_from_uri("https://example.org/live/stream.m3u8?token=1"), "stream");
        assert_eq!(title_from_uri("https://radio.example.org"), "radio.example.org");
        assert_eq!(title_from_uri("smb://nas/share/show.s01e01.mp4"), "show.s01e01");
    }
}
