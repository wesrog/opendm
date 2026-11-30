//! Settings saved between runs, as JSON in the app's config directory.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub shortcuts: Vec<Binding>,
    /// Built-in KVM: when switching a display's input, also move its USB
    /// ports to the next computer. Off by default because many monitors do
    /// this themselves, and doing it twice would move USB straight back.
    pub usb_follows_input: bool,
    /// Keep external displays as bright as the computer's built-in one.
    pub brightness_sync: bool,
    /// Percentage points added to the built-in brightness when syncing,
    /// because two panels at the same setting are rarely equally bright.
    pub brightness_offset: i32,
    /// Where each display's PiP window is believed to be, as an index into
    /// `vcp::DELL_PIP_CORNERS`, keyed by display ID. Displays can't be
    /// asked, so this is counted from the moves made here.
    pub pip_corner: BTreeMap<String, u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    /// Accelerator such as `Ctrl+Alt+KeyK` (W3C key codes).
    pub keys: String,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// Write a value: switch input, pick a preset, run a one-shot command.
    Set {
        display: String,
        code: u8,
        value: u16,
    },
    /// Nudge a continuous setting up or down, clamped to its range.
    Step {
        display: String,
        code: u8,
        delta: i32,
    },
    /// Flip between two values: go to `b` if currently on `a`, otherwise to
    /// `a`. One shortcut then switches back and forth between two inputs.
    Toggle {
        display: String,
        code: u8,
        a: u16,
        b: u16,
    },
}

impl Action {
    pub fn display(&self) -> &str {
        match self {
            Action::Set { display, .. }
            | Action::Step { display, .. }
            | Action::Toggle { display, .. } => display,
        }
    }
}

impl Config {
    /// A missing file is a fresh install. An unreadable one is set aside so
    /// the next save doesn't destroy whatever the user had.
    pub fn load(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        match serde_json::from_str(&text) {
            Ok(config) => config,
            Err(e) => {
                eprintln!("opendm: ignoring unreadable settings ({e}); kept as config.json.bad");
                let _ = fs::rename(path, path.with_extension("json.bad"));
                Self::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            // Write beside the target and rename, so a crash mid-write
            // can't leave a truncated file.
            let tmp = path.with_extension("json.tmp");
            fs::write(
                &tmp,
                serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?,
            )?;
            fs::rename(tmp, path)
        };
        write().map_err(|e| format!("Couldn't save settings: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Config {
        Config {
            shortcuts: vec![
                Binding {
                    keys: "Ctrl+Alt+KeyK".into(),
                    action: Action::Set {
                        display: "DEL-1".into(),
                        code: 0x60,
                        value: 0x11,
                    },
                },
                Binding {
                    keys: "Ctrl+Alt+ArrowUp".into(),
                    action: Action::Step {
                        display: "DEL-1".into(),
                        code: 0x10,
                        delta: 10,
                    },
                },
                Binding {
                    keys: "Ctrl+Alt+KeyD".into(),
                    action: Action::Toggle {
                        display: "DEL-1".into(),
                        code: 0x60,
                        a: 0x19,
                        b: 0x11,
                    },
                },
            ],
            usb_follows_input: true,
            brightness_sync: true,
            brightness_offset: -15,
            pip_corner: BTreeMap::from([("DEL-1".to_string(), 2)]),
        }
    }

    fn temp_path(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("opendm-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("config.json")
    }

    #[test]
    fn round_trips_through_disk() {
        let path = temp_path("roundtrip");
        sample().save(&path).unwrap();
        assert_eq!(Config::load(&path), sample());
    }

    #[test]
    fn missing_file_and_missing_fields_fall_back_to_defaults() {
        let path = temp_path("missing");
        assert_eq!(Config::load(&path), Config::default());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{}").unwrap();
        assert_eq!(Config::load(&path), Config::default());
    }

    #[test]
    fn corrupt_file_is_set_aside_not_overwritten() {
        let path = temp_path("corrupt");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ not json").unwrap();
        assert_eq!(Config::load(&path), Config::default());
        assert!(!path.exists());
        assert_eq!(
            fs::read_to_string(path.with_extension("json.bad")).unwrap(),
            "{ not json"
        );
    }
}
