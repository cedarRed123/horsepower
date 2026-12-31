//! Per-user saved settings and the AC/battery watcher.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::{audio, backlight, power, profile};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Ac,
    Battery,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ac => "Plugged in",
            Self::Battery => "On battery",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Ac => "on_ac",
            Self::Battery => "on_battery",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub thermal: Option<String>,
    pub brightness: Option<u8>,
    pub speaker_volume: Option<u8>,
    pub speaker_mute: Option<bool>,
    pub mic_volume: Option<u8>,
    pub mic_mute: Option<bool>,
}

impl Settings {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    pub fn apply(&self, interactive: bool) -> Result<(), String> {
        fn one<T, R>(
            errors: &mut Vec<String>,
            label: &str,
            value: Option<T>,
            set: impl FnOnce(T) -> Result<R, String>,
        ) {
            if let Some(value) = value {
                if let Err(err) = set(value) {
                    errors.push(format!("{label}: {err}"));
                }
            }
        }

        let mut errors = Vec::new();
        one(
            &mut errors,
            "Thermal preset",
            self.thermal.as_deref(),
            |name| {
                if interactive {
                    profile::set(name)
                } else {
                    profile::set_direct(name)
                }
            },
        );
        one(&mut errors, "Brightness", self.brightness, |value| {
            if interactive {
                backlight::set(value)
            } else {
                backlight::set_direct(value)
            }
        });
        one(
            &mut errors,
            "Speaker volume",
            self.speaker_volume,
            audio::set_volume,
        );
        one(
            &mut errors,
            "Speaker mute",
            self.speaker_mute,
            audio::set_mute,
        );
        one(
            &mut errors,
            "Microphone volume",
            self.mic_volume,
            audio::set_mic_volume,
        );
        one(
            &mut errors,
            "Microphone mute",
            self.mic_mute,
            audio::set_mic_mute,
        );
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("\n"))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedProfile {
    pub name: String,
    pub settings: Settings,
    pub trigger: Option<Source>,
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && name == name.trim()
        && name
            .chars()
            .all(|ch| !ch.is_control() && ch != '/' && ch != '\\')
}

pub fn valid_thermal(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_'))
}

impl SavedProfile {
    fn decode(line: &str) -> Option<Self> {
        fn set<T>(slot: &mut Option<T>, value: T) -> Option<()> {
            if slot.is_some() {
                return None;
            }
            *slot = Some(value);
            Some(())
        }
        let percent = |value: &str| value.parse::<u8>().ok().filter(|value| *value <= 100);
        let flag = |value: &str| match value {
            "0" => Some(false),
            "1" => Some(true),
            _ => None,
        };
        let mut fields = line.split('\t');
        let name = fields.next()?.to_owned();
        if !valid_name(&name) {
            return None;
        }
        let mut settings = Settings::default();
        let mut trigger = None;
        for field in fields {
            let (key, value) = field.split_once('=')?;
            match key {
                "thermal" if valid_thermal(value) => set(&mut settings.thermal, value.to_owned()),
                "brightness" => set(&mut settings.brightness, percent(value)?),
                "speaker.volume" => set(&mut settings.speaker_volume, percent(value)?),
                "speaker.mute" => set(&mut settings.speaker_mute, flag(value)?),
                "mic.volume" => set(&mut settings.mic_volume, percent(value)?),
                "mic.mute" => set(&mut settings.mic_mute, flag(value)?),
                "trigger" => set(
                    &mut trigger,
                    match value {
                        "on_ac" => Source::Ac,
                        "on_battery" => Source::Battery,
                        _ => return None,
                    },
                ),
                _ => return None,
            }?;
        }
        Some(Self {
            name,
            settings,
            trigger,
        })
    }

    fn encode(&self) -> Result<String, String> {
        if !valid_name(&self.name) {
            return Err(
                "Choose a profile name of 1–40 bytes without slashes or control characters."
                    .to_owned(),
            );
        }
        let mut line = self.name.clone();
        let mut field = |key: &str, value: &str| {
            line.push('\t');
            line.push_str(key);
            line.push('=');
            line.push_str(value);
        };
        if let Some(trigger) = self.trigger {
            field("trigger", trigger.key());
        }
        if let Some(thermal) = &self.settings.thermal {
            if !valid_thermal(thermal) {
                return Err("Invalid thermal preset name.".to_owned());
            }
            field("thermal", thermal);
        }
        for (key, value) in [
            ("brightness", self.settings.brightness),
            ("speaker.volume", self.settings.speaker_volume),
            ("mic.volume", self.settings.mic_volume),
        ] {
            if let Some(value) = value {
                if value > 100 {
                    return Err(format!("Invalid percentage for {key}."));
                }
                field(key, &value.to_string());
            }
        }
        for (key, value) in [
            ("speaker.mute", self.settings.speaker_mute),
            ("mic.mute", self.settings.mic_mute),
        ] {
            if let Some(value) = value {
                field(key, if value { "1" } else { "0" });
            }
        }
        Ok(line)
    }
}

#[derive(Debug, Default)]
pub struct Catalog {
    pub entries: Vec<SavedProfile>,
    pub rejected_lines: Vec<usize>,
}

impl Catalog {
    fn decode(text: &str) -> Self {
        let mut catalog = Self::default();
        for (index, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let parsed = SavedProfile::decode(line).filter(|profile| {
                !catalog.entries.iter().any(|entry| {
                    entry.name == profile.name
                        || profile
                            .trigger
                            .is_some_and(|source| entry.trigger == Some(source))
                })
            });
            if let Some(profile) = parsed {
                catalog.entries.push(profile);
            } else {
                catalog.rejected_lines.push(index + 1);
            }
        }
        catalog
    }

    fn for_source(&self, source: Source) -> Option<&SavedProfile> {
        self.entries
            .iter()
            .find(|profile| profile.trigger == Some(source))
    }

    fn replace(&mut self, profile: SavedProfile) {
        self.entries.retain(|entry| entry.name != profile.name);
        if let Some(source) = profile.trigger {
            for entry in &mut self.entries {
                if entry.trigger == Some(source) {
                    entry.trigger = None;
                }
            }
        }
        self.entries.push(profile);
        self.entries.sort_by(|a, b| a.name.cmp(&b.name));
    }
}

pub struct Store(PathBuf);

impl Store {
    pub fn open() -> Result<Self, String> {
        Self::from_dirs(std::env::var_os("XDG_CONFIG_HOME"), std::env::var_os("HOME"))
            .ok_or_else(|| "Cannot locate the HorsePower config directory: set XDG_CONFIG_HOME or HOME to an absolute path.".to_owned())
    }

    fn from_dirs(xdg: Option<OsString>, home: Option<OsString>) -> Option<Self> {
        let absolute = |dir: OsString| {
            let path = PathBuf::from(dir);
            path.is_absolute().then_some(path)
        };
        let root = xdg
            .and_then(absolute)
            .or_else(|| home.and_then(absolute).map(|home| home.join(".config")))?;
        Some(Self(root.join("horsepower/profiles.conf")))
    }

    pub fn load(&self) -> Result<Catalog, String> {
        match fs::read_to_string(&self.0) {
            Ok(text) => Ok(Catalog::decode(&text)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Catalog::default()),
            Err(err) => Err(format!("{}: {err}", self.0.display())),
        }
    }

    pub fn save(&self, profile: SavedProfile) -> Result<Catalog, String> {
        profile.encode()?;
        let _lock = self.lock()?;
        let mut catalog = self.load()?;
        catalog.replace(profile);
        self.persist(catalog)
    }

    pub fn delete(&self, name: &str) -> Result<Catalog, String> {
        let _lock = self.lock()?;
        let mut catalog = self.load()?;
        let count = catalog.entries.len();
        catalog.entries.retain(|entry| entry.name != name);
        if count == catalog.entries.len() {
            return Err(format!("Profile '{name}' no longer exists."));
        }
        self.persist(catalog)
    }

    fn lock_file(&self) -> io::Result<File> {
        let parent = self
            .0
            .parent()
            .ok_or_else(|| io::Error::other("Missing config directory"))?;
        fs::create_dir_all(parent)?;
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(parent.join(".profiles.lock"))
    }

    fn lock(&self) -> Result<File, String> {
        let acquire = || -> io::Result<File> {
            let file = self.lock_file()?;
            file.lock()?;
            Ok(file)
        };
        acquire().map_err(|err| format!("{}: could not lock profiles: {err}", self.0.display()))
    }

    fn persist(&self, mut catalog: Catalog) -> Result<Catalog, String> {
        let mut text = String::new();
        for profile in &catalog.entries {
            text.push_str(&profile.encode()?);
            text.push('\n');
        }
        atomic_write(&self.0, text.as_bytes())
            .map_err(|err| format!("{}: {err}", self.0.display()))?;
        catalog.rejected_lines.clear();
        Ok(catalog)
    }
}

fn atomic_write(path: &Path, text: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing config directory"))?;
    fs::create_dir_all(parent)?;
    let (temp, mut file) = loop {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let temp = parent.join(format!(".profiles-{}-{id}.tmp", std::process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
        {
            Ok(file) => break (temp, file),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    };
    let result = file
        .write_all(text)
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn transition(previous: &mut Option<Source>, on_ac: Option<bool>) -> Option<Source> {
    let current = if on_ac? { Source::Ac } else { Source::Battery };
    previous
        .replace(current)
        .filter(|old| *old != current)
        .map(|_| current)
}

fn apply_for_source(store: &Store, source: Source) -> Result<(), String> {
    let catalog = store.load()?;
    if !catalog.rejected_lines.is_empty() {
        eprintln!(
            "HorsePower background: ignored invalid profile lines {:?}.",
            catalog.rejected_lines
        );
    }
    if let Some(profile) = catalog.for_source(source) {
        profile
            .settings
            .apply(false)
            .map_err(|err| format!("{}: {err}", profile.name))?;
    }
    Ok(())
}

pub fn watch() -> Result<(), String> {
    let store = Store::open()?;
    let mut previous = None;
    loop {
        if let Some(source) = transition(&mut previous, power::on_ac()) {
            if let Err(err) = apply_for_source(&store, source) {
                eprintln!("HorsePower background ({}): {err}", source.label());
            }
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linux::test_support::TempTree;

    #[test]
    fn round_trip_full_and_empty_settings() {
        for profile in [
            SavedProfile {
                name: "Travel mode".into(),
                trigger: Some(Source::Battery),
                settings: Settings {
                    thermal: Some("low-power".into()),
                    brightness: Some(0),
                    speaker_volume: Some(100),
                    speaker_mute: Some(false),
                    mic_volume: Some(30),
                    mic_mute: Some(true),
                },
            },
            SavedProfile {
                name: "Manual".into(),
                trigger: None,
                settings: Settings::default(),
            },
        ] {
            assert_eq!(
                SavedProfile::decode(&profile.encode().unwrap()),
                Some(profile)
            );
        }
    }

    #[test]
    fn rejects_malformed_lines() {
        let bad = [
            " bad name",
            "Home\t",
            "Home\tthermal=../cool",
            "Home\tbrightness=101",
            "Home\tspeaker.volume=invalid",
            "Home\tspeaker.mute=yes",
            "Home\tmic.volume=-1",
            "Home\tmic.mute=2",
            "Home\ttrigger=ac",
            "Home\tbios=true",
            "Home\tbrightness=10\tbrightness=20",
        ];
        let text = format!("{}\n\nValid\tbrightness=100\n", bad.join("\n"));
        let catalog = Catalog::decode(&text);
        assert_eq!(catalog.rejected_lines, (1..=bad.len()).collect::<Vec<_>>());
        assert_eq!(catalog.entries.len(), 1);
        assert_eq!(catalog.entries[0].name, "Valid");
        assert!(Catalog::decode("").entries.is_empty());
    }

    #[test]
    fn selects_matching_trigger_and_rejects_duplicates() {
        let catalog = Catalog::decode(
            "Manual\nAC\ttrigger=on_ac\nBAT\ttrigger=on_battery\nOther\ttrigger=on_ac\nAC",
        );
        assert_eq!(catalog.for_source(Source::Ac).unwrap().name, "AC");
        assert_eq!(catalog.for_source(Source::Battery).unwrap().name, "BAT");
        assert_eq!(catalog.rejected_lines, [4, 5]);
        assert!(Catalog::decode("Manual").for_source(Source::Ac).is_none());
    }

    #[test]
    fn saves_loads_and_deletes_profiles() {
        let tree = TempTree::new();
        let store = Store(tree.path().join("horsepower/profiles.conf"));
        assert!(store.load().unwrap().entries.is_empty());
        let work = SavedProfile::decode("Work\tbrightness=10\ttrigger=on_ac").unwrap();
        let home = SavedProfile::decode("Home\tbrightness=100\ttrigger=on_ac").unwrap();
        store.save(work).unwrap();
        store.save(home.clone()).unwrap();
        let catalog = store.load().unwrap();
        assert_eq!(catalog.for_source(Source::Ac), Some(&home));
        assert_eq!(catalog.entries[1].trigger, None);
        let updated = SavedProfile::decode("Home\tbrightness=90").unwrap();
        store.save(updated.clone()).unwrap();
        assert_eq!(store.delete("Work").unwrap().entries, [updated]);
        assert!(store.delete("Work").is_err());
        assert!(store.delete("Home").unwrap().entries.is_empty());
    }

    #[test]
    fn overlapping_edits_use_the_latest_catalog() {
        let tree = TempTree::new();
        let path = tree.path().join("horsepower/profiles.conf");
        let first = Store(path.clone());
        let second = Store(path);
        let old = SavedProfile::decode("Old\tbrightness=10").unwrap();
        let new = SavedProfile::decode("New\tbrightness=90").unwrap();
        first.save(old).unwrap();

        let lock = first.lock().unwrap();
        assert!(matches!(
            second.lock_file().unwrap().try_lock(),
            Err(std::fs::TryLockError::WouldBlock)
        ));
        let save = std::thread::spawn(move || second.save(new));
        first.persist(Catalog::default()).unwrap();
        drop(lock);

        let entries = save.join().unwrap().unwrap().entries;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "New");
        assert_eq!(first.load().unwrap().entries, entries);
    }

    #[test]
    fn chooses_absolute_xdg_or_home_fallback() {
        let home = Some("/home/example".into());
        assert_eq!(
            Store::from_dirs(Some("/tmp/config".into()), home.clone())
                .unwrap()
                .0,
            Path::new("/tmp/config/horsepower/profiles.conf")
        );
        assert_eq!(
            Store::from_dirs(Some("relative".into()), home).unwrap().0,
            Path::new("/home/example/.config/horsepower/profiles.conf")
        );
        assert!(Store::from_dirs(None, None).is_none());
    }

    #[test]
    fn detects_transitions_without_reacting_to_unknown_or_startup() {
        let mut previous = None;
        for (observation, expected) in [
            (None, None),
            (Some(true), None),
            (Some(true), None),
            (None, None),
            (Some(false), Some(Source::Battery)),
            (None, None),
            (Some(false), None),
            (Some(true), Some(Source::Ac)),
        ] {
            assert_eq!(transition(&mut previous, observation), expected);
        }
    }
}
