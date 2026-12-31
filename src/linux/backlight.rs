//! Internal panel brightness from the kernel backlight class.

use std::path::{Path, PathBuf};

use super::sysfs;

#[derive(Clone, Debug)]
struct Panel {
    brightness: PathBuf,
    max: u32,
}

const ROOT: &str = "/sys/class/backlight";

fn panel_at(root: &Path) -> Option<Panel> {
    let dirs = sysfs::list_dirs(root);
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
        let panel = Panel {
            brightness: dir.join("brightness"),
            max,
        };
        panel.percent().map(|_| panel)
    })
}

pub fn percent() -> Option<u8> {
    panel_at(Path::new(ROOT))?.percent()
}

pub fn set(percent: u8) -> Result<u8, String> {
    set_with(percent, |path, value| sysfs::write(path, value))
}

pub(super) fn set_direct(percent: u8) -> Result<u8, String> {
    set_with(percent, sysfs::write_direct)
}

fn set_with(
    percent: u8,
    write: impl FnOnce(&Path, &str) -> Result<(), String>,
) -> Result<u8, String> {
    let panel = panel_at(Path::new(ROOT)).ok_or("This PC has no readable backlight.")?;
    panel.set_with(percent, write)
}

impl Panel {
    fn raw(&self) -> Option<u32> {
        let value: u32 = sysfs::read_ok(&self.brightness)?.parse().ok()?;
        (self.max > 0 && value <= self.max).then_some(value)
    }

    fn as_percent(&self, value: u32) -> u8 {
        let max = u64::from(self.max);
        ((u64::from(value) * 100 + max / 2) / max) as u8
    }

    fn percent(&self) -> Option<u8> {
        self.raw().map(|value| self.as_percent(value))
    }

    fn set_with(
        &self,
        percent: u8,
        write: impl FnOnce(&Path, &str) -> Result<(), String>,
    ) -> Result<u8, String> {
        let percent = percent.min(100);
        let value =
            ((u64::from(percent) * u64::from(self.max) + 50) / 100).max(u64::from(percent > 0));
        write(&self.brightness, &value.to_string())?;
        let actual_raw = self.raw().ok_or("Could not read brightness back.")?;
        let actual = self.as_percent(actual_raw);
        if u64::from(actual_raw).abs_diff(value) > 1 {
            return Err(format!(
                "Requested {percent}% brightness, but the device reports {actual}%."
            ));
        }
        Ok(actual)
    }
}

#[cfg(test)]
mod tests {
    use super::panel_at;
    use crate::linux::test_support::TempTree;

    fn raw_panel(sys: &TempTree) {
        sys.write("panel/type", "raw");
        sys.write("panel/max_brightness", "100");
        sys.write("panel/brightness", "10");
    }

    #[test]
    fn verifies_the_same_panel_with_one_step_tolerance() {
        let sys = TempTree::new();
        raw_panel(&sys);
        let panel = panel_at(sys.path()).unwrap();
        let actual = panel
            .set_with(50, |path, value| {
                assert_eq!(path, sys.path().join("panel/brightness"));
                assert_eq!(value, "50");
                sys.write("preferred/type", "firmware");
                sys.write("preferred/max_brightness", "100");
                sys.write("preferred/brightness", "90");
                sys.write("panel/brightness", "49");
                Ok(())
            })
            .unwrap();
        assert_eq!(actual, 49);
    }

    #[test]
    fn verifies_coarse_brightness_in_raw_steps() {
        let sys = TempTree::new();
        raw_panel(&sys);
        sys.write("panel/max_brightness", "15");
        let panel = panel_at(sys.path()).unwrap();
        for (raw, expected) in [("8", Ok(53)), ("7", Ok(47)), ("6", Err(()))] {
            let actual = panel.set_with(50, |_, value| {
                assert_eq!(value, "8");
                sys.write("panel/brightness", raw);
                Ok(())
            });
            assert_eq!(actual.map_err(|_| ()), expected);
        }
    }

    #[test]
    fn rejects_a_mismatch_or_unreadable_result() {
        let sys = TempTree::new();
        assert!(panel_at(sys.path()).is_none());
        raw_panel(&sys);
        let panel = panel_at(sys.path()).unwrap();
        let err = panel.set_with(50, |_, _| Ok(())).unwrap_err();
        assert_eq!(err, "Requested 50% brightness, but the device reports 10%.");
        assert!(panel
            .set_with(50, |_, _| {
                sys.write("panel/brightness", "101");
                Ok(())
            })
            .unwrap_err()
            .contains("Could not read"));
    }
}
