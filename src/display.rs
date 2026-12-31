//! Internal panel brightness (WMI) and HDR (display configuration API).

use windows::core::Result;
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes,
    QueryDisplayConfig, DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
    DISPLAYCONFIG_DEVICE_INFO_TYPE, DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::{
    Foundation::{E_FAIL, WIN32_ERROR},
    Graphics::Gdi::DISPLAYCONFIG_COLOR_ENCODING,
    System::Variant::{VariantToUInt32, VARIANT},
};

#[path = "display_hdr.rs"]
mod hdr_state;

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

// The Windows SDK declares these packets in wingdi.h, but windows 0.62 omits them.
#[repr(C)]
struct AdvancedColorInfo2 {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    flags: u32,
    color_encoding: DISPLAYCONFIG_COLOR_ENCODING,
    bits_per_color_channel: u32,
    active_color_mode: i32,
}

#[repr(C)]
struct SetHdrState {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    flags: u32,
}

const GET_ADVANCED_COLOR_INFO_2: DISPLAYCONFIG_DEVICE_INFO_TYPE =
    DISPLAYCONFIG_DEVICE_INFO_TYPE(15);
const SET_HDR_STATE: DISPLAYCONFIG_DEVICE_INFO_TYPE = DISPLAYCONFIG_DEVICE_INFO_TYPE(16);

struct HdrPanel {
    target: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    enabled: bool,
    modern: bool,
}

fn request<T>(
    mut target: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    kind: DISPLAYCONFIG_DEVICE_INFO_TYPE,
) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    target.r#type = kind;
    target.size = std::mem::size_of::<T>() as u32;
    target
}

fn panel_hdr_state(target: DISPLAYCONFIG_DEVICE_INFO_HEADER) -> Option<HdrPanel> {
    let mut info = AdvancedColorInfo2 {
        header: request::<AdvancedColorInfo2>(target, GET_ADVANCED_COLOR_INFO_2),
        flags: 0,
        color_encoding: DISPLAYCONFIG_COLOR_ENCODING::default(),
        bits_per_color_channel: 0,
        active_color_mode: 0,
    };
    if unsafe { DisplayConfigGetDeviceInfo((&raw mut info).cast()) } == 0 {
        return hdr_state::modern_state(info.flags).map(|enabled| HdrPanel {
            target,
            enabled,
            modern: true,
        });
    }

    let mut info = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
        header: request::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>(
            target,
            DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
        ),
        ..Default::default()
    };
    if unsafe { DisplayConfigGetDeviceInfo((&raw mut info).cast()) } != 0 {
        return None;
    }
    hdr_state::legacy_state(unsafe { info.Anonymous.value }).map(|enabled| HdrPanel {
        target,
        enabled,
        modern: false,
    })
}

fn panel() -> Result<Option<HdrPanel>> {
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
            if !matches!(
                path.targetInfo.outputTechnology,
                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED
            ) {
                continue;
            }
            let target = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
                ..Default::default()
            };
            if let Some(panel) = panel_hdr_state(target) {
                return Ok(Some(panel));
            }
        }
    }
    Ok(None)
}

/// `Some(on)` when the panel supports HDR.
pub fn hdr() -> Option<bool> {
    panel().ok()?.map(|panel| panel.enabled)
}

pub fn set_hdr(on: bool) -> Result<()> {
    let panel = panel()?.ok_or(E_FAIL)?;
    let code = if panel.modern {
        let set = SetHdrState {
            header: request::<SetHdrState>(panel.target, SET_HDR_STATE),
            flags: u32::from(on),
        };
        unsafe { DisplayConfigSetDeviceInfo((&raw const set).cast()) }
    } else {
        let mut set = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE {
            header: request::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>(
                panel.target,
                DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
            ),
            ..Default::default()
        };
        set.Anonymous.value = u32::from(on);
        unsafe { DisplayConfigSetDeviceInfo((&raw const set).cast()) }
    };
    WIN32_ERROR(code as u32).ok()
}
