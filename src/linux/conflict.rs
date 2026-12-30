//! Other tools that also write the platform profile.

use std::fs;
use std::path::Path;

const NAMES: [&str; 4] = [
    "power-profiles-daemon",
    "power-profiles-daemon.service",
    "tlp",
    "thermald",
];

fn comm_matches(name: &str) -> bool {
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    let prefix = &name[..name.len().min(15)];
    entries.flatten().any(|entry| {
        let comm = entry.path().join("comm");
        fs::read_to_string(comm).ok().is_some_and(|text| {
            let text = text.trim();
            text == name || text == prefix
        })
    })
}

fn systemd_active(name: &str) -> bool {
    std::process::Command::new("systemctl")
        .args(["is-active", "--quiet", name])
        .status()
        .is_ok_and(|status| status.success())
}

fn powerprofiles_available() -> bool {
    std::process::Command::new("powerprofilesctl")
        .arg("get")
        .status()
        .is_ok_and(|status| status.success())
}

fn ppd_profile(name: &str) -> Option<&'static str> {
    match name {
        "performance" | "balanced-performance" => Some("performance"),
        "balanced" => Some("balanced"),
        "low-power" | "power-saver" | "quiet" | "cool" => Some("power-saver"),
        _ => None,
    }
}

/// If power-profiles-daemon is running, ask it to change the profile instead of
/// writing sysfs behind its back.
pub fn same_ppd_class(left: &str, right: &str) -> bool {
    match (ppd_profile(left), ppd_profile(right)) {
        (Some(left), Some(right)) => left == right,
        _ => false,
    }
}

pub fn set_with_power_profiles(name: &str) -> bool {
    let ppd = active()
        .iter()
        .any(|item| item.starts_with("power-profiles-daemon"))
        || systemd_active("power-profiles-daemon")
        || powerprofiles_available();
    if !ppd {
        return false;
    }
    let Some(mapped) = ppd_profile(name) else {
        return false;
    };
    std::process::Command::new("powerprofilesctl")
        .args(["set", mapped])
        .status()
        .is_ok_and(|status| status.success())
}

pub fn active() -> Vec<String> {
    NAMES
        .iter()
        .copied()
        .filter(|name| {
            let short = name.trim_end_matches(".service");
            comm_matches(short) || Path::new(&format!("/run/{short}.pid")).exists()
        })
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::ppd_profile;

    #[test]
    fn maps_hp_profiles_to_power_profiles_daemon() {
        assert_eq!(ppd_profile("quiet"), Some("power-saver"));
        assert_eq!(ppd_profile("performance"), Some("performance"));
        assert_eq!(ppd_profile("unknown"), None);
    }
}
