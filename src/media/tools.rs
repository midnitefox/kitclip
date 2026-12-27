//! Optional offline tools. Only fixed, digest-pinned upstream archives may be
//! installed. User audio stays on this computer and is decoded in short chunks.
use super::*;
use crate::updater;
use std::fs;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extra {
    #[default]
    Off,
    Transcript,
    Instrumental,
}
struct Pack {
    tag: &'static str,
    name: &'static str,
    sha: &'static str,
    files: &'static [&'static str],
    mb: u32,
}
const ENGINE: Pack = Pack {
    tag: "v1.13.7",
    name: "sherpa-onnx-v1.13.7-win-x64-shared-MD-MinSizeRel-no-tts",
    sha: "de09c00323197c5fe20b05b33ab6d2d83932d925520ffb99c561e639818783a2",
    mb: 16,
    files: &[
        "bin/sherpa-onnx-offline.exe",
        "bin/sherpa-onnx-offline-source-separation.exe",
        "bin/onnxruntime.dll",
        "bin/onnxruntime_providers_shared.dll",
    ],
};
const MUSIC: Pack = Pack {
    tag: "source-separation-models",
    name: "sherpa-onnx-spleeter-2stems-fp16",
    sha: "d54561979bd2e08a51e7dbd99ac36bb47564e089eefd403636dbca93e811bba2",
    mb: 36,
    files: &["accompaniment.fp16.onnx", "vocals.fp16.onnx"],
};
const SPEECH: Pack = Pack {
    tag: "asr-models",
    name: "sherpa-onnx-whisper-tiny",
    sha: "c46116994e539aa165266d96b325252728429c12535eb9d8b6a2b10f129e66b1",
    mb: 117,
    files: &[
        "tiny-tokens.txt",
        "tiny-encoder.int8.onnx",
        "tiny-decoder.int8.onnx",
    ],
};

impl Pack {
    fn path(&self) -> PathBuf {
        updater::bin().join(self.name)
    }
    fn ready(&self) -> bool {
        let root = self.path();
        self.files.iter().all(|p| root.join(p).is_file())
    }
    fn ensure(&self, stop: &AtomicBool, progress: &mut impl FnMut(Status)) -> Result<(), String> {
        if self.ready() {
            return Ok(());
        }
        let bin = updater::bin();
        let fail =
            "Couldn’t install the audio tools. Check the connection and space in Kitclip’s folder.";
        fs::create_dir_all(&bin).map_err(|_| fail)?;
        let work = tempfile::tempdir_in(&bin).map_err(|_| fail)?;
        let file = work.path().join("pack.tar.bz2");
        progress(Status::stage(&format!(
            "Getting offline tools  ·  {} MB",
            self.mb
        )));
        let url = format!(
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/{}/{}.tar.bz2",
            self.tag, self.name
        );
        if updater::get(&url, &file, self.mb as u64 * 1_000_000, stop).is_err() {
            return Err(if stop.load(Ordering::Relaxed) {
                "Canceled"
            } else {
                fail
            }
            .into());
        }
        progress(Status::stage("Verifying offline tools…"));
        if updater::digest(&file)? != self.sha {
            return Err("Audio tool verification failed.".into());
        }
        self.unpack(&file, work.path(), stop)
    }
    fn unpack(&self, file: &Path, dir: &Path, stop: &AtomicBool) -> Result<(), String> {
        let mut tar = updater::command(&updater::system_tool("tar.exe")?);
        tar.current_dir(dir).arg("-xf").arg(file);
        for f in self.files {
            tar.arg(format!("{}/{f}", self.name));
        }
        run(&mut tar, stop, Some(Duration::from_secs(120)), |_| {})?;
        let extracted = dir.join(self.name);
        if !self.files.iter().all(|p| extracted.join(p).is_file()) {
            return Err("Audio tool files missing.".into());
        }
        if fs::rename(extracted, self.path()).is_err() && !self.ready() {
            return Err("Couldn’t save the audio tools.".into());
        }
        Ok(())
    }
}
impl Extra {
    fn pack(self) -> &'static Pack {
        match self {
            Self::Transcript => &SPEECH,
            _ => &MUSIC,
        }
    }
    pub fn needed(self) -> u32 {
        if self == Self::Off {
            return 0;
        }
        [&ENGINE, self.pack()]
            .into_iter()
            .filter(|p| !p.ready())
            .map(|p| p.mb)
            .sum()
    }
}
fn infer(dir: &Path, speech: bool, stop: &AtomicBool) -> Result<String, String> {
    let exe = if speech {
        "sherpa-onnx-offline.exe"
    } else {
        "sherpa-onnx-offline-source-separation.exe"
    };
    let mut cmd = updater::command(&ENGINE.path().join("bin").join(exe));
    cmd.current_dir(dir)
        .args(["--num-threads=1", "--print-args=false"]);
    if speech {
        let model = SPEECH.path().display().to_string();
        cmd.args([
            format!("--whisper-encoder={model}/tiny-encoder.int8.onnx"),
            format!("--whisper-decoder={model}/tiny-decoder.int8.onnx"),
            format!("--tokens={model}/tiny-tokens.txt"),
        ])
        .arg("chunk.wav");
    } else {
        let model = MUSIC.path().display().to_string();
        cmd.args([
            format!("--spleeter-vocals={model}/vocals.fp16.onnx"),
            format!("--spleeter-accompaniment={model}/accompaniment.fp16.onnx"),
        ])
        .args([
            "--input-wav=chunk.wav",
            "--output-vocals-wav=v.wav",
            "--output-accompaniment-wav=a.wav",
        ]);
    }
    let mut result = None;
    run(&mut cmd, stop, Some(Duration::from_secs(300)), |line| {
        if let Ok(v) = serde_json::from_str::<Value>(line)
            && let Some(text) = v["text"].as_str()
        {
            result = Some(text.trim().to_owned())
        }
    })
    .map_err(|_| {
        if stop.load(Ordering::Relaxed) {
            "Canceled"
        } else {
            "Offline audio processing failed."
        }
    })?;
    if speech {
        result.ok_or("No transcript returned.".into())
    } else {
        Ok(String::new())
    }
}
pub fn save(
    mode: Extra,
    local: Option<&Path>,
    m: &Media,
    mut opts: Options,
    folder: &Path,
    stop: &AtomicBool,
    mut progress: impl FnMut(Status) + Send,
) -> Result<PathBuf, String> {
    if m.silent {
        return Err("This video has no audio.".into());
    }
    let speech = mode == Extra::Transcript;
    let work = tempfile::tempdir_in(folder).map_err(|_| "Choose a writable save folder.")?;
    let dir = work.path();
    ENGINE.ensure(stop, &mut progress)?;
    mode.pack().ensure(stop, &mut progress)?;
    let mut start = opts.clip.map_or(0., |r| r.start);
    let mut duration = opts.clip.map(|r| r.end - r.start).or(m.duration);
    let path = if let Some(p) = local {
        p.to_owned()
    } else {
        progress(Status::stage("Getting source audio…"));
        opts.format = Format::Audio;
        opts.quality = 192;
        opts.advanced.container = Container::Flac;
        start = 0.;
        download(m, opts.clone(), dir, stop, &mut progress)?
    };
    if duration.is_none() {
        let mut probe = command("ffprobe")?;
        probe
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "csv=p=0",
            ])
            .arg(&path);
        run(&mut probe, stop, Some(Duration::from_secs(15)), |s| {
            duration = s.parse().ok()
        })?;
    }
    let duration = duration
        .and_then(seconds)
        .ok_or("Couldn’t read audio length.")?;
    let chunk = if speech { 25. } else { 30. };
    let mut text = String::new();
    let mut tracks = String::new();
    let io_error = |_| "Couldn’t write audio. Check available space.";
    for i in 0..(duration / chunk).ceil() as u64 {
        let at = i as f64 * chunk;
        let length = (duration - at).min(chunk);
        let action = if speech {
            "Transcribing"
        } else {
            "Removing vocals"
        };
        if i == 0 {
            progress(Status::stage(action))
        } else {
            progress(Status::percent(action, at / duration * 100.))
        }
        let mut decode = command("ffmpeg")?;
        decode
            .current_dir(dir)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-threads",
                "1",
                "-protocol_whitelist",
                "file",
                "-ss",
                &(start + at).to_string(),
                "-i",
            ])
            .arg(&path)
            .args([
                "-t",
                &length.to_string(),
                "-map",
                "0:a:0",
                "-ac",
                if speech { "1" } else { "2" },
                "-ar",
                if speech { "16000" } else { "44100" },
                "-y",
                "chunk.wav",
            ]);
        run(&mut decode, stop, None, |_| {})?;
        if fs::metadata(dir.join("chunk.wav")).map_err(io_error)?.len() <= 80 {
            break;
        }
        let words = infer(dir, speech, stop)?;
        if speech {
            if !words.is_empty() {
                text += &words;
                text.push('\n')
            }
        } else {
            fs::rename(dir.join("a.wav"), dir.join(format!("{i}.wav"))).map_err(io_error)?;
            tracks += &format!("file '{i}.wav'\n");
        }
    }
    progress(Status::stage(if speech {
        "Saving transcript…"
    } else {
        "Encoding instrumental MP3…"
    }));
    let ext = if speech { "txt" } else { "mp3" };
    let dest = dir.join(format!("result.{ext}"));
    if speech {
        if text.is_empty() {
            return Err("No speech detected.".into());
        }
        fs::write(&dest, text).map_err(io_error)?;
    } else {
        fs::write(dir.join("tracks.txt"), tracks).map_err(io_error)?;
        let mut encode = command("ffmpeg")?;
        encode.current_dir(dir).args([
            "-v",
            "error",
            "-nostdin",
            "-f",
            "concat",
            "-safe",
            "1",
            "-i",
            "tracks.txt",
            "-t",
            &duration.to_string(),
            "-c:a",
            "libmp3lame",
            "-b:a",
            "192k",
            "-threads",
            "1",
            "result.mp3",
        ]);
        run(&mut encode, stop, None, |_| {})?;
    }
    if stop.load(Ordering::Relaxed) {
        return Err("Canceled".into());
    }
    let mut stem = filename(m, &opts, ext);
    if !speech {
        stem += " - Instrumental"
    }
    move_unique(&dest, folder, &stem, ext)
}

#[test]
#[ignore = "requires synthetic speech and pinned archives in an isolated portable test build"]
fn offline_audio_tools() {
    use std::sync::atomic::AtomicBool;
    let qa = PathBuf::from(std::env::var_os("KITCLIP_AUDIO_FIXTURES").unwrap());
    let bin = updater::bin();
    assert!(bin.starts_with(&qa));
    let stop = AtomicBool::new(false);
    for (i, pack) in [&ENGINE, &MUSIC, &SPEECH].into_iter().enumerate() {
        if pack.ready() {
            continue;
        }
        let archive = qa.join(format!("{i}.tar.bz2"));
        assert_eq!(updater::digest(&archive).unwrap(), pack.sha);
        let dir = tempfile::tempdir_in(&bin).unwrap();
        pack.unpack(&archive, dir.path(), &stop).unwrap();
        assert!(pack.ready());
    }
    let work = tempfile::tempdir().unwrap();
    let path = work.path().join("pattern.mp4");
    let ok = command("ffmpeg")
        .unwrap()
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=256x144:rate=24",
            "-i",
        ])
        .arg(qa.join("speech.wav"))
        .args([
            "-threads",
            "1",
            "-c:v",
            "libx264",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&path)
        .output()
        .unwrap();
    assert!(ok.status.success());
    let m = local::inspect(&path, &stop).unwrap();
    let opts = Options {
        format: Format::Audio,
        quality: 192,
        advanced: Default::default(),
        clip: None,
    };
    let mut steps = vec![];
    let text = save(
        Extra::Transcript,
        Some(&path),
        &m,
        opts.clone(),
        work.path(),
        &stop,
        |s| steps.push(s.0),
    )
    .unwrap();
    let words = fs::read_to_string(text).unwrap().to_lowercase();
    assert!(words.contains("fox") && words.contains("forest"), "{words}");
    let file = save(
        Extra::Instrumental,
        Some(&path),
        &m,
        opts,
        work.path(),
        &stop,
        |s| steps.push(s.0),
    )
    .unwrap();
    assert!(file.metadata().unwrap().len() > 10000);
    assert!(file.extension().unwrap() == "mp3");
    println!("Offline speech and accompaniment OK. {steps:?}");
}
