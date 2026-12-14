// SPDX-License-Identifier: GPL-3.0-only
//! A still frame from a video for its thumbnail (GStreamer: playbin into an appsink, video only).

use std::path::Path;

use gst::prelude::*;
use gtk::gdk;

pub fn init() -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| gst::init().is_ok())
}

pub fn uri(path: &Path) -> String {
    gtk::glib::filename_to_uri(path, None).map(|s| s.to_string()).unwrap_or_default()
}

/// A frame from about a third into the video (at most two minutes in), at most `max_edge` pixels on
/// its longer side, upright. Decoded in software, so it never competes with the player for the
/// hardware decoder.
pub fn frame(path: &Path, max_edge: u32) -> Option<gdk::Texture> {
    if !init() {
        return None;
    }
    let pb = gst::ElementFactory::make("playbin").build().ok()?;
    pb.set_property("uri", uri(path));
    let sink = gst_app::AppSink::builder().caps(&gst::Caps::builder("video/x-raw").field("format", "RGBA").build()).sync(false).build();
    pb.set_property("video-sink", &sink);
    if let Ok(flip) = gst::ElementFactory::make("videoflip").property_from_str("video-direction", "auto").build() {
        pb.set_property("video-filter", &flip);
    }
    // Video only, software decoders.
    pb.set_property_from_str("flags", "video+force-sw-decoders");
    let done = |pb: &gst::Element| {
        let _ = pb.set_state(gst::State::Null);
    };
    if pb.set_state(gst::State::Paused).is_err() {
        done(&pb);
        return None;
    }
    let (r, _, _) = pb.state(gst::ClockTime::from_seconds(10));
    if r.is_err() {
        done(&pb);
        return None;
    }
    if let Some(d) = pb.query_duration::<gst::ClockTime>() {
        let at = gst::ClockTime::from_mseconds((d.mseconds() / 3).min(120_000));
        if at.mseconds() > 0 && pb.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, at).is_ok() {
            let _ = pb.state(gst::ClockTime::from_seconds(10));
        }
    }
    let sample = sink.pull_preroll().ok();
    done(&pb);
    let sample = sample?;
    let caps = sample.caps()?;
    let vi = gst_video::VideoInfo::from_caps(caps).ok()?;
    let buf = sample.buffer()?.map_readable().ok()?;
    let (w, h, stride) = (vi.width() as usize, vi.height() as usize, vi.stride()[0] as usize);
    Some(scale_rgba(buf.as_slice(), w, h, stride, max_edge))
}

/// Box-filtered downscale of RGBA pixels to at most `max_edge` on the longer side.
pub fn scale_rgba(px: &[u8], w: usize, h: usize, stride: usize, max_edge: u32) -> gdk::Texture {
    let s = if max_edge > 0 && w.max(h) > max_edge as usize { max_edge as f64 / w.max(h) as f64 } else { 1.0 };
    let (tw, th) = (((w as f64 * s).round() as usize).max(1), ((h as f64 * s).round() as usize).max(1));
    let mut out = vec![0u8; tw * th * 4];
    for y in 0..th {
        let (y0, y1) = (y * h / th, ((y + 1) * h / th).max(y * h / th + 1).min(h));
        for x in 0..tw {
            let (x0, x1) = (x * w / tw, ((x + 1) * w / tw).max(x * w / tw + 1).min(w));
            let mut acc = [0u32; 4];
            let mut n = 0;
            for yy in y0..y1 {
                let row = &px[yy * stride..];
                for xx in x0..x1 {
                    for c in 0..4 {
                        acc[c] += row[xx * 4 + c] as u32;
                    }
                    n += 1;
                }
            }
            for c in 0..4 {
                out[(y * tw + x) * 4 + c] = (acc[c] / n.max(1)) as u8;
            }
        }
    }
    gdk::MemoryTexture::new(tw as i32, th as i32, gdk::MemoryFormat::R8g8b8a8, &gtk::glib::Bytes::from_owned(out), tw * 4).upcast()
}
