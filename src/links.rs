//! Pages and tools HorsePower opens. Everything goes through Explorer, so this
//! elevated process never starts a browser or an app with its own rights.

use std::path::PathBuf;
use std::process::Command;

use windows::core::{HSTRING, PWSTR};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
};
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::UI::Shell::{FOLDERID_ProgramFilesX86, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

#[derive(Debug, Clone, Copy)]
pub enum Target {
    /// A fixed https or ms-settings address.
    Page(&'static str),
    /// An installed Store app: package family name and application id.
    App(&'static str, &'static str),
    /// One of HP's test programs, which HP installs under Program Files.
    HpTool(&'static str),
    MemoryTest,
}

/// Asked of Windows, not read from environment variables the user can set.
fn windows_folder() -> Option<PathBuf> {
    let mut buffer = [0u16; 260];
    let length = unsafe { GetSystemWindowsDirectoryW(Some(&mut buffer)) } as usize;
    (length > 0 && length < buffer.len())
        .then(|| String::from_utf16_lossy(&buffer[..length]).into())
}

fn program_files_x86() -> Option<PathBuf> {
    unsafe {
        let path: PWSTR =
            SHGetKnownFolderPath(&FOLDERID_ProgramFilesX86, KF_FLAG_DEFAULT, None).ok()?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0.cast_const().cast()));
        text.ok().map(PathBuf::from)
    }
}

/// myHP's copy of the tool first, then HP Support Assistant's.
fn hp_tool(name: &str) -> Option<PathBuf> {
    let root = program_files_x86()?.join("HP");
    ["HPX Support", "HP Support Framework"]
        .iter()
        .map(|folder| {
            root.join(folder)
                .join("Resources")
                .join(name)
                .join(format!("{name}.exe"))
        })
        .find(|path| path.is_file())
}

fn installed(family: &str) -> bool {
    let path = HSTRING::from(format!(
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData\{family}"
    ));
    let mut key = HKEY::default();
    unsafe {
        let found = RegOpenKeyExW(HKEY_CURRENT_USER, &path, None, KEY_READ, &mut key).is_ok();
        if found {
            let _ = RegCloseKey(key);
        }
        found
    }
}

/// What Explorer is asked to open, or `None` when this PC does not have it.
fn argument(target: Target) -> Option<String> {
    match target {
        Target::Page(address) => Some(address.to_owned()),
        Target::App(family, id) => {
            installed(family).then(|| format!(r"shell:AppsFolder\{family}!{id}"))
        }
        Target::HpTool(name) => hp_tool(name)?.to_str().map(str::to_owned),
        Target::MemoryTest => {
            let path = windows_folder()?.join(r"System32\MdSched.exe");
            path.is_file().then(|| path.to_str().map(str::to_owned))?
        }
    }
}

pub fn available(target: Target) -> bool {
    argument(target).is_some()
}

pub fn open(target: Target) -> Result<(), String> {
    let explorer = windows_folder().ok_or("Could not find Windows.")?;
    let argument = argument(target).ok_or("That is not installed on this PC.")?;
    Command::new(explorer.join("explorer.exe"))
        .arg(argument)
        .spawn()
        .map(drop)
        .map_err(|err| format!("Could not open it: {err}"))
}
