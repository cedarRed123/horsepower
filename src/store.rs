//! HorsePower's own data, under HKLM\SOFTWARE\HorsePower\<folder>\<user SID>. The
//! elevated app acts on it by itself, so it lives where only an administrator can
//! write.

use windows::core::{Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegEnumValueW, RegGetValueW, RegSetValueExW, HKEY,
    HKEY_LOCAL_MACHINE, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_DWORD,
};

use crate::account::Sid;

pub struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

fn path(folder: &str) -> Result<String> {
    let account = Sid::user()?.text()?;
    Ok(format!(r"SOFTWARE\HorsePower\{folder}\{account}"))
}

impl Key {
    pub fn open(folder: &str) -> Result<Self> {
        let mut key = HKEY::default();
        let path = HSTRING::from(path(folder)?);
        unsafe { RegCreateKeyW(HKEY_LOCAL_MACHINE, PCWSTR(path.as_ptr()), &mut key).ok()? };
        Ok(Self(key))
    }

    /// Every value, read as text.
    pub fn texts(&self) -> Vec<(String, String)> {
        let mut texts = Vec::new();
        for index in 0.. {
            let mut name = [0u16; 128];
            let mut name_length = name.len() as u32;
            let mut data = [0u8; 8192];
            let mut data_length = data.len() as u32;
            let code = unsafe {
                RegEnumValueW(
                    self.0,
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
            texts.push((
                String::from_utf16_lossy(&name[..name_length as usize]),
                text.trim_end_matches('\0').to_owned(),
            ));
        }
        texts
    }

    fn set(&self, name: &str, kind: REG_VALUE_TYPE, bytes: &[u8]) -> Result<()> {
        let name = HSTRING::from(name);
        unsafe { RegSetValueExW(self.0, PCWSTR(name.as_ptr()), None, kind, Some(bytes)).ok() }
    }

    pub fn set_text(&self, name: &str, text: &str) -> Result<()> {
        let bytes: Vec<u8> = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        self.set(name, REG_SZ, &bytes)
    }

    pub fn text(&self, name: &str) -> Option<String> {
        self.texts()
            .into_iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }

    pub fn number(&self, name: &str) -> Option<u32> {
        let name = HSTRING::from(name);
        let (mut value, mut size) = (0u32, 4u32);
        unsafe {
            RegGetValueW(
                self.0,
                None,
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut value as *mut u32).cast()),
                Some(&mut size),
            )
        }
        .is_ok()
        .then_some(value)
    }

    pub fn set_number(&self, name: &str, value: u32) -> Result<()> {
        self.set(name, REG_DWORD, &value.to_le_bytes())
    }

    pub fn delete(&self, name: &str) -> Result<()> {
        let name = HSTRING::from(name);
        let code = unsafe { RegDeleteValueW(self.0, PCWSTR(name.as_ptr())) };
        if code == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        code.ok()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn data_is_machine_wide_and_per_user() {
        let path = super::path("Profiles").unwrap();
        assert!(
            path.starts_with(r"SOFTWARE\HorsePower\Profiles\S-1-"),
            "{path}"
        );
    }
}
