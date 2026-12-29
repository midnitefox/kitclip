//! Public Windows builds only. GitHub supplies the asset hash and the
//! pinned publisher key authenticates both that hash and the chosen version.
use serde_json::Value;
use std::{
    fs::{self, File},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::Path,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ, MoveFileW};

const FEED: &str = "https://api.github.com/repos/midnitefox/kitclip/releases/latest";
const BASE: &str = "https://github.com/midnitefox/kitclip/releases/download";
const NAME: &str = "Kitclip-Windows-x64.update";
const INVALID: &str = "Couldn't verify the Kitclip update. Your app is unchanged.";
const WRITE: &str =
    "Can't update here. Close other copies and check that the Kitclip folder is writable.";
const LIMIT: u64 = 32 * 1024 * 1024;

fn version(tag: &str) -> Option<[u32; 3]> {
    let mut pieces = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut result = [0; 3];
    for (i, part) in result.iter_mut().enumerate() {
        let Some(piece) = pieces.next() else {
            return (i == 2).then_some(result);
        };
        if piece.is_empty() || piece.len() > 6 || !piece.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *part = piece.parse().ok()?;
    }
    pieces.next().is_none().then_some(result)
}
pub fn newer(tag: &str) -> bool {
    version(tag).is_some_and(|v| v > version(env!("CARGO_PKG_VERSION")).unwrap())
}

#[derive(Copy, Clone)]
pub enum Stage {
    Download,
    Verify,
    Restart,
}
impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Download => "Downloading Kitclip…",
            Self::Verify => "Verifying Kitclip…",
            Self::Restart => "Restarting Kitclip…",
        }
    }
}

struct Release {
    tag: String,
    size: u64,
    sha256: String,
}

fn select(data: &Value) -> Option<Release> {
    select_for(data, env!("CARGO_PKG_VERSION"))
}
fn select_for(data: &Value, installed: &str) -> Option<Release> {
    if data["draft"] != false || data["prerelease"] != false {
        return None;
    }
    let tag = data["tag_name"].as_str()?;
    if !tag.starts_with('v') || version(tag)? <= version(installed)? {
        return None;
    }
    let assets = data["assets"].as_array()?;
    let file = |name: &str| {
        assets
            .iter()
            .find(|a| a["state"] == "uploaded" && a["name"] == name)
    };
    let asset = file(NAME)?;
    let sig = file(&format!("{NAME}.sig"))?;
    let size = asset["size"].as_u64()?;
    let digest = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    if sig["size"] != 384
        || !(50_000..=LIMIT).contains(&size)
        || digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    Some(Release {
        tag: tag.into(),
        size,
        sha256: digest.to_ascii_lowercase(),
    })
}
fn latest(stop: &AtomicBool) -> Result<Value, String> {
    let dir = tempfile::tempdir().map_err(|_| WRITE)?;
    let file = dir.path().join("release.json");
    super::get(FEED, &file, 1024 * 1024, stop)?;
    serde_json::from_slice(&fs::read(file).map_err(|_| INVALID)?).map_err(|_| INVALID.into())
}
pub fn check(stop: &AtomicBool) -> Option<String> {
    let data = latest(stop).ok()?;
    let tag = data["tag_name"].as_str()?;
    version(tag)?;
    if !newer(tag) {
        return Some(String::new());
    }
    select(&data).map(|r| r.tag)
}

fn validate(path: &Path, release: &Release, signature: &[u8]) -> Result<File, String> {
    let guard = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .open(path)
        .map_err(|_| WRITE)?;
    if guard.metadata().map_err(|_| INVALID)?.len() != release.size
        || super::digest(path)? != release.sha256
    {
        return Err(INVALID.into());
    }
    super::verify::windows_update(&release.tag, &release.sha256, signature)?;
    Ok(guard)
}

// Move within one directory, never overwriting an unrelated file. Windows
// permits renaming a running image but cannot delete it until this app exits.
fn rename(from: &Path, to: &Path) -> bool {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    unsafe { MoveFileW(wide(from).as_ptr(), wide(to).as_ptr()) != 0 }
}
fn replace(
    current: &Path,
    candidate: &Path,
    launch: impl FnOnce(&Path) -> bool,
) -> Result<(), String> {
    let backup = candidate.with_extension("bak");
    if !rename(current, &backup) {
        return Err(WRITE.into());
    }
    if rename(candidate, current) {
        if launch(current) {
            return Ok(());
        }
        // Move the failed candidate back under its temporary guard.
        if !rename(current, candidate) {
            return Err(
                "Restart failed. The original Kitclip is in the .bak file beside it.".into(),
            );
        }
    }
    if rename(&backup, current) {
        Err("Update failed. Previous version restored.".into())
    } else {
        Err("Couldn't restore Kitclip. The original is in the .bak file in its folder.".into())
    }
}
fn launch(path: &Path) -> bool {
    let Ok(mut child) = Command::new(path)
        .current_dir(path.parent().unwrap())
        .spawn()
    else {
        return false;
    };
    // Keep the original running through startup, including early initialization failures.
    std::thread::sleep(Duration::from_millis(750));
    !matches!(child.try_wait(), Ok(Some(_)))
}

pub fn install(tag: &str, stop: &AtomicBool, progress: impl Fn(Stage)) -> Result<(), String> {
    let current = std::env::current_exe().map_err(|_| WRITE)?;
    let release = select(&latest(stop)?)
        .filter(|r| r.tag == tag)
        .ok_or("Release changed. Check for updates again.")?;
    apply(&current, &release, stop, progress, super::get, launch)
}

fn apply(
    current: &Path,
    release: &Release,
    stop: &AtomicBool,
    progress: impl Fn(Stage),
    fetch: impl Fn(&str, &Path, u64, &AtomicBool) -> Result<(), String>,
    launch: impl FnOnce(&Path) -> bool,
) -> Result<(), String> {
    let folder = current.parent().ok_or(WRITE)?;
    if !current
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("Kitclip.exe"))
        || fs::symlink_metadata(current)
            .map_err(|_| WRITE)?
            .is_symlink()
    {
        return Err("Run Kitclip.exe from the extracted Kitclip folder to update.".into());
    }
    // An exclusive sidecar lock also covers the verification and restart window.
    let _lock = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE)
        .open(folder.join(".kitclip-update.lock"))
        .map_err(|_| WRITE)?;
    let candidate = tempfile::Builder::new()
        .prefix(concat!("Kitclip-v", env!("CARGO_PKG_VERSION"), "-"))
        .suffix(".tmp")
        .tempfile_in(folder)
        .map_err(|_| WRITE)?
        .into_temp_path();
    let signature = tempfile::NamedTempFile::new()
        .map_err(|_| WRITE)?
        .into_temp_path();
    let url = format!("{BASE}/{}/{NAME}", release.tag);
    progress(Stage::Download);
    fetch(&format!("{url}.sig"), &signature, 16 * 1024, stop)?;
    fetch(&url, &candidate, release.size, stop)?;
    progress(Stage::Verify);
    let sig = fs::read(&signature).map_err(|_| INVALID)?;
    let _guard = validate(&candidate, release, &sig)?;
    if stop.load(Ordering::Relaxed) {
        return Err("Update canceled.".into());
    }
    progress(Stage::Restart);
    replace(current, &candidate, |path| {
        // Reopen at the final path, denying writes and renames during launch.
        let Ok(_pinned) = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)
        else {
            return false;
        };
        super::digest(path).is_ok_and(|hash| hash == release.sha256) && launch(path)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    #[test]
    fn stable_windows_releases_only() {
        let row = serde_json::json!({"draft":false,"prerelease":false,"tag_name":"v99.10.1",
            "assets":[{"state":"uploaded","name":NAME,"size":100000,"digest":format!("sha256:{}","a".repeat(64))},
                      {"state":"uploaded","name":format!("{NAME}.sig"),"size":384}]});
        assert_eq!(select(&row).unwrap().tag, "v99.10.1");
        assert!(version("v1.10.0") > version("v1.9.9"));
        for path in [
            "/prerelease",
            "/draft",
            "/tag_name",
            "/assets/0/digest",
            "/assets/0/state",
            "/assets/0/size",
            "/assets/0/name",
            "/assets/1/size",
            "/assets/1/name",
        ] {
            let mut invalid = row.clone();
            *invalid.pointer_mut(path).unwrap() = Value::Null;
            assert!(select(&invalid).is_none());
        }
        for tag in [
            "v1.0.0",
            env!("CARGO_PKG_VERSION"),
            "v99.99/other",
            "v99.10.1-rc1",
        ] {
            let mut invalid = row.clone();
            invalid["tag_name"] = tag.into();
            assert!(select(&invalid).is_none());
        }
    }

    #[test]
    fn failed_launch_and_busy_folder_preserve_current_app() {
        let dir = tempfile::tempdir().unwrap();
        let current = dir.path().join("Kitclip.exe");
        let candidate = dir.path().join("new.tmp");
        fs::write(&current, b"original").unwrap();
        fs::write(&candidate, b"update").unwrap();
        let guard = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&current)
            .unwrap();
        assert!(replace(&current, &candidate, |_| panic!("must not launch")).is_err());
        drop(guard);
        assert!(
            replace(&current, &candidate, |path| {
                assert_eq!(fs::read(path).unwrap(), b"update");
                false
            })
            .is_err()
        );
        assert_eq!(fs::read(current).unwrap(), b"original");
        assert_eq!(fs::read(candidate).unwrap(), b"update");
    }

    #[test]
    fn running_image_can_be_replaced() {
        const CHILD: &str = "KITCLIP_SWAP_CHILD";
        let current = std::env::current_exe().unwrap();
        if std::env::var_os(CHILD).is_some() {
            assert_eq!(current.file_name().unwrap(), "Kitclip.exe");
            let next = current.with_file_name("incoming.tmp");
            fs::copy(&current, &next).unwrap();
            let _guard = File::options()
                .read(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
                .open(&next)
                .unwrap();
            replace(&current, &next, |path| {
                let _pinned = File::options()
                    .read(true)
                    .share_mode(FILE_SHARE_READ)
                    .open(path)
                    .unwrap();
                Command::new(path)
                    .arg("--list")
                    .stdout(Stdio::null())
                    .status()
                    .unwrap()
                    .success()
            })
            .unwrap();
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Kitclip.exe");
        fs::copy(&current, &exe).unwrap();
        let result = Command::new(&exe)
            .env(CHILD, "1")
            .args([
                "--exact",
                "updater::app::tests::running_image_can_be_replaced",
                "--nocapture",
            ])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            super::super::digest(&exe),
            super::super::digest(&dir.path().join("incoming.bak"))
        );
        assert!(dir.path().join("incoming.bak").is_file());
    }

    fn exercise_update(asset: &Release, online: bool) {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path();
        let exe = folder.join("Kitclip.exe");
        fs::write(&exe, b"old build").unwrap();
        fs::create_dir(folder.join("data")).unwrap();
        fs::write(folder.join("data/settings.json"), b"settings").unwrap();
        let expected = Path::new("dist").join(&asset.tag).join(NAME);
        let stop = AtomicBool::new(false);
        apply(
            &exe,
            asset,
            &stop,
            |_| {},
            |url, path, max, stop| {
                if online {
                    return super::super::get(url, path, max, stop);
                }
                let source = expected.with_file_name(url.rsplit('/').next().unwrap());
                fs::copy(source, path).unwrap();
                Ok(())
            },
            |path| path == exe && fs::read(path).unwrap() == fs::read(&expected).unwrap(),
        )
        .unwrap();
        assert_eq!(fs::read(&exe).unwrap(), fs::read(expected).unwrap());
        assert_eq!(
            fs::read(folder.join("data/settings.json")).unwrap(),
            b"settings"
        );
        let backup = fs::read_dir(folder)
            .unwrap()
            .flatten()
            .find(|f| f.path().extension().is_some_and(|e| e == "bak"))
            .unwrap();
        assert_eq!(fs::read(backup.path()).unwrap(), b"old build");
        assert_eq!(fs::read_dir(folder).unwrap().count(), 3);
    }

    #[test]
    #[ignore = "Run against GitHub after publishing. Only writes to a disposable folder."]
    fn published_update_in_temp_folder() {
        let data = latest(&AtomicBool::new(false)).unwrap();
        let asset = select_for(&data, "0.0.0").unwrap();
        assert_eq!(asset.tag, concat!("v", env!("CARGO_PKG_VERSION")));
        exercise_update(&asset, true);
    }

    #[test]
    #[ignore = "Run after signing the public Windows update"]
    fn validate_release_package() {
        let dir = Path::new("dist").join(concat!("v", env!("CARGO_PKG_VERSION")));
        let sig = fs::read(dir.join(format!("{NAME}.sig"))).unwrap();
        let payload = dir.join(NAME);
        let mut asset = Release {
            tag: format!("v{}", env!("CARGO_PKG_VERSION")),
            sha256: super::super::digest(&payload).unwrap(),
            size: fs::metadata(&payload).unwrap().len(),
        };
        exercise_update(&asset, false);
        assert!(validate(&payload, &asset, &sig).is_ok());
        assert!(validate(&payload, &asset, &[0; 384]).is_err());
        asset.tag = "v100.0.0".into();
        assert!(validate(&payload, &asset, &sig).is_err());
        asset.sha256 = "a".repeat(64);
        assert!(validate(&payload, &asset, &sig).is_err());
    }
}
