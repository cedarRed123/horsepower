//! Ask polkit for a single sysfs write. The GUI itself stays unelevated.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const ALLOWED: [&str; 4] = [
    "/sys/firmware/acpi/platform_profile",
    "/sys/class/platform-profile/",
    "/sys/class/firmware-attributes/hp-bioscfg/",
    "/sys/class/backlight/",
];

fn allowed(path: &Path) -> bool {
    let text = path.to_string_lossy();
    ALLOWED.iter().any(|prefix| text.starts_with(prefix))
}

pub fn write(path: &Path, value: &str) -> Result<(), String> {
    if !allowed(path) {
        return Err(format!(
            "Refusing to elevate a write outside the HP sysfs paths: {}",
            path.display()
        ));
    }
    let mut child = Command::new("pkexec")
        .args(["tee", &path.to_string_lossy()])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("Could not ask for permission to write {}: {err}", path.display()))?;
    child
        .stdin
        .take()
        .ok_or_else(|| "Could not send the new value.".to_owned())?
        .write_all(value.as_bytes())
        .map_err(|err| format!("Could not send the new value: {err}"))?;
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
