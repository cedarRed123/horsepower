//! How HorsePower itself starts and closes.

use windows::core::Result;

use crate::store::Key;
use crate::tasks;

/// The sign-in task that `install.ps1` registers.
const TASK: &str = "HorsePower Background";

#[derive(Clone, Copy, PartialEq)]
pub struct Options {
    /// Closing the window leaves HorsePower by the clock.
    pub close_to_tray: bool,
    pub minimise_to_tray: bool,
    /// At sign-in, no window.
    pub start_minimised: bool,
    /// Asks GitHub for a newer version when the window opens.
    pub check_for_updates: bool,
}

const DEFAULT: Options = Options {
    close_to_tray: true,
    minimise_to_tray: false,
    start_minimised: true,
    check_for_updates: true,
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
    }
}

pub fn write(options: Options) -> Result<()> {
    let key = key()?;
    key.set_number("CloseToTray", options.close_to_tray.into())?;
    key.set_number("MinimiseToTray", options.minimise_to_tray.into())?;
    key.set_number("StartMinimised", options.start_minimised.into())?;
    key.set_number("CheckForUpdates", options.check_for_updates.into())
}

/// Whether this PC has passed the compatibility check.
pub fn compatible() -> bool {
    key().is_ok_and(|key| key.number("Compatible") == Some(1))
}

pub fn set_compatible() -> Result<()> {
    key()?.set_number("Compatible", 1)
}

/// Whether HorsePower starts at sign-in. `None` if it is not installed.
pub fn starts_with_windows() -> Option<bool> {
    tasks::enabled(TASK).ok()
}

pub fn set_start_with_windows(on: bool) -> Result<()> {
    tasks::enable(TASK, on)
}
