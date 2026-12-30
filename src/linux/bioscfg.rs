//! HP BIOS settings exposed by hp-bioscfg, only when the firmware actually lists them.

use std::path::{Path, PathBuf};

use super::sysfs;

const ROOT: &str = "/sys/class/firmware-attributes/hp-bioscfg/attributes";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switch {
    pub name: String,
    pub label: String,
    pub on: bool,
    path: PathBuf,
}

fn normalize(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

fn wanted(name: &str) -> Option<&'static str> {
    match normalize(name).as_str() {
        "fanalwayson" => Some("Fan Always On"),
        "adaptivebatteryextender" | "adaptivebatteryoptimizer" => Some("Adaptive Battery Extender"),
        _ => None,
    }
}

fn attribute_name(dir: &Path) -> String {
    sysfs::read_ok(dir.join("display_name"))
        .or_else(|| sysfs::read_ok(dir.join("name")))
        .unwrap_or_else(|| {
            dir.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
}

fn parse_on(value: &str) -> Option<bool> {
    match normalize(value).as_str() {
        "enable" | "enabled" | "on" | "true" | "1" => Some(true),
        "disable" | "disabled" | "off" | "false" | "0" => Some(false),
        _ => None,
    }
}

fn encode(on: bool, current: &str) -> String {
    match normalize(current).as_str() {
        "enable" | "disable" => {
            if on {
                "Enable".to_owned()
            } else {
                "Disable".to_owned()
            }
        }
        "enabled" | "disabled" => {
            if on {
                "Enabled".to_owned()
            } else {
                "Disabled".to_owned()
            }
        }
        _ => {
            if on {
                "Enable".to_owned()
            } else {
                "Disable".to_owned()
            }
        }
    }
}

pub fn switches() -> Vec<Switch> {
    sysfs::list_dirs(ROOT)
        .into_iter()
        .filter_map(|dir| {
            let raw = attribute_name(&dir);
            let label = wanted(&raw)?;
            let path = dir.join("current_value");
            let current = sysfs::read(&path).ok()?;
            let on = parse_on(&current)?;
            Some(Switch {
                name: raw,
                label: label.to_owned(),
                on,
                path,
            })
        })
        .collect()
}

pub fn set(label: &str, on: bool) -> Result<Switch, String> {
    let switch = switches()
        .into_iter()
        .find(|switch| switch.label.eq_ignore_ascii_case(label))
        .ok_or_else(|| format!("This firmware does not expose '{label}'."))?;
    let current = sysfs::read(&switch.path)?;
    sysfs::write(&switch.path, &encode(on, &current))?;
    let after = switches()
        .into_iter()
        .find(|item| item.label == switch.label)
        .ok_or_else(|| format!("Could not read '{label}' back."))?;
    if after.on != on {
        return Err(format!(
            "Wrote '{label}', but the firmware did not keep it."
        ));
    }
    Ok(after)
}
