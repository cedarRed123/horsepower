//! Local DMI identity. Nothing is sent anywhere.

use super::sysfs;

#[derive(Clone, Debug, Default)]
pub struct Device {
    pub vendor: Option<String>,
    pub product: Option<String>,
    pub bios: Option<String>,
    pub board: Option<String>,
}

fn dmi(name: &str) -> Option<String> {
    sysfs::read_ok(format!("/sys/class/dmi/id/{name}")).filter(|value| {
        !matches!(
            value.to_ascii_lowercase().as_str(),
            "none" | "to be filled by o.e.m." | "default string" | "system serial number"
        )
    })
}

pub fn read() -> Device {
    Device {
        vendor: dmi("sys_vendor"),
        product: dmi("product_name"),
        bios: dmi("bios_version"),
        board: dmi("board_name"),
    }
}

pub fn is_hp(device: &Device) -> bool {
    device.vendor.as_deref().is_some_and(|vendor| {
        vendor.eq_ignore_ascii_case("Hewlett-Packard") || vendor.to_ascii_uppercase().contains("HP")
    })
}

#[cfg(test)]
mod tests {
    use super::{is_hp, Device};

    #[test]
    fn recognizes_current_and_historical_hp_vendor_names() {
        for vendor in ["HP", "HP Inc.", "Hewlett-Packard", "hewlett-packard"] {
            assert!(is_hp(&Device {
                vendor: Some(vendor.to_owned()),
                ..Device::default()
            }));
        }
        assert!(!is_hp(&Device {
            vendor: Some("Cloud Hypervisor".to_owned()),
            ..Device::default()
        }));
        assert!(!is_hp(&Device::default()));
    }
}
