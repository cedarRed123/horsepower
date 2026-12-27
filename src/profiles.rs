//! Saved profiles, one text value each.

use windows::core::Result;

use crate::settings::{Profile, When};
use crate::store::Key;

fn key() -> Result<Key> {
    Key::open("Profiles")
}

pub fn list() -> Result<Vec<Profile>> {
    let texts = key()?.texts().into_iter();
    let mut profiles: Vec<_> = texts
        .map(|(name, text)| Profile::decode(name, &text))
        .collect();
    profiles.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(profiles)
}

fn write(profile: &Profile) -> Result<()> {
    key()?.set_text(&profile.name, &profile.encode())
}

/// Saving with a condition or an app takes it away from whichever profile had it.
pub fn save(profile: &Profile) -> Result<()> {
    for mut other in list()? {
        if other.name == profile.name {
            continue;
        }
        let when = profile.when != When::Manual && other.when == profile.when;
        let app = profile.app.is_some() && other.app == profile.app;
        if when {
            other.when = When::Manual;
        }
        if app {
            other.app = None;
        }
        if when || app {
            write(&other)?;
        }
    }
    write(profile)
}

pub fn delete(name: &str) -> Result<()> {
    key()?.delete(name)
}
