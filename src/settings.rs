// Preferences for this machine, kept between runs.
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MAX_AUDIO_DELAY: usize = 500;

#[derive(Clone, Copy, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // Milliseconds between queueing sound and hearing it. The display waits as long.
    pub audio_delay: usize,
}

// Settings are saved only when they come from a file, so tests leave none behind.
#[derive(Default)]
pub struct Store {
    pub current: Settings,
    saved: Settings,
    path: Option<PathBuf>,
}

fn default_path() -> Option<PathBuf> {
    let set = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    let config = set("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| set("HOME").map(|home| Path::new(&home).join(".config")))?;
    Some(config.join("songpractice/settings.json"))
}

impl Store {
    pub fn load() -> Self {
        default_path().map_or_else(Self::default, Self::from_file)
    }

    fn from_file(path: PathBuf) -> Self {
        let mut current = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                eprintln!("Ignored {}: {e}", path.display());
                Settings::default()
            }),
            Err(_) => Settings::default(),
        };
        current.audio_delay = current.audio_delay.min(MAX_AUDIO_DELAY);
        Self {
            current,
            saved: current,
            path: Some(path),
        }
    }

    pub fn save_changes(&mut self) -> Result<()> {
        if self.current == self.saved {
            return Ok(());
        }
        // A failed save is reported once, and tried again after the next change.
        self.saved = self.current;
        let Some(path) = &self.path else {
            return Ok(());
        };
        let write = || -> Result<()> {
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(path, serde_json::to_vec_pretty(&self.current)?)?;
            Ok(())
        };
        write().with_context(|| format!("Could not save {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_restart_and_bad_files() {
        let dir =
            std::env::temp_dir().join(format!("songpractice-settings-{}", std::process::id()));
        let path = dir.join("nested/settings.json");
        let mut store = Store::from_file(path.clone());
        assert_eq!(store.current.audio_delay, 0);
        store.save_changes().unwrap();
        assert!(!path.exists());
        store.current.audio_delay = 85;
        store.save_changes().unwrap();
        assert_eq!(Store::from_file(path.clone()).current.audio_delay, 85);
        for (text, delay) in [("{}", 0), ("broken", 0), (r#"{"audio_delay":9000}"#, 500)] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(Store::from_file(path.clone()).current.audio_delay, delay);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
