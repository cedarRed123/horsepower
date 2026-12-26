//! Saved profiles, one text value each under
//! HKLM\SOFTWARE\HorsePower\Profiles\<user SID>. The elevated app applies them
//! by itself, so they live where only an administrator can write.

use windows::core::{Result, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, LocalFree, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, HANDLE, HLOCAL,
};
use windows::Win32::Security::{GetTokenInformation, TokenUser, PSID, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegEnumValueW, RegSetValueExW, HKEY,
    HKEY_LOCAL_MACHINE, REG_SZ,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use crate::settings::{Profile, When};

windows::core::link!("advapi32.dll" "system" fn ConvertSidToStringSidW(sid: PSID, text: *mut PWSTR) -> BOOL);

/// The key for the account this process runs as.
fn path() -> Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        // u64 keeps TOKEN_USER aligned; it and the largest SID fit.
        let mut buffer = [0u64; 16];
        let mut length = 0;
        let read = GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            std::mem::size_of_val(&buffer) as u32,
            &mut length,
        );
        let _ = CloseHandle(token);
        read?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text).ok()?;
        let sid = text.to_string();
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(format!(r"SOFTWARE\HorsePower\Profiles\{}", sid?))
    }
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

fn key() -> Result<Key> {
    let mut key = HKEY::default();
    let path = HSTRING::from(path()?);
    unsafe { RegCreateKeyW(HKEY_LOCAL_MACHINE, PCWSTR(path.as_ptr()), &mut key).ok()? };
    Ok(Key(key))
}

pub fn list() -> Result<Vec<Profile>> {
    let key = key()?;
    let mut profiles = Vec::new();
    for index in 0.. {
        let mut name = [0u16; 128];
        let mut name_length = name.len() as u32;
        let mut data = [0u8; 8192];
        let mut data_length = data.len() as u32;
        let code = unsafe {
            RegEnumValueW(
                key.0,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut name_length,
                None,
                None,
                Some(data.as_mut_ptr()),
                Some(&mut data_length),
            )
        };
        if code == ERROR_MORE_DATA {
            continue; // too long to be one of ours
        }
        if code.is_err() {
            break; // the end, or an error that the next index would repeat
        }
        let units: Vec<u16> = data[..data_length as usize]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let text = String::from_utf16_lossy(&units);
        profiles.push(Profile::decode(
            String::from_utf16_lossy(&name[..name_length as usize]),
            text.trim_end_matches('\0'),
        ));
    }
    profiles.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(profiles)
}

fn write(profile: &Profile) -> Result<()> {
    let bytes: Vec<u8> = profile
        .encode()
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let name = HSTRING::from(profile.name.as_str());
    unsafe { RegSetValueExW(key()?.0, PCWSTR(name.as_ptr()), None, REG_SZ, Some(&bytes)).ok() }
}

/// Saving with a condition or an app takes it away from whichever profile had it.
pub fn save(profile: &Profile) -> Result<()> {
    for mut other in list()? {
        if other.name == profile.name {
            continue;
        }
        let when = profile.when != When::Manual && other.when == profile.when;
        let app = profile.app.is_some() && other.app == profile.app;
        if when {
            other.when = When::Manual;
        }
        if app {
            other.app = None;
        }
        if when || app {
            write(&other)?;
        }
    }
    write(profile)
}

pub fn delete(name: &str) -> Result<()> {
    let name = HSTRING::from(name);
    let code = unsafe { RegDeleteValueW(key()?.0, PCWSTR(name.as_ptr())) };
    if code == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    code.ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn profiles_are_machine_wide_and_per_user() {
        let path = super::path().unwrap();
        assert!(
            path.starts_with(r"SOFTWARE\HorsePower\Profiles\S-1-"),
            "{path}"
        );
    }
}
