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
    let others = conflict::active();
    if !others.is_empty() {
        println!("Also running: {}", others.join(", "));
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
        [command] if command == "status" => print_status(),
        [command] if command == "probe" => {
            print_status()?;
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
            let percent: u8 = value
                .parse()
                .map_err(|_| "Brightness must be 0-100.".to_owned())?;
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
