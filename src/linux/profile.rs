//! HP thermal / platform profiles through the kernel ACPI interface.

use std::path::{Path, PathBuf};

use super::sysfs;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profiles {
    pub current: String,
    pub choices: Vec<String>,
    pub node: PathBuf,
}

fn acpi_node() -> Option<PathBuf> {
    let current = Path::new("/sys/firmware/acpi/platform_profile");
    current.exists().then(|| current.to_path_buf())
}

fn class_node() -> Option<PathBuf> {
    sysfs::list_dirs("/sys/class/platform-profile")
        .into_iter()
        .map(|dir| dir.join("profile"))
        .find(|path| path.exists())
}

fn choices_path(node: &Path) -> PathBuf {
    if node.ends_with("platform_profile") {
        PathBuf::from("/sys/firmware/acpi/platform_profile_choices")
    } else {
        node.with_file_name("choices")
    }
}

pub fn read() -> Result<Profiles, String> {
    let node = acpi_node()
        .or_else(class_node)
        .ok_or_else(|| {
            "This kernel does not expose an ACPI platform profile. Load hp-wmi or use a kernel with platform_profile support.".to_owned()
        })?;
    let raw = sysfs::read(&node)?;
    let choices = sysfs::read(choices_path(&node))?
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if choices.is_empty() {
        return Err("The kernel reported no platform profiles.".to_owned());
    }
    let current = match_choice(&raw, &choices)
        .ok_or_else(|| format!("The current profile '{raw}' is not in the kernel's list."))?;
    Ok(Profiles {
        current,
        choices,
        node,
    })
}

/// Some HP boards append firmware status bits to the profile name.
fn match_choice(raw: &str, choices: &[String]) -> Option<String> {
    let token = raw
        .split(|ch: char| ch.is_whitespace() || matches!(ch, '[' | '(' | ',' | ';' | ':' | '=' | '*'))
        .find(|part| !part.is_empty())
        .unwrap_or(raw)
        .trim_matches(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-' && ch != '_');
    choices
        .iter()
        .find(|choice| choice.eq_ignore_ascii_case(raw) || choice.eq_ignore_ascii_case(token))
        .cloned()
}

pub fn set(name: &str) -> Result<Profiles, String> {
    let before = read()?;
    let wanted = before
        .choices
        .iter()
        .find(|choice| choice.eq_ignore_ascii_case(name))
        .cloned()
        .ok_or_else(|| format!("'{name}' is not a profile this firmware offers."))?;
    if !super::conflict::set_with_power_profiles(&wanted) {
        sysfs::write(&before.node, &wanted)?;
    }
    let after = read()?;
    if after.current != wanted && !super::conflict::same_ppd_class(&after.current, &wanted) {
        return Err(format!(
            "Wrote '{wanted}', but the firmware still reports '{}'.",
            after.current
        ));
    }
    Ok(after)
}

pub fn label(name: &str) -> String {
    name.split(['-', '_'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::{label, match_choice};

    #[test]
    fn masks_firmware_status_bits_and_labels_names() {
        let choices = ["performance".to_owned(), "quiet".to_owned()];
        assert_eq!(
            match_choice("performance [0x1]", &choices).as_deref(),
            Some("performance")
        );
        assert_eq!(match_choice("Quiet", &choices).as_deref(), Some("quiet"));
        assert_eq!(label("balanced-performance"), "Balanced Performance");
    }
}
