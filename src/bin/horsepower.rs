//! HorsePower: the myHP settings for this laptop, in one small window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(windows))]
include!("../linux/bin.rs");

#[cfg(windows)]
include!("../horsepower_win.rs");
