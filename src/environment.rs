//! What this elevated process trusts from outside: the Windows folder variables,
//! the environment it hands to programs, and where those programs may be.
//!
//! COM expands `%SystemRoot%` and the like in machine-wide server paths from this
//! process's environment, which the user's own settings (HKCU\Environment) can
//! override, so it is reset to what Windows itself says.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use windows::core::GUID;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_Profile, FOLDERID_ProgramData, FOLDERID_ProgramFiles,
    FOLDERID_ProgramFilesCommon, FOLDERID_ProgramFilesCommonX64, FOLDERID_ProgramFilesCommonX86,
    FOLDERID_ProgramFilesX64, FOLDERID_ProgramFilesX86, FOLDERID_Public, FOLDERID_RoamingAppData,
    SHGetKnownFolderPath, KF_FLAG_DEFAULT,
};

const FOLDERS: [(&str, GUID); 8] = [
    ("ProgramFiles", FOLDERID_ProgramFiles),
    ("ProgramFiles(x86)", FOLDERID_ProgramFilesX86),
    ("ProgramW6432", FOLDERID_ProgramFilesX64),
    ("CommonProgramFiles", FOLDERID_ProgramFilesCommon),
    ("CommonProgramFiles(x86)", FOLDERID_ProgramFilesCommonX86),
    ("CommonProgramW6432", FOLDERID_ProgramFilesCommonX64),
    ("ProgramData", FOLDERID_ProgramData),
    ("ALLUSERSPROFILE", FOLDERID_ProgramData),
];

pub fn windows_folder() -> Option<PathBuf> {
    let mut buffer = [0u16; 260];
    let length = unsafe { GetSystemWindowsDirectoryW(Some(&mut buffer)) } as usize;
    (length > 0 && length < buffer.len())
        .then(|| String::from_utf16_lossy(&buffer[..length]).into())
}

pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0.cast_const().cast()));
        text.ok().map(PathBuf::from)
    }
}

/// Call before starting a thread or using COM.
pub fn repair() -> Option<()> {
    let windows = windows_folder()?;
    let windows = windows.to_str()?;
    let drive = windows.get(..2).filter(|drive| drive.ends_with(':'))?;
    // These first: Windows stores some of the folders in terms of them.
    std::env::set_var("SystemRoot", windows);
    std::env::set_var("windir", windows);
    std::env::set_var("SystemDrive", drive);
    for (name, id) in &FOLDERS {
        std::env::set_var(name, known_folder(id)?);
    }
    Some(())
}

/// The whole environment for a program started with administrator rights, after
/// `repair`. Nothing else is passed on: a PATH entry or a .NET profiler variable
/// in the user's settings would load their code into it.
pub fn clean() -> Option<Vec<(&'static str, OsString)>> {
    let windows = windows_folder()?;
    let system = windows.join("System32");
    let mut variables = ["SystemRoot", "windir", "SystemDrive"]
        .into_iter()
        .chain(FOLDERS.map(|(name, _)| name))
        .map(|name| Some((name, std::env::var_os(name)?)))
        .collect::<Option<Vec<_>>>()?;
    for (name, id) in [
        ("USERPROFILE", FOLDERID_Profile),
        ("APPDATA", FOLDERID_RoamingAppData),
        ("LOCALAPPDATA", FOLDERID_LocalAppData),
        ("PUBLIC", FOLDERID_Public),
    ] {
        variables.push((name, known_folder(&id)?.into()));
    }
    let temp = known_folder(&FOLDERID_LocalAppData)?.join("Temp");
    let path = std::env::join_paths([&system, &windows, &system.join("Wbem")]).ok()?;
    variables.extend([
        ("TEMP", temp.clone().into()),
        ("TMP", temp.into()),
        ("PATH", path),
        ("PATHEXT", ".COM;.EXE;.BAT;.CMD".into()),
        ("ComSpec", system.join("cmd.exe").into()),
    ]);
    Some(variables)
}

/// `path`, if the file it leads to really is under `root`, a folder that only
/// administrators can write to.
pub fn protected(root: &Path, path: PathBuf) -> Option<PathBuf> {
    let real = path.canonicalize().ok()?;
    let inside = real.starts_with(root.canonicalize().ok()?);
    (inside && real.is_file()).then_some(real)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    // One test for both, because it changes the environment that `clean` reads.
    #[test]
    fn replaces_poisoned_variables() {
        let poisoned = r"C:\poisoned";
        let names = ["SystemRoot", "windir", "SystemDrive"]
            .into_iter()
            .chain(FOLDERS.map(|(name, _)| name));
        for name in names.clone() {
            std::env::set_var(name, poisoned);
        }
        assert_eq!(repair(), Some(()));
        for name in names {
            let value = std::env::var(name).unwrap();
            assert!(value != poisoned && Path::new(&value).is_dir(), "{name}");
        }

        // What a started program sees. /d skips the user's AutoRun commands.
        std::env::set_var("COR_PROFILER_PATH", poisoned);
        let system = windows_folder().unwrap().join("System32");
        let output = Command::new(system.join("cmd.exe"))
            .args(["/d", "/c", "set"])
            .env_clear()
            .envs(clean().unwrap())
            .output()
            .unwrap();
        let seen = String::from_utf8_lossy(&output.stdout);
        assert!(seen.contains("SystemRoot="), "{seen}");
        assert!(
            !seen.contains("COR_") && !seen.contains("poisoned"),
            "{seen}"
        );
    }

    #[test]
    fn accepts_only_files_inside_the_folder() {
        let system = windows_folder().unwrap().join("System32");
        let file = system.join("kernel32.dll");
        assert_eq!(
            protected(&system, file.clone()),
            Some(file.canonicalize().unwrap())
        );
        assert_eq!(protected(&system, system.join(r"..\explorer.exe")), None);
        assert_eq!(protected(&system, system.join("missing.exe")), None);
    }
}
