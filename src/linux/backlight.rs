//! Internal panel brightness from the kernel backlight class.

use std::path::PathBuf;

use super::sysfs;

#[derive(Clone, Debug)]
struct Panel {
    brightness: PathBuf,
    max: u32,
}

fn panel() -> Option<Panel> {
    let dirs = sysfs::list_dirs("/sys/class/backlight");
    let preferred = ["firmware", "platform", "raw"];
    let mut ranked = dirs;
    ranked.sort_by_key(|dir| {
        let kind = sysfs::read_ok(dir.join("type")).unwrap_or_default();
        preferred
            .iter()
            .position(|name| kind.eq_ignore_ascii_case(name))
            .unwrap_or(preferred.len())
    });
    ranked.into_iter().find_map(|dir| {
        let max = sysfs::read_ok(dir.join("max_brightness"))?.parse().ok()?;
        (max > 0).then_some(Panel {
            brightness: dir.join("brightness"),
            max,
        })
    })
}

pub fn percent() -> Option<u8> {
    let panel = panel()?;
    let value: u32 = sysfs::read_ok(&panel.brightness)?.parse().ok()?;
    Some(((value * 100) / panel.max).min(100) as u8)
}

pub fn set(percent: u8) -> Result<u8, String> {
    let panel = panel().ok_or("This PC has no readable backlight.")?;
    let percent = percent.min(100);
    let value = ((u32::from(percent) * panel.max) / 100).max(u32::from(percent > 0));
    sysfs::write(&panel.brightness, &value.to_string())?;
    self::percent().ok_or_else(|| "Could not read brightness back.".to_owned())
}
