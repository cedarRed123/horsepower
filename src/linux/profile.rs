//! HP thermal / platform profiles through the kernel ACPI interface.

use std::path::{Path, PathBuf};

use super::sysfs;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profiles {
    pub current: String,
    pub choices: Vec<String>,
    pub node: PathBuf,
}

pub(super) fn class_nodes(sys: &Path) -> impl Iterator<Item = PathBuf> {
    sysfs::list_dirs(sys.join("class/platform-profile"))
        .into_iter()
        .filter(|dir| dir.join("choices").is_file())
        .map(|dir| dir.join("profile"))
        .filter(|path| path.is_file())
}

fn find_node(sys: &Path) -> Option<PathBuf> {
    let mut nodes = class_nodes(sys).peekable();
    let first = nodes.peek().cloned();
    let hp = nodes.find(|node| {
        sysfs::read_ok(node.with_file_name("name")).is_some_and(|name| {
            let name = name.to_ascii_lowercase();
            name.starts_with("hp-") || name.starts_with("hp_")
        })
    });
    hp.or_else(|| {
        let acpi = sys.join("firmware/acpi/platform_profile");
        acpi.is_file().then_some(acpi)
    })
    .or(first)
}

fn choices_path(node: &Path) -> PathBuf {
    if node.ends_with("platform_profile") {
        node.with_file_name("platform_profile_choices")
    } else {
        node.with_file_name("choices")
    }
}

pub fn read() -> Result<Profiles, String> {
    read_at(Path::new("/sys"))
}

fn read_at(sys: &Path) -> Result<Profiles, String> {
    let node = find_node(sys).ok_or_else(|| {
        "This kernel does not expose an ACPI platform profile. Load hp-wmi or use a kernel with platform_profile support.".to_owned()
    })?;
    read_node(&node)
}

fn read_node(node: &Path) -> Result<Profiles, String> {
    let raw = sysfs::read(node)?;
    if raw.is_empty() {
        return Err("The kernel reported an empty current platform profile.".to_owned());
    }
    let choices = sysfs::read(choices_path(node))?
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let current = match_choice(&raw, &choices).unwrap_or(raw);
    Ok(Profiles {
        current,
        choices,
        node: node.to_path_buf(),
    })
}

/// Some HP boards append firmware status bits to the profile name.
fn match_choice(raw: &str, choices: &[String]) -> Option<String> {
    let token = raw
        .split(|ch: char| {
            ch.is_whitespace() || matches!(ch, '[' | '(' | ',' | ';' | ':' | '=' | '*')
        })
        .find(|part| !part.is_empty())
        .unwrap_or(raw)
        .trim_matches(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-' && ch != '_');
    choices
        .iter()
        .find(|choice| choice.eq_ignore_ascii_case(raw) || choice.eq_ignore_ascii_case(token))
        .cloned()
}

pub fn set(name: &str) -> Result<Profiles, String> {
    set_with(name, true, |node, value| sysfs::write(node, value))
}

pub(super) fn set_direct(name: &str) -> Result<Profiles, String> {
    set_with(name, false, sysfs::write_direct)
}

fn set_with(
    name: &str,
    interactive: bool,
    write: impl FnOnce(&Path, &str) -> Result<(), String>,
) -> Result<Profiles, String> {
    set_profile(
        read()?,
        name,
        |name| super::conflict::set_with_power_profiles(name, interactive),
        write,
    )
}

fn set_profile(
    before: Profiles,
    name: &str,
    route: impl FnOnce(&str) -> Result<bool, String>,
    write: impl FnOnce(&Path, &str) -> Result<(), String>,
) -> Result<Profiles, String> {
    let wanted = before
        .choices
        .iter()
        .find(|choice| choice.eq_ignore_ascii_case(name))
        .cloned()
        .ok_or_else(|| format!("'{name}' is not a profile this firmware offers."))?;
    let routed = route(&wanted)?;
    if !routed {
        write(&before.node, &wanted)?;
    }
    let after = read_node(&before.node)?;
    if after.current != wanted {
        let source = if routed {
            "The daemon accepted"
        } else {
            "Wrote"
        };
        return Err(format!(
            "{source} '{wanted}', but the firmware reports '{}'.",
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
    use super::{label, match_choice, read_at, set_profile};
    use crate::linux::test_support::TempTree;

    const ACPI: &str = "firmware/acpi/platform_profile";

    fn legacy(current: &str, choices: &str) -> TempTree {
        let sys = TempTree::new();
        sys.write(ACPI, current);
        sys.write("firmware/acpi/platform_profile_choices", choices);
        sys
    }

    fn device(sys: &TempTree, id: usize, name: &str, current: &str) {
        let base = format!("class/platform-profile/platform-profile-{id}");
        sys.write(&format!("{base}/name"), name);
        sys.write(&format!("{base}/profile"), current);
        sys.write(&format!("{base}/choices"), "quiet balanced performance");
    }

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

    #[test]
    fn prefers_hp_provider_over_aggregate_and_first_class_device() {
        let sys = legacy("balanced", "balanced");
        device(&sys, 0, "other-driver", "balanced");
        device(&sys, 1, "hp-wmi", "performance");
        let profiles = read_at(sys.path()).unwrap();
        assert!(profiles.node.ends_with("platform-profile-1/profile"));
        assert_eq!(profiles.current, "performance");
    }

    #[test]
    fn falls_back_to_aggregate_then_class_and_reports_missing_interface() {
        let sys = legacy("balanced", "quiet balanced");
        device(&sys, 0, "other-driver", "performance");
        assert_eq!(read_at(sys.path()).unwrap().node, sys.path().join(ACPI));
        let class_only = TempTree::new();
        assert!(read_at(class_only.path()).is_err());
        device(&class_only, 0, "other-driver", "performance");
        assert_eq!(read_at(class_only.path()).unwrap().current, "performance");
    }

    #[test]
    fn applies_a_writable_choice_from_custom() {
        let sys = legacy("custom", "quiet balanced");
        let before = read_at(sys.path()).unwrap();
        assert_eq!(before.current, "custom");
        assert_eq!(before.choices, ["quiet", "balanced"]);
        let after = set_profile(
            before,
            "Balanced",
            |_| Ok(false),
            |node, value| {
                assert_eq!(node, sys.path().join(ACPI));
                sys.write(ACPI, value);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(after.current, "balanced");
    }

    #[test]
    fn rejects_unlisted_profiles_before_routing_or_writing() {
        for choices in ["", "quiet balanced"] {
            let sys = legacy("custom", choices);
            let err = set_profile(
                read_at(sys.path()).unwrap(),
                "performance",
                |_| panic!("must validate first"),
                |_, _| panic!("must not write"),
            )
            .unwrap_err();
            assert!(err.contains("not a profile"));
        }
    }

    #[test]
    fn rejects_a_different_firmware_preset_after_direct_write() {
        let sys = legacy("custom", "quiet cool balanced");
        let err = set_profile(
            read_at(sys.path()).unwrap(),
            "quiet",
            |_| Ok(false),
            |_, _| {
                sys.write(ACPI, "cool");
                Ok(())
            },
        )
        .unwrap_err();
        assert_eq!(err, "Wrote 'quiet', but the firmware reports 'cool'.");
    }

    #[test]
    fn daemon_routes_never_write_sysfs_and_require_the_requested_firmware_preset() {
        let sys = legacy("balanced", "balanced performance");
        let before = read_at(sys.path()).unwrap();
        let err = set_profile(
            before.clone(),
            "performance",
            |_| Err("daemon rejected the request".to_owned()),
            |_, _| panic!("must not fall back"),
        )
        .unwrap_err();
        assert_eq!(err, "daemon rejected the request");
        let err = set_profile(
            before.clone(),
            "performance",
            |_| Ok(true),
            |_, _| panic!("must not write after routing"),
        )
        .unwrap_err();
        assert_eq!(
            err,
            "The daemon accepted 'performance', but the firmware reports 'balanced'."
        );
        let after = set_profile(
            before,
            "performance",
            |_| {
                sys.write(ACPI, "performance");
                Ok(true)
            },
            |_, _| panic!("must not write after routing"),
        )
        .unwrap();
        assert_eq!(after.current, "performance");
    }

    #[test]
    fn mapped_power_saver_policy_still_requires_an_exact_firmware_match() {
        let sys = legacy("balanced", "balanced low-power quiet");
        let request = |preset| {
            set_profile(
                read_at(sys.path()).unwrap(),
                preset,
                |_| {
                    sys.write(ACPI, "low-power");
                    Ok(true)
                },
                |_, _| panic!("must not fall back to a direct write"),
            )
        };
        assert_eq!(request("low-power").unwrap().current, "low-power");
        assert_eq!(
            request("quiet").unwrap_err(),
            "The daemon accepted 'quiet', but the firmware reports 'low-power'."
        );
    }
}
