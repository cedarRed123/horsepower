//! Linux backends for HorsePower. Windows HP software tools are not copied here.

pub mod audio;
pub mod backlight;
pub mod bioscfg;
pub mod cli;
pub mod conflict;
pub mod device;
pub mod elevate;
pub mod power;
pub mod profile;
pub mod saved_profiles;
pub mod sysfs;
pub mod update;

#[cfg(test)]
mod test_support;
