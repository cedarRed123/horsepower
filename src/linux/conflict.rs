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
    entries.flatten().any(|entry| {
        let comm = entry.path().join("comm");
        fs::read_to_string(comm)
            .ok()
            .is_some_and(|text| text.trim() == name)
    })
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
