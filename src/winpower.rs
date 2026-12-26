//! Windows power plans (the classic Control Panel list).

use windows::core::{Result, GUID};
use windows::Win32::Foundation::{LocalFree, ERROR_NO_MORE_ITEMS, HLOCAL};
use windows::Win32::System::Power::{
    PowerEnumerate, PowerGetActiveScheme, PowerReadFriendlyName, PowerSetActiveScheme,
    ACCESS_SCHEME,
};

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
    Ok(plans)
}

pub fn set(plan: u128) -> Result<()> {
    unsafe { PowerSetActiveScheme(None, Some(&GUID::from_u128(plan))).ok() }
}
