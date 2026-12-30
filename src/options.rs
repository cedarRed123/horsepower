//! How HorsePower itself starts and closes.

use windows::core::Result;

use crate::store::Key;
use crate::tasks;

/// The sign-in task that the installer registers.
const TASK: &str = "HorsePower Background";
const VERSION: &str = env!("CARGO_PKG_VERSION");

pub use crate::update::Channel;

#[derive(Clone, Copy, PartialEq)]
pub struct Options {
    /// Closing the window leaves HorsePower by the clock.
    pub close_to_tray: bool,
    pub minimise_to_tray: bool,
    /// At sign-in, no window.
    pub start_minimised: bool,
    /// Asks GitHub for a newer version when the window opens.
    pub check_for_updates: bool,
    /// Stable skips GitHub pre-releases. Pre / nightly includes them.
    pub update_channel: Channel,
}

const DEFAULT: Options = Options {
    close_to_tray: true,
    minimise_to_tray: false,
    start_minimised: true,
    check_for_updates: true,
    update_channel: Channel::Stable,
};

fn key() -> Result<Key> {
    Key::open("Options")
}

pub fn read() -> Options {
    let key = key().ok();
    let flag = |name: &str, default: bool| {
        let value = key.as_ref().and_then(|key| key.number(name));
        value.map_or(default, |value| value != 0)
    };
    Options {
        close_to_tray: flag("CloseToTray", DEFAULT.close_to_tray),
        minimise_to_tray: flag("MinimiseToTray", DEFAULT.minimise_to_tray),
        start_minimised: flag("StartMinimised", DEFAULT.start_minimised),
        check_for_updates: flag("CheckForUpdates", DEFAULT.check_for_updates),
        update_channel: match key.as_ref().and_then(|key| key.number("UpdateChannel")) {
            Some(1) => Channel::Nightly,
            _ => Channel::Stable,
        },
    }
}

pub fn write(options: Options) -> Result<()> {
    let key = key()?;
    key.set_number("CloseToTray", options.close_to_tray.into())?;
    key.set_number("MinimiseToTray", options.minimise_to_tray.into())?;
    key.set_number("StartMinimised", options.start_minimised.into())?;
    key.set_number("CheckForUpdates", options.check_for_updates.into())?;
    key.set_number(
        "UpdateChannel",
        u32::from(options.update_channel == Channel::Nightly),
    )
}

/// Whether the user picked Stable or Pre / nightly in Settings.
pub fn channel_chosen() -> bool {
    key().ok().and_then(|key| key.number("UpdateChannelChosen")) == Some(1)
}

pub fn set_update_channel(channel: Channel, chosen: bool) -> Result<()> {
    let key = key()?;
    key.set_number("UpdateChannel", u32::from(channel == Channel::Nightly))?;
    if chosen {
        key.set_number("UpdateChannelChosen", 1)?;
    }
    Ok(())
}

/// Whether this PC has passed the compatibility check for this version.
pub fn compatible() -> bool {
    key().is_ok_and(|key| {
        key.number("Compatible") == Some(1)
            && key.text("CompatibleVersion").as_deref() == Some(VERSION)
    })
}

pub fn set_compatible() -> Result<()> {
    let key = key()?;
    key.set_number("Compatible", 1)?;
    key.set_text("CompatibleVersion", VERSION)?;
    if let Some(bios) = crate::device::bios_version() {
        key.set_text("CompatibleBios", &bios)?;
    }
    Ok(())
}

pub fn clear_compatible() -> Result<()> {
    let key = key()?;
    key.set_number("Compatible", 0)?;
    key.delete("CompatibleVersion")?;
    key.delete("CompatibleBios")
}

/// Recheck after a BIOS flash: the saved pass is only for that firmware.
pub fn compatible_for_this_bios() -> bool {
    if !compatible() {
        return false;
    }
    let Some(saved) = key().ok().and_then(|key| key.text("CompatibleBios")) else {
        let _ = clear_compatible();
        return false;
    };
    match crate::device::bios_version() {
        Some(now) if now == saved => true,
        Some(_) => {
            let _ = clear_compatible();
            false
        }
        None => {
            let _ = clear_compatible();
            false
        }
    }
}

pub fn switch_error() -> Option<String> {
    key().ok()?.text("LastSwitchError").filter(|text| !text.is_empty())
}

pub fn set_switch_error(error: Option<&str>) -> Result<()> {
    let key = key()?;
    match error {
        Some(error) if !error.is_empty() => key.set_text("LastSwitchError", error),
        _ => key.delete("LastSwitchError"),
    }
}

/// Whether HorsePower starts at sign-in. `None` if it is not installed.
pub fn starts_with_windows() -> Option<bool> {
    tasks::enabled(TASK).ok()
}

pub fn set_start_with_windows(on: bool) -> Result<()> {
    tasks::enable(TASK, on)
}
