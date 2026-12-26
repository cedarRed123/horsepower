//! Named mutexes that keep the window and the background process out of each
//! other's way. They are per logon session. Another program could take these
//! names, which can only stop automatic switching, never cause it.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, HANDLE, WAIT_ABANDONED,
    WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenMutexW, ReleaseMutex, WaitForSingleObject, SYNCHRONIZATION_SYNCHRONIZE,
};

/// Exists while a window is open.
pub const WINDOW: PCWSTR = w!(r"Local\HorsePowerWindow");
/// Exists while the background process runs.
pub const BACKGROUND: PCWSTR = w!(r"Local\HorsePowerBackground");
/// Owned by whichever process is switching profiles.
const SWITCHING: PCWSTR = w!(r"Local\HorsePowerSwitching");

/// A handle that keeps a name in existence until dropped.
pub struct Named(HANDLE);

impl Named {
    /// The handle, and whether someone else already had the name.
    pub fn create(name: PCWSTR) -> Option<(Self, bool)> {
        unsafe {
            let handle = CreateMutexW(None, false, name).ok()?;
            let existed = GetLastError() == ERROR_ALREADY_EXISTS;
            Some((Self(handle), existed))
        }
    }
}

impl Drop for Named {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub fn exists(name: PCWSTR) -> bool {
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, name) } {
        Ok(handle) => {
            drop(Named(handle));
            true
        }
        Err(err) => err.code() == ERROR_ACCESS_DENIED.to_hresult(),
    }
}

/// The right to switch profiles. A mutex belongs to a thread, so keep this on one.
pub struct Switching {
    mutex: Named,
    owned: bool,
}

impl Switching {
    pub fn new() -> Option<Self> {
        let (mutex, _) = Named::create(SWITCHING)?;
        Some(Self {
            mutex,
            owned: false,
        })
    }

    /// Never waits; `false` while another process is switching.
    pub fn acquire(&mut self) -> bool {
        if !self.owned {
            let result = unsafe { WaitForSingleObject(self.mutex.0, 0) };
            // Abandoned: the previous owner was killed, so it is ours now.
            self.owned = result == WAIT_OBJECT_0 || result == WAIT_ABANDONED;
        }
        self.owned
    }

    pub fn release(&mut self) {
        if std::mem::take(&mut self.owned) {
            let _ = unsafe { ReleaseMutex(self.mutex.0) };
        }
    }
}

impl Drop for Switching {
    fn drop(&mut self) {
        self.release();
    }
}
