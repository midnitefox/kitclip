//! Only check for a compatible Windows release. The user chooses whether
//! to open GitHub and install the portable build.
use serde_json::Value;
use std::{fs, sync::atomic::AtomicBool};

const FEED: &str = "https://api.github.com/repos/midnitefox/kitclip/releases/latest";
pub const PAGE: &str = "https://github.com/midnitefox/kitclip/releases/latest";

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
fn select(data: &Value) -> Option<String> {
    if data["draft"] != false || data["prerelease"] != false {
        return None;
    }
    let tag = data["tag_name"].as_str()?;
    version(tag)?;
    let windows = data["assets"]
        .as_array()?
        .iter()
        .any(|asset| asset["name"] == "Kitclip-Windows-x64.7z" && asset["state"] == "uploaded");
    Some(if windows && newer(tag) {
        tag.to_owned()
    } else {
        String::new()
    })
}
pub fn check(stop: &AtomicBool) -> Option<String> {
    let temp = tempfile::tempdir().ok()?;
    let file = temp.path().join("release.json");
    super::get(FEED, &file, 1024 * 1024, stop).ok()?;
    select(&serde_json::from_slice(&fs::read(file).ok()?).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_windows_releases_only() {
        let mut row = serde_json::json!({"draft":false,"prerelease":false,"tag_name":"v99.10.1",
        "assets":[{"state":"uploaded","name":"Kitclip-Windows-x64.7z"}]});
        assert_eq!(select(&row).as_deref(), Some("v99.10.1"));
        assert!(version("v1.10.0") > version("v1.9.9"));
        assert!(!newer(env!("CARGO_PKG_VERSION")));
        assert!(!newer("v99.99/other"));
        row["prerelease"] = true.into();
        assert!(select(&row).is_none());
        row["prerelease"] = false.into();
        row["assets"][0]["state"] = "new".into();
        assert_eq!(select(&row).as_deref(), Some(""));
        row["assets"][0] = serde_json::json!({"state":"uploaded","name":"mobile.apk"});
        assert_eq!(select(&row).as_deref(), Some(""));
    }
}
