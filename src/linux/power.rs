//! Battery and AC state from the kernel power_supply class.

use std::path::{Path, PathBuf};

use super::sysfs;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Battery {
    pub name: String,
    pub percent: Option<u8>,
    pub status: Option<String>,
    pub health_percent: Option<u8>,
    pub cycles: Option<u32>,
    pub celsius: Option<i32>,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
}

fn supplies() -> Vec<PathBuf> {
    sysfs::list_dirs("/sys/class/power_supply")
}

fn kind(dir: &Path) -> String {
    sysfs::read_ok(dir.join("type")).unwrap_or_default()
}

fn ac_supply(kind: &str) -> bool {
    matches!(
        kind.to_ascii_lowercase().as_str(),
        "mains" | "usb" | "usb_c" | "usb_pd" | "usb_pd_drp" | "usb_dcp" | "usb_cdp"
        | "usb_aca" | "usb_hvdcp" | "usb_hvdcp_3" | "wireless"
    )
}

pub fn on_ac() -> Option<bool> {
    let mut saw_ac = false;
    for dir in supplies() {
        if ac_supply(&kind(&dir)) {
            saw_ac = true;
            if sysfs::read_ok(dir.join("online")).as_deref() == Some("1") {
                return Some(true);
            }
        }
    }
    if saw_ac {
        if let Some(battery) = battery() {
            if matches!(
                battery.status.as_deref(),
                Some("Charging" | "Full" | "Not charging")
            ) {
                return Some(true);
            }
        }
    }
    saw_ac.then_some(false)
}

fn number(dir: &Path, name: &str) -> Option<i64> {
    sysfs::read_ok(dir.join(name))?.parse().ok()
}

fn health(dir: &Path) -> Option<u8> {
    let full = number(dir, "energy_full").or_else(|| number(dir, "charge_full"))?;
    let design = number(dir, "energy_full_design").or_else(|| number(dir, "charge_full_design"))?;
    if design <= 0 {
        return None;
    }
    Some(((full * 100) / design).clamp(0, 100) as u8)
}

pub fn battery() -> Option<Battery> {
    let dir = supplies()
        .into_iter()
        .find(|dir| kind(dir).eq_ignore_ascii_case("Battery"))?;
    let temp = number(&dir, "temp").map(|value| {
        // power_supply reports tenths of a degree.
        if value.abs() > 200 {
            (value / 10) as i32
        } else {
            value as i32
        }
    });
    Some(Battery {
        name: dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Battery".to_owned()),
        percent: number(&dir, "capacity").map(|value| value.clamp(0, 100) as u8),
        status: sysfs::read_ok(dir.join("status")),
        health_percent: health(&dir),
        cycles: number(&dir, "cycle_count").and_then(|value| u32::try_from(value).ok()),
        celsius: temp.filter(|value| *value > -20 && *value < 120),
        manufacturer: sysfs::read_ok(dir.join("manufacturer")),
        model: sysfs::read_ok(dir.join("model_name")),
        serial: sysfs::read_ok(dir.join("serial_number")),
    })
}

#[cfg(test)]
mod tests {
    use super::ac_supply;

    #[test]
    fn treats_usb_and_mains_as_ac() {
        assert!(ac_supply("Mains"));
        assert!(ac_supply("usb_pd"));
        assert!(ac_supply("USB_C"));
        assert!(ac_supply("USB_PD_DRP"));
        assert!(ac_supply("usb_hvdcp"));
        assert!(!ac_supply("Battery"));
    }
}
