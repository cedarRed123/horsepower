//! Pages and tools HorsePower opens. Web pages, settings and Store apps go
//! through Explorer, so this elevated process never starts a browser or an app
//! with its own rights. HP's test programs and the memory test need those rights,
//! and would ask for them through Explorer, so they are started directly.

use std::path::PathBuf;
use std::process::Command;

use windows::core::HSTRING;
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
};
use windows::Win32::UI::Shell::FOLDERID_ProgramFilesX86;

use crate::environment::{self, known_folder, protected, windows_folder};

#[derive(Debug, Clone, Copy)]
pub enum Target {
    /// A fixed https or ms-settings address.
    Page(&'static str),
    /// An installed Store app: package family name and application id.
    App(&'static str, &'static str),
    /// An address one Store app handles: its package family name, then the address.
    AppPage(&'static str, &'static str),
    /// One of HP's test programs, which HP installs under Program Files. It is
    /// run with this process's rights, which it needs.
    HpTool(&'static str),
    /// An HP program handed to Explorer: this process gives it none of its
    /// rights, so Windows asks if it needs them.
    HpToolViaExplorer(&'static str),
    MemoryTest,
}

/// How a target is started.
enum Launch {
    /// Handed to Explorer, so it runs without administrator rights.
    Explorer(String),
    /// A program in a folder only administrators write to, run with this
    /// process's rights.
    Elevated(PathBuf),
}

/// myHP's copy of the tool first, then HP Support Assistant's.
fn hp_tool(name: &str) -> Option<PathBuf> {
    let files = known_folder(&FOLDERID_ProgramFilesX86)?;
    ["HPX Support", "HP Support Framework"]
        .iter()
        .find_map(|folder| {
            let path = files
                .join("HP")
                .join(folder)
                .join("Resources")
                .join(name)
                .join(format!("{name}.exe"));
            protected(&files, path)
        })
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

/// `None` when this PC does not have it.
fn launch(target: Target) -> Option<Launch> {
    match target {
        Target::Page(address) => Some(Launch::Explorer(address.to_owned())),
        Target::App(family, id) => {
            installed(family).then(|| Launch::Explorer(format!(r"shell:AppsFolder\{family}!{id}")))
        }
        Target::AppPage(family, address) => {
            installed(family).then(|| Launch::Explorer(address.to_owned()))
        }
        Target::HpTool(name) => hp_tool(name).map(Launch::Elevated),
        Target::HpToolViaExplorer(name) => {
            Some(Launch::Explorer(hp_tool(name)?.to_str()?.to_owned()))
        }
        Target::MemoryTest => {
            let system = windows_folder()?.join("System32");
            protected(&system, system.join("MdSched.exe")).map(Launch::Elevated)
        }
    }
}

pub fn available(target: Target) -> bool {
    launch(target).is_some()
}

pub fn open(target: Target) -> Result<(), String> {
    let command = match launch(target).ok_or("That is not installed on this PC.")? {
        Launch::Explorer(argument) => {
            let explorer = windows_folder().ok_or("Could not find Windows.")?;
            Command::new(explorer.join("explorer.exe"))
                .arg(argument)
                .spawn()
        }
        // No arguments, its own folder, and nothing from the user's environment.
        Launch::Elevated(program) => Command::new(&program)
            .current_dir(program.parent().ok_or("Could not find its folder.")?)
            .env_clear()
            .envs(environment::clean().ok_or("Could not read the Windows folders.")?)
            .spawn(),
    };
    command
        .map(drop)
        .map_err(|err| format!("Could not open it: {err}"))
}
