//! Download only verified yt-dlp Windows builds. Never replace a PATH installation.
pub mod app;
mod verify;
pub(crate) use verify::digest;

use crate::process;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};

pub static MEDIA: RwLock<()> = RwLock::new(());
const LOCKED: &str = "Downloader in use. Try again when idle.";
const IO: &str = "Can’t write to Kitclip’s bin folder.";
const NETWORK: &str = "Update check failed. Try again later.";
const INVALID: &str = "Couldn’t verify the yt-dlp update.";
const PREVIOUS: &str = "yt-dlp.previous.exe";

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Preferences {
    pub app_daily: bool,
    pub app_last: u64,
    pub app_tag: String,
    pub daily: bool,
    pub install: bool,
    pub nightly: bool,
    pub backup: bool,
    pub last: u64,
    pub version: String,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            app_daily: true,
            app_last: 0,
            app_tag: String::new(),
            daily: true,
            install: true,
            nightly: false,
            backup: true,
            last: 0,
            version: String::new(),
        }
    }
}
impl Preferences {
    pub fn app_due(&self, now: u64) -> bool {
        self.app_daily
            && (self.app_last == 0 || self.app_last > now || now - self.app_last >= 86400)
    }
    pub fn due(&self, now: u64) -> bool {
        self.daily && (self.last == 0 || self.last > now || now - self.last >= 86400)
    }
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Automatic,
    Check,
    Install,
    Retry,
    Rollback,
}
#[derive(Debug)]
pub struct Report {
    pub version: String,
    pub available: Option<String>,
    pub message: String,
}

pub fn bin() -> PathBuf {
    std::env::current_exe()
        .expect("executable path")
        .parent()
        .unwrap()
        .join("bin")
}
pub fn has_backup(dir: &Path) -> bool {
    dir.join(PREVIOUS).is_file() && dir.join("yt-dlp.previous.sha256").is_file()
}
fn version(s: &str) -> Option<[u32; 4]> {
    let parts: Vec<_> = s.split('.').collect();
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    let mut result = [0; 4];
    for (i, part) in parts.iter().enumerate() {
        if !part.bytes().all(|c| c.is_ascii_digit()) || part.is_empty() || part.len() > 6 {
            return None;
        }
        result[i] = part.parse().ok()?;
    }
    (result[0] >= 2023 && (1..=12).contains(&result[1]) && (1..=31).contains(&result[2]))
        .then_some(result)
}
pub(crate) fn command(path: &Path) -> Command {
    let mut c = Command::new(path);
    c.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    c
}
fn probe(path: &Path, stop: &AtomicBool) -> Result<String, String> {
    let mut output = String::new();
    let mut cmd = command(path);
    cmd.args(["--ignore-config", "--no-plugin-dirs", "--version"]);
    process::run(&mut cmd, stop, Some(Duration::from_secs(25)), |s| {
        output.push_str(s)
    })
    .map_err(|_| "Couldn’t start yt-dlp.")?;
    version(&output).ok_or(INVALID)?;
    Ok(output)
}
pub(crate) fn get(url: &str, file: &Path, max: u64, stop: &AtomicBool) -> Result<(), String> {
    // Use the Windows copy of curl, with its configuration disabled. No pasted link
    // or media data is sent to GitHub. Only fixed repositories and numeric tags.
    let curl = system_tool("curl.exe")?;
    let mut cmd = command(&curl);
    cmd.args([
        "-q",
        "--silent",
        "--fail",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--max-redirs",
        "6",
        "--connect-timeout",
        "12",
        "--max-time",
        "150",
        "--limit-rate",
        "5M",
        "--user-agent",
        "Kitclip-updater",
        "--max-filesize",
        &max.to_string(),
        "--output",
    ])
    .arg(file)
    .arg(url);
    process::run(&mut cmd, stop, Some(Duration::from_secs(155)), |_| {}).map_err(|_| NETWORK)?;
    if fs::metadata(file).map_err(|_| NETWORK)?.len() > max {
        return Err(INVALID.into());
    }
    Ok(())
}
pub(crate) fn system_tool(name: &str) -> Result<PathBuf, String> {
    let mut system = [0u16; 512];
    let size = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(system.as_mut_ptr(), 512)
    };
    if size == 0 || size >= 512 {
        return Err(NETWORK.into());
    }
    Ok(PathBuf::from(String::from_utf16_lossy(&system[..size as usize])).join(name))
}
fn bytes(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|_| NETWORK.to_owned())
}

fn release(dir: &Path, nightly: bool, stop: &AtomicBool) -> Result<(String, String), String> {
    let repo = if nightly {
        "yt-dlp-nightly-builds"
    } else {
        "yt-dlp"
    };
    let meta = dir.join("release.json");
    get(
        &format!("https://api.github.com/repos/yt-dlp/{repo}/releases/latest"),
        &meta,
        1024 * 1024,
        stop,
    )?;
    let info: serde_json::Value = serde_json::from_slice(&bytes(&meta)?).map_err(|_| NETWORK)?;
    let tag = info["tag_name"].as_str().ok_or(INVALID)?;
    version(tag).ok_or(INVALID)?;
    Ok((
        tag.to_owned(),
        format!("https://github.com/yt-dlp/{repo}/releases/download/{tag}"),
    ))
}

fn replace(
    bin: &Path,
    work: &Path,
    candidate: &Path,
    expected: &str,
    tag: Option<&str>,
    keep: bool,
    stop: &AtomicBool,
) -> Result<String, String> {
    if verify::digest(candidate)? != expected {
        return Err(INVALID.into());
    }
    let incoming = probe(candidate, stop)?;
    if tag.is_some_and(|v| v != incoming) {
        return Err(INVALID.into());
    }
    let target = bin.join("yt-dlp.exe");
    let _guard = MEDIA.try_write().map_err(|_| LOCKED)?;
    if stop.load(Ordering::Relaxed) {
        return Err("Canceled".into());
    }
    // Keep the old file until the replacement has also run at the final path.
    // Both copies and the atomic rename are on the same volume.
    let old = work.join("old.exe");
    fs::copy(&target, &old).map_err(|_| IO)?;
    let old_hash = verify::digest(&old)?;
    if keep {
        fs::write(work.join("old.sha256"), &old_hash).map_err(|_| IO)?;
    }
    if verify::digest(candidate)? != expected {
        return Err(INVALID.into());
    }
    if stop.load(Ordering::Relaxed) {
        return Err("Canceled".into());
    }
    fs::rename(candidate, &target).map_err(|_| LOCKED)?;
    let mut prior = old.clone();
    let verified = probe(&target, &AtomicBool::new(false)).as_ref() == Ok(&incoming);
    // Preserve the existing rollback point until the new executable works.
    let archived = !keep
        || (verified && fs::rename(&old, bin.join(PREVIOUS)).is_ok() && {
            prior = bin.join(PREVIOUS);
            fs::rename(work.join("old.sha256"), bin.join("yt-dlp.previous.sha256")).is_ok()
        });
    if !verified || !archived {
        if fs::rename(&prior, &target).is_err() {
            let _ = fs::copy(&prior, bin.join("yt-dlp.recovery.exe"));
            return Err("Couldn’t restore yt-dlp. Check the backup in bin.".into());
        }
        return Err("Update failed. Previous version restored.".into());
    }
    if !keep {
        let _ = fs::remove_file(bin.join(PREVIOUS));
        let _ = fs::remove_file(bin.join("yt-dlp.previous.sha256"));
    }
    Ok(incoming)
}
pub fn run(
    bin: &Path,
    prefs: &Preferences,
    request: Request,
    stop: &AtomicBool,
) -> Result<Report, String> {
    let exe = bin.join("yt-dlp.exe");
    if !exe.is_file() || exe.is_symlink() || bin.is_symlink() {
        return Err("Use the portable package to update yt-dlp.".into());
    }
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(bin.join(".update-lock"))
        .map_err(|_| IO)?;
    lock.try_lock().map_err(|_| "Another update is running.")?;
    let work = tempfile::Builder::new()
        .prefix(".kitclip-")
        .tempdir_in(bin)
        .map_err(|_| IO)?;
    let dir = work.path();
    let candidate = dir.join("yt-dlp.exe");
    if request == Request::Rollback {
        let hash = fs::read_to_string(bin.join("yt-dlp.previous.sha256"))
            .map_err(|_| "No backup available.")?;
        fs::copy(bin.join(PREVIOUS), &candidate).map_err(|_| "No backup available.")?;
        let version = replace(bin, dir, &candidate, &hash, None, false, stop)?;
        return Ok(Report {
            version,
            available: None,
            message: "Restored. Automatic installation paused.".into(),
        });
    }
    let current = probe(&exe, stop)?;
    let (tag, base) = release(dir, prefs.nightly, stop)?;
    let installed = version(&current).ok_or(INVALID)?;
    let latest = version(&tag).ok_or(INVALID)?;
    let channel_change =
        !prefs.nightly && current.split('.').count() == 4 && tag.split('.').count() == 3;
    if current == tag || (installed >= latest && !channel_change) {
        return Ok(Report {
            version: current,
            available: None,
            message: "Up to date".into(),
        });
    }
    if !prefs.install && matches!(request, Request::Automatic | Request::Check) {
        return Ok(Report {
            version: current,
            available: Some(tag.clone()),
            message: format!("Available  {tag}"),
        });
    }
    let manifest = dir.join("SHA2-256SUMS");
    let signature = dir.join("SHA2-256SUMS.sig");
    get(&format!("{base}/SHA2-256SUMS"), &manifest, 65536, stop)?;
    get(&format!("{base}/SHA2-256SUMS.sig"), &signature, 4096, stop)?;
    let expected = verify::expected(&bytes(&manifest)?, &bytes(&signature)?)?;
    get(
        &format!("{base}/yt-dlp.exe"),
        &candidate,
        64 * 1024 * 1024,
        stop,
    )?;
    let version = replace(
        bin,
        dir,
        &candidate,
        &expected,
        Some(&tag),
        prefs.backup,
        stop,
    )?;
    Ok(Report {
        version,
        available: None,
        message: "Verified and installed".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn schedule_and_version_order() {
        let mut p = Preferences {
            last: 100,
            ..Default::default()
        };
        assert!(!p.due(86499));
        assert!(p.due(86500));
        let mut legacy: Preferences = serde_json::from_str(r#"{"daily":false}"#).unwrap();
        assert!(legacy.app_due(10) && !legacy.daily);
        legacy.app_last = 10;
        assert!(!legacy.app_due(86409) && legacy.app_due(86410));
        legacy.app_daily = false;
        let saved: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert!(!saved.app_due(100000));
        p.daily = false;
        assert!(!p.due(100000));
        assert!(version("2026.12.12") > version("2026.12.06"));
        assert!(version("2026.12.14.235905") > version("2026.12.14"));
        assert!(version("2026.12.14/other").is_none());
    }
    #[test]
    fn bad_update_leaves_both_installed_and_backup_intact() {
        let bin = tempfile::tempdir().unwrap();
        let dir = bin.path();
        let work = tempfile::tempdir_in(dir).unwrap();
        let incoming = work.path().join("yt-dlp.exe");
        fs::write(dir.join("yt-dlp.exe"), b"installed").unwrap();
        fs::write(dir.join(PREVIOUS), b"backup").unwrap();
        fs::write(&incoming, b"incomplete").unwrap();
        let result = replace(
            dir,
            work.path(),
            &incoming,
            "invalid",
            None,
            true,
            &AtomicBool::new(false),
        );
        assert_eq!(result.unwrap_err(), INVALID);
        assert_eq!(fs::read(dir.join("yt-dlp.exe")).unwrap(), b"installed");
        assert_eq!(fs::read(dir.join(PREVIOUS)).unwrap(), b"backup");
    }

    #[test]
    #[ignore = "requires GitHub and a local staged copy of the packaged tools"]
    fn live_update() {
        let base = Path::new("target/updater-qa/sandbox");
        assert!(base.is_dir());
        let stop = AtomicBool::new(false);
        let current = probe(&base.join("yt-dlp.exe"), &stop).unwrap();
        let p = Preferences::default();
        let report = run(base, &p, Request::Install, &stop).unwrap();
        println!("{current} to {}", report.version);
        assert!(version(&report.version) >= version(&current));
        if current != report.version {
            assert!(has_backup(base));
            let copy = tempfile::tempdir().unwrap();
            for f in ["yt-dlp.exe", PREVIOUS, "yt-dlp.previous.sha256"] {
                fs::copy(base.join(f), copy.path().join(f)).unwrap();
            }
            let reverted = run(copy.path(), &p, Request::Rollback, &stop).unwrap();
            assert_eq!(current, reverted.version);
        }
    }
}
