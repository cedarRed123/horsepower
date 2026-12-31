//! Newer HorsePower releases from GitHub. Linux only notifies and opens the page.

use std::process::Command;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://api.github.com/repos/cedarRed123/horsepower/releases?per_page=20";
pub const PAGE: &str = "https://github.com/cedarRed123/horsepower/releases";

fn version(text: &str) -> Option<(u32, u32, u32)> {
    let core = text
        .strip_prefix('v')
        .unwrap_or(text)
        .split(['-', '+'])
        .next()?;
    let mut parts = core.split('.');
    let version = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    );
    parts.next().is_none().then_some(version)
}

fn latest_linux_tag(text: &str) -> Option<String> {
    let releases: serde_json::Value = serde_json::from_str(text).ok()?;
    releases
        .as_array()?
        .iter()
        .filter_map(|release| {
            if release["draft"].as_bool() == Some(true) {
                return None;
            }
            let has_linux = release["assets"].as_array()?.iter().any(|asset| {
                asset["name"].as_str().is_some_and(|name| {
                    [".tar.gz", ".deb", ".rpm", ".pkg.tar.zst"]
                        .iter()
                        .any(|suffix| name.ends_with(suffix))
                })
            });
            if !has_linux {
                return None;
            }
            let tag = release["tag_name"].as_str()?;
            Some((version(tag)?, tag))
        })
        .max_by_key(|(version, _)| *version)
        .map(|(_, tag)| tag.to_owned())
}

/// The newest GitHub tag with Linux downloads, if curl can read the releases list.
pub fn latest_tag() -> Option<String> {
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "5",
            "--max-time",
            "15",
            "-A",
            "HorsePower",
            RELEASES,
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    latest_linux_tag(std::str::from_utf8(&output.stdout).ok()?)
}

pub fn available() -> Option<String> {
    let tag = latest_tag()?;
    let newer = version(&tag)? > version(VERSION)?;
    newer.then_some(tag)
}

pub fn open_page() -> Result<(), String> {
    let status = Command::new("xdg-open")
        .arg(PAGE)
        .status()
        .map_err(|err| format!("Could not open the releases page: {err}"))?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| "Could not open the releases page.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::latest_linux_tag;

    #[test]
    fn picks_the_newest_release_with_a_linux_asset() {
        let fixture = r#"[
            {"tag_name":"v20.0.0","assets":[{"name":"HorsePowerSetup.exe"}],"body":"\"tag_name\": \"v90.0.0\""},
            {"tag_name":"v9.0.0","assets":[],"tarball_url":"https://example.invalid/source.tar.gz"},
            {"tag_name":"v8.0.0","draft":true,"assets":[{"name":"horsepower.deb"}]},
            {"tag_name":"v7.0.0.1","assets":[{"name":"horsepower.rpm"}]},
            {"tag_name":"v1.2.0","assets":[{"name":"horsepower-linux.tar.gz"}]},
            {"tag_name":"v2.6.0","assets":[{"name":"horsepower.rpm"}]},
            {"tag_name":"v2.10.0","prerelease":true,"assets":[{"name":"horsepower.pkg.tar.zst"}]},
            {"tag_name":"v2.4.0","assets":[{"name":"horsepower.deb"}]}
        ]"#;
        assert_eq!(latest_linux_tag(fixture).as_deref(), Some("v2.10.0"));
    }

    #[test]
    fn handles_each_packaging_format_and_rejects_missing_or_invalid_data() {
        for suffix in [".tar.gz", ".deb", ".rpm", ".pkg.tar.zst"] {
            let fixture =
                format!(r#"[{{"tag_name":"v1.0.0","assets":[{{"name":"horsepower{suffix}"}}]}}]"#);
            assert_eq!(latest_linux_tag(&fixture).as_deref(), Some("v1.0.0"));
        }
        for fixture in [
            "",
            "[]",
            "{}",
            "[",
            r#"[{"tag_name":"v1.0.0","assets":[{},null]}]"#,
            r#"[{"tag_name":"v1.0.0","assets":[{"name":"horsepower.exe"}]}]"#,
        ] {
            assert_eq!(latest_linux_tag(fixture), None);
        }
    }
}
