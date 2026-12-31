//! Command-line HorsePower for Linux.

use super::{audio, backlight, bioscfg, conflict, device, power, profile};

const USAGE: &str = "Usage: hp-control <status|probe|list|set PROFILE|brightness [PERCENT]|fan on|off|battery-extender on|off>";

fn print_status() -> Result<(), String> {
    let device = device::read();
    println!(
        "Device: {} {}",
        device.vendor.as_deref().unwrap_or("Unknown vendor"),
        device.product.as_deref().unwrap_or("Unknown product")
    );
    if let Some(bios) = &device.bios {
        println!("BIOS: {bios}");
    }
    match power::on_ac() {
        Some(true) => println!("Power: plugged in"),
        Some(false) => println!("Power: battery"),
        None => println!("Power: unavailable"),
    }
    if let Some(battery) = power::battery() {
        if let Some(percent) = battery.percent {
            println!("Battery: {percent}%");
        }
        if let Some(health) = battery.health_percent {
            println!("Battery health: {health}%");
        }
    }
    match profile::read() {
        Ok(profiles) => println!("Profile: {}", profiles.current),
        Err(err) => println!("Profile: unavailable ({err})"),
    }
    if let Some(percent) = backlight::percent() {
        println!("Brightness: {percent}%");
    }
    if let Some(volume) = audio::volume() {
        println!(
            "Volume: {}%{}",
            volume.percent,
            if volume.muted { " muted" } else { "" }
        );
    }
    for switch in bioscfg::switches() {
        println!("{}: {}", switch.label, if switch.on { "on" } else { "off" });
    }
    Ok(())
}

fn parse_on(value: &str) -> Result<bool, String> {
    match value.to_ascii_lowercase().as_str() {
        "on" | "enable" | "enabled" | "1" => Ok(true),
        "off" | "disable" | "disabled" | "0" => Ok(false),
        _ => Err("Use on or off.".to_owned()),
    }
}

fn parse_brightness(value: &str) -> Result<u8, String> {
    value
        .parse::<u8>()
        .ok()
        .filter(|percent| *percent <= 100)
        .ok_or_else(|| "Brightness must be 0-100.".to_owned())
}

pub fn run(args: &[String]) -> Result<(), String> {
    match args {
        [] => {
            println!("{USAGE}");
            Ok(())
        }
        [flag] if matches!(flag.as_str(), "-h" | "--help" | "help") => {
            println!("{USAGE}");
            Ok(())
        }
        [command] if command == "status" => {
            print_status()?;
            let diagnostics = conflict::inspect();
            let services: Vec<_> = diagnostics.active_services().collect();
            if !services.is_empty() {
                println!("Active services: {}", services.join(", "));
            }
            Ok(())
        }
        [command] if command == "probe" => {
            print_status()?;
            for (name, state) in conflict::inspect().rows() {
                println!("{name}: {state}");
            }
            println!(
                "Profiles: {}",
                if profile::read().is_ok() {
                    "available"
                } else {
                    "missing"
                }
            );
            println!(
                "BIOS switches: {}",
                if bioscfg::switches().is_empty() {
                    "missing"
                } else {
                    "available"
                }
            );
            println!(
                "Brightness: {}",
                if backlight::percent().is_some() {
                    "available"
                } else {
                    "missing"
                }
            );
            println!(
                "Audio: {}",
                if audio::volume().is_some() {
                    "available"
                } else {
                    "missing"
                }
            );
            println!(
                "Microphone: {}",
                if audio::mic_volume().is_some() {
                    "available"
                } else {
                    "missing"
                }
            );
            Ok(())
        }
        [command] if command == "list" => {
            let profiles = profile::read()?;
            for choice in profiles.choices {
                let mark = if choice == profiles.current { "*" } else { " " };
                println!("{mark} {choice}");
            }
            Ok(())
        }
        [command, name @ ..] if command == "set" && !name.is_empty() => {
            let profiles = profile::set(&name.join(" "))?;
            println!("{}", profiles.current);
            Ok(())
        }
        [command] if command == "brightness" => {
            let percent = backlight::percent().ok_or("Brightness is unavailable.")?;
            println!("{percent}");
            Ok(())
        }
        [command, value] if command == "brightness" => {
            let percent = parse_brightness(value)?;
            println!("{}", backlight::set(percent)?);
            Ok(())
        }
        [command, value] if command == "fan" => {
            let switch = bioscfg::set("Fan Always On", parse_on(value)?)?;
            println!("{}", if switch.on { "on" } else { "off" });
            Ok(())
        }
        [command, value] if command == "battery-extender" => {
            let switch = bioscfg::set("Adaptive Battery Extender", parse_on(value)?)?;
            println!("{}", if switch.on { "on" } else { "off" });
            Ok(())
        }
        _ => Err(USAGE.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_brightness, run};
    use crate::linux::test_support::TempTree;
    use std::fs::{self, Permissions};
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    #[test]
    fn validates_brightness_before_attempting_hardware_access() {
        for (input, expected) in [("0", 0), ("50", 50), ("100", 100)] {
            assert_eq!(parse_brightness(input), Ok(expected));
        }
        for input in ["", "-1", "101", "255", "256", "wrong"] {
            let args = ["brightness".to_owned(), input.to_owned()];
            assert_eq!(run(&args).unwrap_err(), "Brightness must be 0-100.");
        }
    }

    #[test]
    fn cachy_check_distinguishes_missing_commands_from_failures() {
        let fixture = TempTree::new();
        let install_stub = |name: &str, body: &str| {
            fixture.write(name, &format!("#!/bin/sh\n{body}\n"));
            fs::set_permissions(fixture.path().join(name), Permissions::from_mode(0o755)).unwrap();
        };
        install_stub("uname", "echo fixture");
        install_stub("cat", "exit 1");
        install_stub("ls", "exit 0");
        let output = || {
            let output = Command::new("/bin/sh")
                .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/linux/cachy-check.sh"))
                .env("PATH", fixture.path())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "cachy-check exited {}\nstdout: {}\nstderr: {}",
                output.status,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8(output.stdout).unwrap()
        };
        let missing = output();
        assert!(missing.contains("powerprofilesctl: missing"));
        assert!(missing.contains("systemctl: missing"));
        assert!(missing.contains("hp-control: not installed"));

        install_stub("powerprofilesctl", "exit 7");
        install_stub("systemctl", "exit 9");
        install_stub("hp-control", "exit 8");
        let failing = output();
        assert!(failing.contains("powerprofilesctl get: failed (exit 7)"));
        assert!(failing.contains("systemctl is-active: failed (exit 9)"));
        assert!(failing.contains("hp-control status: failed (exit 8)"));
        assert!(!failing.contains("hp-control: not installed"));

        install_stub("systemctl", "echo inactive; exit 3");
        assert!(output().contains("power-profiles-daemon: inactive"));
    }
}
