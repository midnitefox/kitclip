#![cfg_attr(not(test), windows_subsystem = "windows")]

mod batch;
mod clip;
mod media;
mod model;
mod native;
mod paint;
mod preview;
mod process;
#[cfg(test)]
mod tests;
mod updater;
mod view;
mod waveform;

#[cfg(test)]
use media::Options;
use serde::{Deserialize, Serialize};
#[cfg(test)]
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

#[derive(Default, Clone, Copy, Deserialize, Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Color {
    Light,
    #[default]
    Dark,
    Mocha,
}

#[derive(Serialize, Deserialize)]
struct Settings {
    theme: Color,
    folder: PathBuf,
    #[serde(default)]
    night: Option<Color>,
    #[serde(default)]
    updates: updater::Preferences,
}
impl Settings {
    fn load(path: &Path, previous: &Path) -> Self {
        if path.exists() || !previous.is_file() {
            return Self::read(path);
        }
        // Keep the old app's profile intact. Use the imported preferences even
        // if saving this copy fails, and never overwrite another launch's file.
        let imported = Self::read(previous);
        if let Some(dir) = path.parent()
            && let Ok(mut file) = tempfile::NamedTempFile::new_in(dir)
            && serde_json::to_writer(&mut file, &imported).is_ok()
        {
            let _ = file.persist_noclobber(path);
        }
        imported
    }

    fn read(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|s| s.folder.is_absolute())
            .unwrap_or_else(|| Self {
                theme: Color::default(),
                night: None,
                updates: updater::Preferences::default(),
                folder: dirs::download_dir()
                    .or_else(dirs::home_dir)
                    .unwrap_or_else(std::env::temp_dir),
            })
    }

    fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        serde_json::to_writer(&mut file, self)?;
        file.persist(path)?;
        Ok(())
    }
}

fn main() {
    if let Err(error) = native::run() {
        rfd::MessageDialog::new()
            .set_title("Kitclip")
            .set_level(rfd::MessageLevel::Error)
            .set_description(format!("Couldn’t start Kitclip. {error}"))
            .show();
    }
}
