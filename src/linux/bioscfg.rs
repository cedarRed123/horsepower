//! HP BIOS settings exposed by hp-bioscfg, only when the firmware actually lists them.

use std::path::{Path, PathBuf};

use super::sysfs;

const ROOT: &str = "/sys/class/firmware-attributes/hp-bioscfg/attributes";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switch {
    pub label: String,
    pub on: bool,
    attr_dir: PathBuf,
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

fn parse_on(value: &str) -> Option<bool> {
    match normalize(value).as_str() {
        "enable" | "enabled" | "on" | "true" | "1" => Some(true),
        "disable" | "disabled" | "off" | "false" | "0" => Some(false),
        _ => None,
    }
}

fn read_switch(attr_dir: PathBuf) -> Option<Switch> {
    let slug = attr_dir.file_name()?.to_str()?;
    let allowed = Path::new(ROOT).join(slug).join("current_value");
    if !super::elevate::allowed(&allowed) {
        return None;
    }
    let label = wanted(slug)?.to_owned();
    let on = parse_on(&sysfs::read_ok(attr_dir.join("current_value"))?)?;
    Some(Switch {
        label,
        on,
        attr_dir,
    })
}

pub fn switches() -> Vec<Switch> {
    switches_at(Path::new(ROOT))
}

fn switches_at(root: &Path) -> Vec<Switch> {
    sysfs::list_dirs(root)
        .into_iter()
        .filter_map(read_switch)
        .collect()
}

impl Switch {
    pub fn set(&self, on: bool) -> Result<Switch, String> {
        self.set_with(on, |path, value| sysfs::write(path, value))
    }

    fn set_with(
        &self,
        on: bool,
        write: impl FnOnce(&Path, &str) -> Result<(), String>,
    ) -> Result<Switch, String> {
        let label = &self.label;
        let options = self.attr_dir.join("possible_values");
        let values = std::fs::read_to_string(&options)
            .map_err(|err| format!("{}: {err}", options.display()))?;
        let wanted = values
            .trim_end_matches(['\n', '\r'])
            .split(';')
            .find(|value| parse_on(value) == Some(on))
            .ok_or_else(|| format!("Firmware does not advertise that value for '{label}'."))?;
        write(&self.attr_dir.join("current_value"), wanted)?;
        let after = read_switch(self.attr_dir.clone())
            .ok_or_else(|| format!("Could not read '{label}' back."))?;
        if after.on != on {
            return Err(format!(
                "Wrote '{label}', but the firmware did not keep it."
            ));
        }
        Ok(after)
    }
}

pub fn set(label: &str, on: bool) -> Result<Switch, String> {
    let switch = switches()
        .into_iter()
        .find(|switch| switch.label.eq_ignore_ascii_case(label))
        .ok_or_else(|| format!("This firmware does not expose '{label}'."))?;
    switch.set(on)
}

#[cfg(test)]
mod tests {
    use super::switches_at;
    use crate::linux::test_support::TempTree;

    #[test]
    fn uses_the_exact_advertised_values_and_ignores_display_names_for_identity() {
        let sys = TempTree::new();
        sys.write("Unrelated/current_value", "Off");
        sys.write("Unrelated/display_name", "Fan Always On");
        sys.write("Fan_Always_On/display_name", "Localized fan name");
        sys.write("Fan_Always_On/current_value", "0");
        sys.write("Fan_Always_On/possible_values", "0;oN;Other\n");
        let switches = switches_at(sys.path());
        assert_eq!(switches.len(), 1);
        let switch = &switches[0];
        assert_eq!(switch.label, "Fan Always On");
        assert!(!switch.on);
        let after = switch
            .set_with(true, |path, value| {
                assert_eq!(path, sys.path().join("Fan_Always_On/current_value"));
                assert_eq!(value, "oN");
                std::fs::write(path, value).unwrap();
                Ok(())
            })
            .unwrap();
        assert!(after.on);
        assert!(
            !after
                .set_with(false, |path, value| {
                    assert_eq!(value, "0");
                    std::fs::write(path, value).unwrap();
                    Ok(())
                })
                .unwrap()
                .on
        );
    }

    #[test]
    fn missing_or_unsupported_options_do_not_write() {
        let sys = TempTree::new();
        assert!(switches_at(sys.path()).is_empty());
        sys.write("Fan Always On/current_value", "Off");
        let switch = switches_at(sys.path()).pop().unwrap();
        assert!(switch
            .set_with(true, |_, _| panic!("must not write"))
            .unwrap_err()
            .contains("possible_values"));
        for values in ["", "Off;Unknown"] {
            sys.write("Fan Always On/possible_values", values);
            assert!(switch
                .set_with(true, |_, _| panic!("must not write"))
                .unwrap_err()
                .contains("does not advertise"));
        }
    }

    #[test]
    fn checks_readback_on_the_same_directory_even_with_duplicate_labels() {
        let sys = TempTree::new();
        sys.write("Adaptive Battery Extender/current_value", "Off");
        sys.write("Adaptive Battery Optimizer/current_value", "On");
        sys.write("Adaptive Battery Extender/possible_values", "Off;On");
        let first = &switches_at(sys.path())[0];
        assert!(!first.on);
        assert!(first
            .set_with(true, |_, _| Ok(()))
            .unwrap_err()
            .contains("did not keep"));
        assert!(first
            .set_with(true, |path, _| {
                std::fs::remove_file(path).unwrap();
                Ok(())
            })
            .unwrap_err()
            .contains("Could not read"));
    }
}
