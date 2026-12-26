//! The Windows account this process runs as.

use windows::core::{Result, BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
use windows::Win32::Security::{
    CopySid, GetTokenInformation, TokenUser, PSID, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

windows::core::link!("advapi32.dll" "system" fn ConvertSidToStringSidW(sid: PSID, text: *mut PWSTR) -> BOOL);

/// A security identifier. The largest one takes 68 bytes.
pub struct Sid([u32; 17]);

impl Sid {
    /// S-1-5-18, LocalSystem.
    pub fn system() -> Self {
        let mut sid = [0; 17];
        sid[..3].copy_from_slice(&[0x0000_0101, 0x0500_0000, 18]);
        Self(sid)
    }

    pub fn user() -> Result<Self> {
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
                size_of_val(&buffer) as u32,
                &mut length,
            );
            let _ = CloseHandle(token);
            read?;
            let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
            let mut sid = Self([0; 17]);
            CopySid(size_of_val(&sid.0) as u32, sid.pointer(), user.User.Sid)?;
            Ok(sid)
        }
    }

    pub fn pointer(&mut self) -> PSID {
        PSID(self.0.as_mut_ptr().cast())
    }

    /// As in `S-1-5-18`.
    pub fn text(&mut self) -> Result<String> {
        unsafe {
            let mut text = PWSTR::null();
            ConvertSidToStringSidW(self.pointer(), &mut text).ok()?;
            let sid = text.to_string();
            let _ = LocalFree(Some(HLOCAL(text.0.cast())));
            Ok(sid?)
        }
    }
}
