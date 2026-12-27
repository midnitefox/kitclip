use crate::{
    clip::{pasted, web_url},
    media::{self, Media, Options, source},
    model::{Event, Notify},
    process,
};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};
use url::Url;

pub struct Row {
    pub link: String,
    pub media: Option<Media>,
    pub error: Option<String>,
    pub saved: Option<PathBuf>,
    pub bytes: u64,
}
impl Row {
    pub fn new(link: String) -> Self {
        Self {
            link,
            media: None,
            error: None,
            saved: None,
            bytes: 0,
        }
    }
}
pub fn links(raw: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut links = raw
        .split_whitespace()
        .filter_map(|s| {
            let s = s.trim_end_matches([',', ';']);
            if !s.contains("://") && !s.contains('/') {
                return None;
            }
            pasted(s)
        })
        .filter(|s| seen.insert(s.clone()))
        .collect::<Vec<_>>();
    if links.len() <= 1 {
        links = pasted(raw).into_iter().collect()
    }
    links
}
pub fn playlist(input: &str) -> bool {
    Url::parse(input).is_ok_and(|u| {
        let path = u.path();
        path.ends_with("/playlist")
            || path.contains("/playlists/")
            || path.contains("/sets/")
            || path.contains("/album/")
            || path.contains("/playlist/")
            || u.query_pairs()
                .any(|(key, v)| key == "list" && !v.is_empty())
    })
}
fn expand(url: &str, stop: &AtomicBool) -> Result<Vec<String>, String> {
    let _guard = crate::updater::MEDIA.read().unwrap();
    let mut cmd = media::extractor()?;
    cmd.args([
        "--yes-playlist",
        "--flat-playlist",
        "--ignore-errors",
        "--dump-json",
        "--",
        url,
    ]);
    let mut urls = Vec::new();
    process::run(&mut cmd, stop, None, |line| {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
            let item = if v["_type"] == "url" {
                v["url"].as_str()
            } else {
                v["webpage_url"].as_str()
            };
            if let Some(link) = item.and_then(web_url) {
                urls.push(link)
            }
        }
    })?;
    if urls.is_empty() {
        return Err("No playable links found in this playlist.".into());
    }
    Ok(urls)
}
pub fn scan(links: Vec<String>, stop: &AtomicBool, sink: &Notify) -> Result<(), String> {
    let mut seen = HashSet::new();
    let mut all = Vec::new();
    for link in links {
        let items = if playlist(&link) {
            expand(&link, stop)?
        } else {
            vec![link]
        };
        all.extend(items.into_iter().filter(|u| seen.insert(u.clone())));
    }
    if stop.load(Ordering::Relaxed) {
        return Err("Canceled".into());
    }
    sink.send(Event::List(all.clone()));
    let mut used = 0;
    for (group, links) in all.chunks(12).enumerate() {
        let mut ready = source::many(links, stop);
        for (index, link) in links.iter().enumerate() {
            let i = group * 12 + index;
            if stop.load(Ordering::Relaxed) {
                return Err("Canceled".into());
            }
            let mut result = ready
                .remove(link)
                .map(Ok)
                .unwrap_or_else(|| source::inspect(link, stop));
            if let Ok(m) = &mut result
                && let Some((_, json)) = &m.details.info
            {
                used += json.len();
                if used > 32 * 1024 * 1024 {
                    m.details.info = None
                }
            }
            sink.send(Event::Scanned(i, result));
        }
    }
    Ok(())
}
pub fn options(m: &Media, opts: &Options) -> Options {
    let mut o = opts.clone();
    o.clip = None;
    if o.format == media::Format::Video {
        if m.audio_only {
            o.format = media::Format::Audio;
            o.quality = 192;
            o.advanced.container = media::Container::Auto
        } else if o.quality > 0 {
            o.quality = m
                .heights
                .iter()
                .copied()
                .find(|h| *h <= o.quality)
                .unwrap_or_default()
        }
    }
    o
}
