use std::ffi::OsString;
use std::process::ExitCode;

#[cfg(all(test, windows))]
#[allow(dead_code)] // for the store
mod account;
#[cfg(windows)]
mod bios;
#[cfg(windows)]
mod cache;
#[cfg(test)]
mod display_hdr;
#[cfg(windows)]
#[allow(dead_code)] // the app uses the rest
mod environment;
#[cfg(all(test, windows))]
#[allow(dead_code)] // only for the tests of the next one
mod foreground;
#[cfg(all(test, windows))]
#[allow(dead_code)] // only its tests run here
mod hp_software;
#[cfg(all(test, windows))]
#[allow(dead_code)] // for the HP software
mod links;
#[cfg(all(test, windows))]
#[allow(dead_code)] // only the sysfs allowlist tests run here
#[path = "linux/elevate.rs"]
mod linux_elevate;
#[cfg(any(windows, test))]
mod modes;
#[cfg(windows)]
mod platform;
#[cfg(test)]
#[allow(dead_code)] // only its tests run here
mod settings;
#[cfg(all(test, windows))]
#[allow(dead_code)] // only its test runs here
mod store;
#[cfg(all(test, windows))]
#[allow(dead_code)] // for the HP software
mod tasks;
#[cfg(all(test, windows))]
#[allow(dead_code)] // only its tests run here
mod update;
#[cfg(all(test, windows))]
#[allow(dead_code)] // for the HP software
mod widgets;

#[cfg(windows)]
const USAGE: &str = "Usage: hp-control <open|status|cached-status|list|set PROFILE>";
#[cfg(not(windows))]
const USAGE: &str =
    "Usage: hp-control <status|probe|list|set PROFILE|brightness [PERCENT]|fan on|off|battery-extender on|off>";

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Help,
    Open,
    Status,
    CachedStatus,
    List,
    Set(String),
}

fn parse(args: Vec<String>) -> Result<Action, String> {
    match args.as_slice() {
        [command] if matches!(command.as_str(), "-h" | "--help" | "help") => Ok(Action::Help),
        [command] if command == "open" => Ok(Action::Open),
        [command] if command == "status" => Ok(Action::Status),
        [command] if command == "cached-status" => Ok(Action::CachedStatus),
        [command] if command == "list" => Ok(Action::List),
        [command, profile @ ..] if command == "set" && !profile.is_empty() => {
            let profile = profile.join(" ").trim().to_owned();
            if profile.is_empty() {
                Err(USAGE.to_owned())
            } else {
                Ok(Action::Set(profile))
            }
        }
        _ => Err(USAGE.to_owned()),
    }
}

fn run(action: Action) -> Result<ExitCode, String> {
    if action == Action::Help {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    run_platform(action)
}

#[cfg(windows)]
fn print_cache(data: cache::Snapshot) {
    println!("Cached myHP Performance Control data. Live profile unverified.");
    for (label, mode) in [
        ("Displayed profile", data.displayed),
        ("Last selected non-Power Saver profile", data.last_non_saver),
    ] {
        match mode {
            Some(code) => println!(
                "{label}: {} ({code})",
                modes::name(u8::try_from(code).unwrap_or(u8::MAX))
            ),
            None => println!("{label}: unavailable"),
        }
    }
    for (label, value) in [
        ("Energy Saver", data.energy_saver),
        ("Promoted to Performance", data.promoted),
        ("On AC power", data.on_ac),
    ] {
        let state = match value {
            Some(true) => "yes",
            Some(false) => "no",
            None => "unavailable",
        };
        println!("{label}: {state}");
    }
}

#[cfg(windows)]
fn run_platform(action: Action) -> Result<ExitCode, String> {
    let _apartment = platform::Apartment::initialize()
        .map_err(|err| format!("Could not initialize Windows COM: {err}"))?;
    if action == Action::CachedStatus {
        print_cache(cache::read()?);
    } else {
        platform::run(action)?;
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(not(windows))]
#[allow(
    dead_code,
    reason = "The Linux GUI compiles the same modules and uses the GUI-only APIs."
)]
mod linux;

#[cfg(not(windows))]
fn run_platform(_: Action) -> Result<ExitCode, String> {
    unreachable!("Linux uses the raw argument list")
}

fn main() -> ExitCode {
    // This tool is run elevated too. Before any thread or COM call.
    #[cfg(windows)]
    if unsafe {
        windows::Win32::System::LibraryLoader::SetDefaultDllDirectories(
            windows::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32
                | windows::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_APPLICATION_DIR,
        )
    }
    .is_err()
    {
        eprintln!("Could not restrict DLL loading.");
        return ExitCode::FAILURE;
    }
    #[cfg(windows)]
    if environment::repair().is_none() {
        eprintln!("Could not reset the Windows folder variables.");
        return ExitCode::FAILURE;
    }
    let args = std::env::args_os()
        .skip(1)
        .map(OsString::into_string)
        .collect::<Result<Vec<_>, _>>();
    #[cfg(not(windows))]
    {
        match args
            .map_err(|_| "Arguments must be valid Unicode".to_owned())
            .and_then(|args| linux::cli::run(&args))
        {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("{err}");
                ExitCode::FAILURE
            }
        }
    }
    #[cfg(windows)]
    match args
        .map_err(|_| "Arguments must be valid Unicode".to_owned())
        .and_then(parse)
        .and_then(run)
    {
        Ok(code) => code,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn parses_read_only_commands() {
        assert_eq!(parse(arguments(&["open"])), Ok(Action::Open));
        assert_eq!(parse(arguments(&["status"])), Ok(Action::Status));
        assert_eq!(
            parse(arguments(&["cached-status"])),
            Ok(Action::CachedStatus)
        );
        assert_eq!(parse(arguments(&["list"])), Ok(Action::List));
    }

    #[test]
    fn parses_multiword_profiles() {
        assert_eq!(
            parse(arguments(&["set", "Quiet Enhanced"])),
            Ok(Action::Set("Quiet Enhanced".to_owned()))
        );
        assert_eq!(
            parse(arguments(&["set", "Smart", "sense"])),
            Ok(Action::Set("Smart sense".to_owned()))
        );
    }

    #[test]
    fn rejects_invalid_syntax() {
        for args in [
            &[][..],
            &["set"],
            &["set", " "],
            &["list", "extra"],
            &["unknown"],
        ] {
            assert!(parse(arguments(args)).is_err());
        }
    }
}
