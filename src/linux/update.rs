//! Newer HorsePower releases from GitHub. Linux only notifies and opens the page.

use std::process::Command;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://api.github.com/repos/cedarRed123/horsepower/releases?per_page=20";
pub const PAGE: &str = "https://github.com/cedarRed123/horsepower/releases";

fn version(text: &str) -> Option<(u32, u32, u32)> {
    let core = text.trim_start_matches('v').split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|part| part.parse().ok());
    Some((parts.next()??, parts.next()??, parts.next()??))
}

/// The newest GitHub tag, if curl can read the releases list.
pub fn latest_tag() -> Option<String> {
    let output = Command::new("curl")
        .args(["-fsSL", "-A", "HorsePower", RELEASES])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut best: Option<((u32, u32, u32), String)> = None;
    for chunk in text.split("\"tag_name\"").skip(1) {
        let Some(tag) = chunk.split('"').nth(1) else {
            continue;
        };
        let Some(parsed) = version(tag) else {
            continue;
        };
        if best.as_ref().is_none_or(|(best_version, _)| parsed > *best_version) {
            best = Some((parsed, tag.to_owned()));
        }
    }
    best.map(|(_, tag)| tag)
}

pub fn available() -> Option<String> {
    let tag = latest_tag()?;
    let newer = version(&tag)? > version(VERSION)?;
    newer.then_some(tag)
}

pub fn open_page() -> Result<(), String> {
    let status = Command::new("xdg-open")
        .arg(PAGE)
        .status()
        .map_err(|err| format!("Could not open the releases page: {err}"))?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| "Could not open the releases page.".to_owned())
}
