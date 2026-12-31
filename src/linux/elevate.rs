//! Ask polkit for a single sysfs write. The GUI itself stays unelevated.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn helper_path() -> Option<PathBuf> {
    // pkexec must run the installed helper. A copy next to the exe can be replaced by the user.
    let installed = PathBuf::from("/usr/lib/horsepower/horsepower-write");
    installed.exists().then_some(installed)
}

// Allowed writes, all absolute normalized sysfs paths with no `..`:
//   /sys/firmware/acpi/platform_profile
//   /sys/class/platform-profile/<device>/profile
//   /sys/class/firmware-attributes/hp-bioscfg/attributes/<Fan Always On or Adaptive Battery>/current_value
//   /sys/class/backlight/<device>/brightness

fn bios_attribute(name: &str) -> bool {
    if !is_sysfs_name(name) {
        return false;
    }
    let normalized: String = name
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    matches!(
        normalized.as_str(),
        "fanalwayson" | "adaptivebatteryextender" | "adaptivebatteryoptimizer"
    )
}

fn is_sysfs_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name
            .bytes()
            .any(|byte| byte == b'/' || byte == b'\\' || byte == 0 || byte < 0x20)
}

fn allowed_text(path: &str) -> bool {
    if path.contains("..") || path.contains('\\') || path.contains("//") {
        return false;
    }
    if !path.starts_with("/sys/") || path.ends_with('/') {
        return false;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts
        .iter()
        .skip(1)
        .any(|part| part.is_empty() || *part == "." || *part == "..")
    {
        return false;
    }
    match parts.as_slice() {
        ["", "sys", "firmware", "acpi", "platform_profile"] => true,
        ["", "sys", "class", "platform-profile", name, "profile"] => is_sysfs_name(name),
        ["", "sys", "class", "firmware-attributes", "hp-bioscfg", "attributes", name, "current_value"] => {
            bios_attribute(name)
        }
        ["", "sys", "class", "backlight", name, "brightness"] => is_sysfs_name(name),
        _ => false,
    }
}

pub(super) fn allowed(path: &Path) -> bool {
    path.to_str().is_some_and(allowed_text)
}

pub fn write(path: &Path, value: &str) -> Result<(), String> {
    if !allowed(path) {
        return Err(format!(
            "Refusing to elevate a write outside the HP sysfs paths: {}",
            path.display()
        ));
    }
    let helper = helper_path().ok_or_else(|| {
        "The HorsePower write helper is missing. Install the package or copy linux/horsepower-write to /usr/lib/horsepower/.".to_owned()
    })?;
    let mut command = Command::new("pkexec");
    command.args([
        helper.to_string_lossy().as_ref(),
        &path.to_string_lossy(),
        value,
    ]);
    let child = command
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            format!(
                "Could not ask for permission to write {}: {err}",
                path.display()
            )
        })?;
    let output = child
        .wait_with_output()
        .map_err(|err| format!("The permission helper failed: {err}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "Permission denied writing {}. {}",
            path.display(),
            err.trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{allowed, allowed_text};
    use std::path::Path;

    #[test]
    fn allows_the_nodes_horsepower_writes() {
        for path in [
            "/sys/firmware/acpi/platform_profile",
            "/sys/class/platform-profile/platform-profile-0/profile",
            "/sys/class/firmware-attributes/hp-bioscfg/attributes/Fan Always On/current_value",
            "/sys/class/backlight/intel_backlight/brightness",
        ] {
            assert!(allowed_text(path), "{path}");
            assert!(allowed(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn rejects_dotdot_relative_and_unnormalized_paths() {
        for path in [
            "/sys/class/backlight/../../etc/passwd",
            "/sys/class/backlight/intel_backlight/brightness/../../../etc/passwd",
            "/sys/firmware/acpi/platform_profile/../platform_profile",
            "/sys/class/platform-profile/foo/../foo/profile",
            "/sys/class/firmware-attributes/hp-bioscfg/attributes/x/../../authentication/Admin/current_password",
            "sys/class/backlight/intel_backlight/brightness",
            "/sys/class/backlight//intel_backlight/brightness",
            "/sys/class/backlight/./intel_backlight/brightness",
            "/sys/class/backlight/intel_backlight/brightness/",
            "/sys/class/backlight/intel_backlight/type",
            "/sys/class/firmware-attributes/hp-bioscfg/authentication/Admin/current_password",
            "/sys/class/firmware-attributes/hp-bioscfg/attributes/Post Hotkey Delay/current_value",
            "/sys/firmware/acpi/platform_profile_choices",
            "/sys/class/platform-profile/platform-profile-0/choices",
            "/tmp/brightness",
        ] {
            assert!(!allowed_text(path), "{path}");
            assert!(!allowed(Path::new(path)), "{path}");
        }
    }
}
