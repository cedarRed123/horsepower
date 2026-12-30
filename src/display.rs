//! Internal panel brightness (WMI) and HDR (display configuration API).

use windows::core::Result;
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes,
    QueryDisplayConfig, DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
    DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE, DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::System::Variant::{VariantToUInt32, VARIANT};

use crate::wmi;

pub fn brightness() -> Result<u8> {
    let services = wmi::connect(r"root\wmi")?;
    let row = wmi::first(&services, "SELECT * FROM WmiMonitorBrightness")?;
    let value = unsafe { VariantToUInt32(&wmi::get(&row, "CurrentBrightness")?)? };
    Ok(value.min(100) as u8)
}

fn write_brightness(percent: u8) -> Result<()> {
    let services = wmi::connect(r"root\wmi")?;
    wmi::call(
        &services,
        "WmiMonitorBrightnessMethods",
        "WmiSetBrightness",
        &[
            // 0: change now, like the Windows brightness slider.
            ("Timeout", VARIANT::from(0i32)),
            ("Brightness", VARIANT::from(percent.min(100))),
        ],
    )?;
    Ok(())
}

/// Instant brightness, for dragging the slider.
pub fn set_brightness_now(percent: u8) -> Result<()> {
    write_brightness(percent)
}

pub fn set_brightness(percent: u8) -> Result<()> {
    let percent = percent.min(100);
    write_brightness(percent)?;
    let actual = brightness()?;
    if actual.abs_diff(percent) > 1 {
        return Err(windows::Win32::Foundation::E_FAIL.into());
    }
    Ok(())
}

/// The built-in panel's HDR support, if it has a path at all.
fn panel() -> Result<Option<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>> {
    let (mut paths, mut modes) = (0, 0);
    unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes).ok()?;
        let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut paths,
            path.as_mut_ptr(),
            &mut modes,
            mode.as_mut_ptr(),
            None,
        )
        .ok()?;
        for path in path.iter().take(paths as usize) {
            if path.targetInfo.outputTechnology != DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL {
                continue;
            }
            let mut info = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
            info.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO;
            info.header.size = std::mem::size_of_val(&info) as u32;
            info.header.adapterId = path.targetInfo.adapterId;
            info.header.id = path.targetInfo.id;
            if DisplayConfigGetDeviceInfo(&mut info.header) == 0 {
                return Ok(Some(info));
            }
        }
    }
    Ok(None)
}

/// `Some(on)` when the panel supports HDR.
pub fn hdr() -> Option<bool> {
    let info = panel().ok()??;
    let bits = unsafe { info.Anonymous.value };
    (bits & 1 != 0).then_some(bits & 2 != 0)
}

#[allow(clippy::field_reassign_with_default)] // the header is copied from the query
pub fn set_hdr(on: bool) -> Result<()> {
    let Some(info) = panel()? else {
        return Err(windows::Win32::Foundation::E_FAIL.into());
    };
    let mut set = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE::default();
    set.header = info.header;
    set.header.r#type = DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE;
    set.header.size = std::mem::size_of_val(&set) as u32;
    set.Anonymous.value = u32::from(on);
    let code = unsafe { DisplayConfigSetDeviceInfo(&set.header) };
    windows::Win32::Foundation::WIN32_ERROR(code as u32).ok()
}
