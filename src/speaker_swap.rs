//! Realtek's internal speaker channel-swap property, as used by myHP.
use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW,
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;

const RENDER: GUID = GUID::from_u128(0x65e8773d_8f56_11d0_a3b9_00a0c9223196);
const SWAP_SET: GUID = GUID::from_u128(0x4fe4c73a_0e7a_4e77_9088_65c5c87a781f);
const IOCTL_KS_PROPERTY: u32 = 0x002f0003;

#[repr(C)]
struct Property {
    set: GUID,
    id: u32,
    flags: u32,
}

struct Speaker(HANDLE);

impl Drop for Speaker {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn open(access: u32) -> Result<Speaker, String> {
    let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
    for _ in 0..3 {
        let mut length = 0;
        let status = unsafe {
            CM_Get_Device_Interface_List_SizeW(&mut length, &RENDER, PCWSTR::null(), flags)
        };
        if status != CR_SUCCESS {
            return Err(format!(
                "Could not enumerate audio interfaces ({status:?})."
            ));
        }
        let mut paths = vec![0; length as usize];
        let status =
            unsafe { CM_Get_Device_Interface_ListW(&RENDER, PCWSTR::null(), &mut paths, flags) };
        if status == CR_BUFFER_SMALL {
            continue;
        }
        if status != CR_SUCCESS {
            return Err(format!(
                "Could not enumerate audio interfaces ({status:?})."
            ));
        }
        let mut candidates = paths.split_inclusive(|&unit| unit == 0).filter(|path| {
            let name = String::from_utf16_lossy(&path[..path.len() - 1]).to_ascii_lowercase();
            name.starts_with(r"\\?\intelaudio#func_01&ven_10ec&")
                && name.contains("&subsys_103c")
                && name.ends_with(r"\rearlineoutwavesst")
        });
        let path = candidates
            .next()
            .ok_or("No supported internal Realtek speaker.")?;
        if candidates.any(|candidate| {
            !String::from_utf16_lossy(candidate)
                .eq_ignore_ascii_case(&String::from_utf16_lossy(path))
        }) {
            return Err("Multiple matching Realtek speaker interfaces.".into());
        }
        return unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        }
        .map(Speaker)
        .map_err(|err| format!("Could not open the Realtek speaker: {err}"));
    }
    Err("Audio interfaces changed during discovery.".into())
}

impl Speaker {
    fn property(&self, flags: u32, value: &mut u32) -> windows::core::Result<u32> {
        let request = Property {
            set: SWAP_SET,
            id: 0x24,
            flags,
        };
        let mut returned = 0;
        unsafe {
            DeviceIoControl(
                self.0,
                IOCTL_KS_PROPERTY,
                Some((&request as *const Property).cast()),
                std::mem::size_of::<Property>() as u32,
                Some((value as *mut u32).cast()),
                std::mem::size_of::<u32>() as u32,
                Some(&mut returned),
                None,
            )
        }?;
        Ok(returned)
    }

    fn read(&self) -> Result<bool, String> {
        let mut value = 0;
        let length = self
            .property(1, &mut value)
            .map_err(|err| format!("Could not read Speaker Swap: {err}"))?;
        match (length, value) {
            (4, 0) => Ok(false),
            (4, 1) => Ok(true),
            _ => Err("The Realtek speaker returned an unexpected Speaker Swap value.".into()),
        }
    }
}

pub fn read() -> Result<bool, String> {
    open(GENERIC_READ.0)?.read()
}

pub fn set(enabled: bool) -> Result<(), String> {
    let speaker = open((GENERIC_READ | GENERIC_WRITE).0)?;
    if speaker.read()? == enabled {
        return Ok(());
    }
    let write = speaker.property(2, &mut u32::from(enabled));

    // This Realtek driver can apply the SET and still report ERROR_INVALID_PARAMETER.
    match speaker.read() {
        Ok(actual) if actual == enabled => Ok(()),
        Err(err) => Err(err),
        Ok(_) => Err(match write {
            Ok(_) => "Speaker Swap did not change.".into(),
            Err(err) => format!("Could not change Speaker Swap: {err}"),
        }),
    }
}
