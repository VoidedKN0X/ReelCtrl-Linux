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
        let bare = no_query.split_once("://").map(|(scheme, at)| format!("{scheme}://{}", at.rsplit('@').next().unwrap_or(at))).unwrap_or_default();
        return gtk::glib::Uri::parse(&bare, gtk::glib::UriFlags::NONE).ok().and_then(|u| u.host().map(|h| h.to_string())).unwrap_or_else(|| stem.rsplit('@').next().unwrap_or(&stem).to_string());
    }
    stem
}

/// The address as it may be shown: without the password of a sign-in (name:password@host), of an IPTV address
/// (/live/name/password/…) or of a parameter such as token=.
pub fn shown_address(uri: &str) -> String {
    const HIDDEN: &str = "•••";
    const SECRETS: [&str; 16] = ["token", "access_token", "auth", "authkey", "key", "apikey", "api_key", "password", "passwd", "pass", "pwd", "secret", "sig", "signature", "x-plex-token", "x-amz-signature"];
    let Some((scheme, rest)) = uri.split_once("://") else { return uri.to_string() };
    let (address, params) = rest.split_at(rest.find(['?', '#']).unwrap_or(rest.len()));
    let (place, path) = address.split_at(address.find('/').unwrap_or(address.len()));
    let place = match place.rsplit_once('@') {
        Some((who, host)) => match who.split_once(':') {
            Some((name, _)) => format!("{name}:{HIDDEN}@{host}"),
            None => format!("{who}@{host}"),
        },
        None => place.to_string(),
    };
    let mut parts: Vec<&str> = path.split('/').collect();
    if let Some(i) = parts.iter().position(|p| ["live", "movie", "series", "timeshift"].contains(p)).filter(|i| i + 3 < parts.len()) {
        parts[i + 2] = HIDDEN;
    } else if let ["", _, _, number] = parts[..] {
        // (The same without a word in front: /name/password/number.)
        let number = number.strip_suffix(".ts").or(number.strip_suffix(".m3u8")).unwrap_or(number);
        if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) {
            parts[2] = HIDDEN;
        }
    }
    let mut out = format!("{scheme}://{place}{}", parts.join("/"));
    for one in params.split_inclusive(['?', '&', '#', ';']) {
        let (one, end) = one.strip_suffix(['?', '&', '#', ';']).map_or((one, ""), |o| (o, &one[o.len()..]));
        match one.split_once('=') {
            Some((name, value)) if !value.is_empty() && SECRETS.contains(&name.to_ascii_lowercase().as_str()) => out.push_str(&format!("{name}={HIDDEN}")),
            _ => out.push_str(one),
        }
        out.push_str(end);
    }
    out
}

/// A message from the player with the passwords of the addresses in it hidden.
pub fn shown_message(text: &str) -> String {
    text.split_inclusive([' ', '\n', '"', ',', '\'']).map(|w| if w.contains("://") { shown_address(w) } else { w.to_string() }).collect()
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
        assert_eq!(title_from_uri("http://alice:s3cret@192.168.0.10:8080"), "192.168.0.10");
        assert!(!title_from_uri("http://alice:s3@cr[et@cam.example.org").contains("cr"));
    }

    #[test]
    fn passwords_of_an_address_stay_hidden() {
        for (a, b) in [
            ("http://alice:s3cret@192.168.0.10:8080/cam.m3u8", "http://alice:•••@192.168.0.10:8080/cam.m3u8"),
            ("rtsp://alice:s3@cret@192.168.0.10/live/main", "rtsp://alice:•••@192.168.0.10/live/main"),
            ("sftp://alice@nas/films/a.mkv", "sftp://alice@nas/films/a.mkv"),
            ("http://tv.example.org:80/live/alice/s3cret/7.ts", "http://tv.example.org:80/live/alice/•••/7.ts"),
            ("http://tv.example.org:80/alice/s3cret/7", "http://tv.example.org:80/alice/•••/7"),
            ("http://tv.example.org:80/alice/s3cret/7.m3u8", "http://tv.example.org:80/alice/•••/7.m3u8"),
            // (Hidden for nothing, only where it's shown; an ordinary file stays as it is.)
            ("https://example.org/2024/12/31.ts", "https://example.org/2024/•••/31.ts"),
            ("https://example.org/2024/12/31.mp4", "https://example.org/2024/12/31.mp4"),
            ("https://example.org/live/news/stream.m3u8", "https://example.org/live/news/stream.m3u8"),
            ("https://example.org/a.m3u8?id=4&Token=s3cret&x=1#t=5", "https://example.org/a.m3u8?id=4&Token=•••&x=1#t=5"),
            ("https://example.org/get?username=alice&password=s3cret", "https://example.org/get?username=alice&password=•••"),
            ("https://example.org/a@b/film.mp4?token=", "https://example.org/a@b/film.mp4?token="),
            ("file:///home/alice/a:b@c.mp4", "file:///home/alice/a:b@c.mp4"),
            ("", ""),
        ] {
            assert_eq!(shown_address(a), b);
        }
        assert_eq!(shown_message("Unauthorized (401), URL: http://alice:s3cret@192.168.0.10/a.mp4, Redirect to: (NULL)"), "Unauthorized (401), URL: http://alice:•••@192.168.0.10/a.mp4, Redirect to: (NULL)");
    }
}
