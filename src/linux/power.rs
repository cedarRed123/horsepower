//! Battery and AC state from the kernel power_supply class.

use std::path::Path;

use super::sysfs;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Battery {
    pub name: String,
    pub percent: Option<u8>,
    pub status: Option<String>,
    pub health_percent: Option<u8>,
    pub cycles: Option<u32>,
    pub celsius: Option<f32>,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
}

const ROOT: &str = "/sys/class/power_supply";

fn kind(dir: &Path) -> String {
    sysfs::read_ok(dir.join("type")).unwrap_or_default()
}

fn ac_supply(kind: &str) -> bool {
    matches!(
        kind.to_ascii_lowercase().as_str(),
        "mains"
            | "usb"
            | "usb_c"
            | "usb_pd"
            | "usb_pd_drp"
            | "usb_dcp"
            | "usb_cdp"
            | "usb_aca"
            | "usb_hvdcp"
            | "usb_hvdcp_3"
            | "wireless"
    )
}

pub fn on_ac() -> Option<bool> {
    on_ac_at(Path::new(ROOT))
}

fn on_ac_at(root: &Path) -> Option<bool> {
    let mut offline = false;
    let mut unknown = false;
    for dir in sysfs::list_dirs(root) {
        if ac_supply(&kind(&dir)) {
            match number(&dir, "online") {
                Some(value) if value > 0 => return Some(true),
                Some(0) => offline = true,
                _ => unknown = true,
            }
        }
    }
    (offline && !unknown).then_some(false)
}

fn number(dir: &Path, name: &str) -> Option<i64> {
    sysfs::read_ok(dir.join(name))?.parse().ok()
}

fn health(dir: &Path) -> Option<u8> {
    fn ratio(dir: &Path, full: &str, design: &str) -> Option<u8> {
        let full = i128::from(number(dir, full)?);
        let design = i128::from(number(dir, design)?);
        (full >= 0 && design > 0).then(|| ((full * 100) / design).min(100) as u8)
    }
    ratio(dir, "energy_full", "energy_full_design")
        .or_else(|| ratio(dir, "charge_full", "charge_full_design"))
}

pub fn battery() -> Option<Battery> {
    battery_at(Path::new(ROOT))
}

fn system_battery(dir: &Path) -> bool {
    let present = dir.join("present");
    kind(dir).eq_ignore_ascii_case("Battery")
        && !sysfs::read_ok(dir.join("scope"))
            .is_some_and(|scope| scope.eq_ignore_ascii_case("Device"))
        && (matches!(present.try_exists(), Ok(false))
            || sysfs::read_ok(present).as_deref() == Some("1"))
}

fn battery_at(root: &Path) -> Option<Battery> {
    let dir = sysfs::list_dirs(root)
        .into_iter()
        .find(|dir| system_battery(dir))?;
    let temp = number(&dir, "temp").filter(|value| (-199..1200).contains(value));
    Some(Battery {
        name: dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Battery".to_owned()),
        percent: number(&dir, "capacity").map(|value| value.clamp(0, 100) as u8),
        status: sysfs::read_ok(dir.join("status")),
        health_percent: health(&dir),
        cycles: number(&dir, "cycle_count").and_then(|value| u32::try_from(value).ok()),
        celsius: temp.map(|value| value as f32 / 10.0),
        manufacturer: sysfs::read_ok(dir.join("manufacturer")),
        model: sysfs::read_ok(dir.join("model_name")),
        serial: sysfs::read_ok(dir.join("serial_number")),
    })
}

#[cfg(test)]
mod tests {
    use super::{ac_supply, battery_at, on_ac_at};
    use crate::linux::test_support::TempTree;

    #[test]
    fn treats_usb_and_mains_as_ac() {
        assert!(ac_supply("Mains"));
        assert!(ac_supply("usb_pd"));
        assert!(ac_supply("USB_C"));
        assert!(ac_supply("USB_PD_DRP"));
        assert!(ac_supply("usb_hvdcp"));
        assert!(!ac_supply("Battery"));
    }

    #[test]
    fn only_uses_explicit_ac_states_not_battery_status() {
        let sys = TempTree::new();
        assert_eq!(on_ac_at(sys.path()), None);
        sys.write("BAT0/type", "Battery");
        sys.write("AC/type", "Mains");
        sys.write("AC/online", "0");
        for status in ["Full", "Not charging", "Charging"] {
            sys.write("BAT0/status", status);
            assert_eq!(on_ac_at(sys.path()), Some(false));
        }
        sys.write("USB/type", "USB_PD");
        assert_eq!(on_ac_at(sys.path()), None);
        sys.write("USB/online", "unknown");
        assert_eq!(on_ac_at(sys.path()), None);
        sys.write("USB/online", "1");
        assert_eq!(on_ac_at(sys.path()), Some(true));
    }

    #[test]
    fn treats_programmable_usb_charging_as_online() {
        let sys = TempTree::new();
        sys.write("AC/type", "Mains");
        sys.write("AC/online", "0");
        sys.write("USB/type", "USB_PD");
        sys.write("USB/online", "2");
        assert_eq!(on_ac_at(sys.path()), Some(true));
    }

    #[test]
    fn skips_absent_batteries_and_peripheral_batteries() {
        let sys = TempTree::new();
        sys.write("BAT0/type", "Battery");
        sys.write("BAT0/present", "0");
        sys.write("BAT1/type", "Battery");
        sys.write("BAT1/present", "yes");
        sys.write("BAT2/type", "Battery");
        sys.write("BAT2/present", "1");
        sys.write("BAT2/scope", "Device");
        assert!(battery_at(sys.path()).is_none());
        sys.write("BAT3/type", "Battery");
        sys.write("BAT3/scope", "System");
        assert_eq!(battery_at(sys.path()).unwrap().name, "BAT3");
        sys.write("BAT1/present", "1");
        assert_eq!(battery_at(sys.path()).unwrap().name, "BAT1");
    }

    #[test]
    fn only_compares_capacities_in_the_same_units() {
        let sys = TempTree::new();
        sys.write("BAT0/type", "Battery");
        sys.write("BAT0/energy_full", "12000");
        sys.write("BAT0/charge_full_design", "2500");
        let health = || battery_at(sys.path()).unwrap().health_percent;
        assert_eq!(health(), None);
        sys.write("BAT0/charge_full", "2000");
        assert_eq!(health(), Some(80));
        sys.write("BAT0/energy_full_design", "16000");
        assert_eq!(health(), Some(75));
        sys.write("BAT0/energy_full_design", "0");
        assert_eq!(health(), Some(80));
    }

    #[test]
    fn temperatures_are_tenths_of_a_degree() {
        let sys = TempTree::new();
        sys.write("BAT0/type", "Battery");
        let temp = || battery_at(sys.path()).unwrap().celsius;
        assert_eq!(temp(), None);
        for (raw, expected) in [("100", 10.0), ("350", 35.0), ("355", 35.5), ("-55", -5.5)] {
            sys.write("BAT0/temp", raw);
            assert_eq!(temp(), Some(expected));
        }
        sys.write("BAT0/temp", "invalid");
        assert_eq!(temp(), None);
    }
}
