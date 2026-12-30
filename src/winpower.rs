//! Windows power plans (the classic Control Panel list).

use windows::core::{w, Result, GUID, PWSTR};
use windows::Win32::Foundation::{LocalFree, ERROR_NO_MORE_ITEMS, HLOCAL};
use windows::Win32::System::Power::{
    PowerEnumerate, PowerGetActiveScheme, PowerReadFriendlyName, PowerSetActiveScheme,
    ACCESS_SCHEME,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
};

const ULTIMATE_TEMPLATE: u128 = 0xe9a42b02_d5df_448d_aa00_03f14749eb61;
const HIDDEN: [&str; 3] = ["Ultimate Performance", "High performance", "Power saver"];

pub fn active() -> Result<u128> {
    let mut guid = std::ptr::null_mut();
    unsafe {
        PowerGetActiveScheme(None, &mut guid).ok()?;
        let value = (*guid).to_u128();
        LocalFree(Some(HLOCAL(guid.cast())));
        Ok(value)
    }
}

fn name(guid: &GUID) -> Result<String> {
    let mut buffer = [0u16; 256];
    let mut size = std::mem::size_of_val(&buffer) as u32;
    unsafe {
        PowerReadFriendlyName(
            None,
            Some(guid),
            None,
            None,
            Some(buffer.as_mut_ptr().cast()),
            &mut size,
        )
        .ok()?
    };
    let end = buffer.iter().position(|&unit| unit == 0).unwrap_or(0);
    Ok(String::from_utf16_lossy(&buffer[..end]))
}

/// The plans Windows lists, plus the built-in performance and saver plans it
/// hides. On Modern Standby PCs a plan such as Ultimate Performance drops out
/// of the Windows list as soon as something else becomes active.
pub fn plans() -> Result<Vec<(u128, String)>> {
    let mut plans = Vec::new();
    for index in 0.. {
        let mut guid = GUID::zeroed();
        let mut size = std::mem::size_of::<GUID>() as u32;
        let code = unsafe {
            PowerEnumerate(
                None,
                None,
                None,
                ACCESS_SCHEME,
                index,
                Some((&mut guid as *mut GUID).cast()),
                &mut size,
            )
        };
        if code == ERROR_NO_MORE_ITEMS {
            break;
        }
        code.ok()?;
        plans.push((guid.to_u128(), name(&guid)?));
    }
    let mut stored: Vec<u128> = stored().unwrap_or_default();
    // A user's copy of a plan goes before the built-in template it came from.
    stored.sort_by_key(|&plan| plan == ULTIMATE_TEMPLATE);
    for plan in stored {
        let Ok(title) = name(&GUID::from_u128(plan)) else {
            continue;
        };
        let hidden = HIDDEN.contains(&title.as_str());
        if hidden && !plans.iter().any(|(_, listed)| *listed == title) {
            plans.push((plan, title));
        }
    }
    Ok(plans)
}

/// Every scheme Windows has stored, listed or not.
fn stored() -> Result<Vec<u128>> {
    let mut key = HKEY::default();
    unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            w!(r"SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes"),
            None,
            KEY_READ,
            &mut key,
        )
        .ok()?
    };
    let mut plans = Vec::new();
    for index in 0.. {
        let mut buffer = [0u16; 64];
        let mut length = buffer.len() as u32;
        let code = unsafe {
            RegEnumKeyExW(
                key,
                index,
                Some(PWSTR(buffer.as_mut_ptr())),
                &mut length,
                None,
                None,
                None,
                None,
            )
        };
        if code.ok().is_err() {
            break;
        }
        let text = String::from_utf16_lossy(&buffer[..length as usize]).replace('-', "");
        plans.extend(u128::from_str_radix(&text, 16).ok());
    }
    unsafe { RegCloseKey(key).ok()? };
    Ok(plans)
}

pub fn set(plan: u128) -> Result<()> {
    if !stored()?.contains(&plan) {
        return Err(windows::core::Error::new(
            windows::Win32::Foundation::E_FAIL,
            "That power plan is not stored on this PC.",
        ));
    }
    unsafe { PowerSetActiveScheme(None, Some(&GUID::from_u128(plan))).ok() }
}
