use super::*;
use crate::process;
use std::{
    io::Write,
    process::Stdio,
    sync::{Arc, mpsc},
    time::Instant,
};

#[derive(Clone, Debug, Default)]
pub struct Details {
    pub plan: super::preview_source::Plan,
    pub heat: Vec<(f64, f64, f64)>,
    pub size: Option<u64>,
    pub sizes: Vec<(u64, u64)>,
    pub direct: bool,
    pub local_height: u64,
    // Only cache output of our extractor, never user-provided JSON.
    pub info: Option<(Instant, Arc<str>)>,
}
fn bytes(f: &Value, d: f64) -> Option<u64> {
    f["filesize"]
        .as_u64()
        .or_else(|| f["filesize_approx"].as_u64())
        .or_else(|| Some((f["tbr"].as_f64()? * 125. * d) as u64))
        .filter(|&v| v > 0)
}
impl Details {
    pub(super) fn parse(info: &Value) -> Self {
        let d = info["duration"].as_f64().unwrap_or_default();
        let heat = info["heatmap"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| {
                let (s, e, h) = (
                    v["start_time"].as_f64()?,
                    v["end_time"].as_f64()?,
                    v["value"].as_f64()?,
                );
                (s >= 0. && s < d && e > s && h >= 0.).then_some((s, e.min(d), h.min(1.)))
            })
            .collect();
        let formats = info["formats"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let audio = formats
            .iter()
            .rev()
            .find(|f| f["vcodec"] == "none" && f["acodec"] != "none")
            .and_then(|f| bytes(f, d))
            .unwrap_or(0);
        let sizes = formats
            .iter()
            .rev()
            .filter(|f| f["vcodec"] != "none")
            .filter_map(|f| {
                let height = f["height"].as_u64()?;
                let total =
                    bytes(f, d)?.saturating_add(if f["acodec"] == "none" { audio } else { 0 });
                Some((height, total))
            })
            .collect::<Vec<_>>();
        let size = bytes(info, d).or_else(|| sizes.first().map(|i| i.1));
        Self {
            heat,
            size,
            sizes,
            ..Default::default()
        }
    }
}
pub fn size(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.2} GB", bytes as f64 / 1e9)
    } else if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1e6)
    } else {
        format!("{} KB", bytes.div_ceil(1000))
    }
}
impl Media {
    pub fn estimate(&self, opts: &Options) -> Option<u64> {
        let duration = self.duration.unwrap_or_default();
        let length = opts.clip.map_or(duration, |r| r.end - r.start);
        if opts.format == Format::Audio && length > 0. {
            return match opts.advanced.container {
                Container::Auto => Some((length * opts.quality as f64 * 125.) as u64),
                Container::Wav => Some((length * 192000.) as u64),
                _ => None,
            };
        }
        if opts.advanced.h3.is_some() {
            return None;
        }
        let bytes = if opts.quality == 0 {
            self.details.size?
        } else {
            self.details.sizes.iter().find(|s| s.0 == opts.quality)?.1
        };
        Some(if duration > 0. {
            (length / duration * bytes as f64) as u64
        } else {
            bytes
        })
    }
    pub fn peak(&self) -> Option<f64> {
        let &(s, e, _) = self
            .details
            .heat
            .iter()
            .filter(|v| v.2 > 0.)
            .max_by(|a, b| a.2.total_cmp(&b.2))?;
        Some((s + e) * 0.5)
    }
}

fn probe(url: &str, stop: &AtomicBool) -> Option<Value> {
    let mut cmd = command("ffprobe").ok()?;
    cmd.args([
        "-v",
        "error",
        "-protocol_whitelist",
        "http,https,tcp,tls",
        "-rw_timeout",
        "4500000",
        "-show_entries",
        "format=duration,size,format_name:stream=codec_type,height,avg_frame_rate",
        "-of",
        "json",
        url,
    ]);
    let mut result = String::new();
    run(&mut cmd, stop, Some(Duration::from_secs(7)), |s| {
        result.push_str(s)
    })
    .ok()?;
    serde_json::from_str(&result).ok()
}
fn apply_probe(m: &mut Media, v: &Value) {
    m.duration = v["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .and_then(seconds);
    m.details.size = v["format"]["size"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .or(m.details.size);
    if let Some(streams) = v["streams"].as_array() {
        m.silent = !streams.iter().any(|s| s["codec_type"] == "audio");
        m.audio_only = !streams.iter().any(|s| s["codec_type"] == "video");
        if let Some(video) = streams.iter().find(|s| s["codec_type"] == "video") {
            m.frame_interval = video["avg_frame_rate"].as_str().and_then(|s| {
                let (n, d) = s.split_once('/')?;
                seconds(d.parse::<f64>().ok()? / n.parse::<f64>().ok()?)
            });
            if m.heights.is_empty()
                && let Some(h) = video["height"].as_u64()
            {
                m.heights.push(h);
            }
        }
    }
}
pub fn direct(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| {
        matches!(
            u.path().to_ascii_lowercase().rsplit('.').next(),
            Some("mp4" | "webm" | "mov" | "m4v" | "mkv" | "mp3" | "m4a" | "wav" | "flac" | "ogg")
        )
    })
}
fn file(url: &str, stop: &AtomicBool) -> Option<Media> {
    let u = Url::parse(url).ok()?;
    let name = u.path_segments()?.next_back()?.rsplit_once('.')?.0;
    let data = probe(url, stop)?;
    if !matches!(
        data["format"]["format_name"].as_str(),
        Some("mov,mp4,m4a,3gp,3g2,mj2" | "matroska,webm" | "mp3" | "wav" | "flac" | "ogg")
    ) {
        return None;
    }
    let mut m = describe(url.into(), &serde_json::json!({"title":name})).ok()?;
    apply_probe(&mut m, &data);
    m.duration?;
    m.preview = Some(url.into());
    m.details.direct = true;
    m.details.plan.direct(url, m.details.size);
    Some(m)
}

fn reader() -> Result<Command, String> {
    let mut cmd = ytdlp()?;
    cmd.args([
        "--dump-json",
        "--no-progress",
        "--extractor-retries",
        "1",
        "--batch-file",
        "-",
    ])
    .stdin(Stdio::piped());
    Ok(cmd)
}
fn read_one(
    url: &str,
    stop: &AtomicBool,
    (mut child, job): (std::process::Child, process::Job),
) -> Result<Media, String> {
    let _guard = crate::updater::MEDIA.read().unwrap();
    writeln!(child.stdin.take().unwrap(), "{url}")
        .map_err(|_| "Couldn’t start the link reader.")?;
    let mut metadata = None;
    process::collect(child, job, stop, Some(Duration::from_secs(55)), |line| {
        if metadata.is_none()
            && line.starts_with('{')
            && let Ok(value) = serde_json::from_str::<Value>(line)
        {
            metadata = Some(describe(url.into(), &value).map(|mut m| {
                if line.len() <= 8 * 1024 * 1024 && !m.details.direct {
                    m.details.info = Some((Instant::now(), Arc::from(line)));
                }
                m
            }));
        }
    })?;
    let mut m = metadata.ok_or("No media found. Try a direct link to a video or post.")??;
    if m.duration.is_none()
        && let Some(preview) = &m.preview
        && let Some(data) = probe(preview, stop)
    {
        apply_probe(&mut m, &data)
    }
    Ok(m)
}

// A single idle reader can unpack while the user finds a link. No URL,
// clipboard access or network request until an explicit paste.
pub type Warm = mpsc::Sender<(String, Arc<AtomicBool>, mpsc::Sender<Result<Media, String>>)>;
pub fn warm() -> Warm {
    let (tx, rx) = mpsc::channel();
    let tx: Warm = tx;
    std::thread::spawn(move || {
        if let Ok(mut cmd) = reader()
            && let Ok(pair) = process::spawn(&mut cmd)
            && let Ok((url, stop, reply)) = rx.recv_timeout(Duration::from_secs(120))
        {
            let _ = reply.send(read_one(&url, &stop, pair));
        }
    });
    tx
}
pub fn lookup(input: &str, stop: &Arc<AtomicBool>, warm: Option<Warm>) -> Result<Media, String> {
    let url = web_url(input).ok_or("Paste a valid media link.")?;
    if let Some(tx) = warm.filter(|_| !direct(&url)) {
        let (answer, rx) = mpsc::channel();
        if tx.send((url.clone(), stop.clone(), answer)).is_ok()
            && let Ok(result) = rx.recv()
        {
            return result;
        }
    }
    inspect(&url, stop)
}
pub fn inspect(input: &str, stop: &AtomicBool) -> Result<Media, String> {
    let url = web_url(input).ok_or("Paste an HTTP or HTTPS link without embedded credentials.")?;
    if direct(&url)
        && let Some(m) = file(&url, stop)
    {
        return Ok(m);
    }
    if stop.load(Ordering::Relaxed) {
        return Err("Canceled".into());
    }
    read_one(&url, stop, process::spawn(&mut reader()?)?)
}

// Amortize extractor startup across a bounded group. Never assume its output
// order: a failed URL may have no JSON and redirects can change the source.
pub fn many(links: &[String], stop: &AtomicBool) -> std::collections::HashMap<String, Media> {
    let mut ready = std::collections::HashMap::new();
    let urls = links.iter().filter(|s| !direct(s)).collect::<Vec<_>>();
    if urls.len() < 2 || stop.load(Ordering::Relaxed) {
        return ready;
    }
    let _guard = crate::updater::MEDIA.read().unwrap();
    let Ok(mut cmd) = reader() else { return ready };
    cmd.arg("--ignore-errors");
    let Ok((mut child, job)) = process::spawn(&mut cmd) else {
        return ready;
    };
    let mut stdin = child.stdin.take().unwrap();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            for url in urls {
                if writeln!(stdin, "{url}").is_err() {
                    break;
                }
            }
        });
        let mut cache_bytes = 0;
        let _ = process::collect(
            child,
            job,
            stop,
            Some(Duration::from_secs(55 * links.len() as u64)),
            |line| {
                if let Ok(info) = serde_json::from_str::<Value>(line)
                    && let Some(url) = info["original_url"].as_str().and_then(web_url)
                    && links.contains(&url)
                    && let Ok(mut m) = describe(url.clone(), &info)
                    && m.duration.is_some()
                {
                    cache_bytes += line.len();
                    if cache_bytes <= 16 * 1024 * 1024 {
                        m.details.info = Some((Instant::now(), Arc::from(line)))
                    }
                    ready.insert(url, m);
                }
            },
        );
    });
    ready
}
