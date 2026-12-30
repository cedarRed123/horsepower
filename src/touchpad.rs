//! Edge-swipe gestures (brightness and volume) on Elan and Synaptics haptic pads.
//! Same driver requests as HP.TouchpadGestureCore.

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;

const fn control_code(function: u32) -> u32 {
    (40001 << 16) | (function << 2)
}
const GET: u32 = control_code(2067);
const SET: u32 = control_code(2068);

struct Device(HANDLE);

impl Drop for Device {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn open_path(path: PCWSTR) -> Result<Device> {
    unsafe {
        CreateFileW(
            path,
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .map(Device)
    }
}

fn open() -> Result<Device> {
    open_path(w!(r"\\.\ETDPTP")).or_else(|_| open_path(w!(r"\\.\SYNTP")))
}

pub fn gestures() -> Result<bool> {
    let device = open()?;
    let mut state = 0u8;
    let mut returned = 0;
    unsafe {
        DeviceIoControl(
            device.0,
            GET,
            None,
            0,
            Some((&mut state as *mut u8).cast()),
            1,
            Some(&mut returned),
            None,
        )?
    };
    Ok(state != 0)
}

pub fn set_gestures(on: bool) -> Result<()> {
    let device = open()?;
    let state = u8::from(on);
    let mut returned = 0;
    unsafe {
        DeviceIoControl(
            device.0,
            SET,
            Some((&state as *const u8).cast()),
            1,
            None,
            0,
            Some(&mut returned),
            None,
        )?;
    }
    if gestures()? != on {
        return Err(windows::Win32::Foundation::E_FAIL.into());
    }
    Ok(())
}
