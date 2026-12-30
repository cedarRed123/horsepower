//! What a taskbar pin of the window starts. Without this it would be the exe, which
//! asks for administrator rights every time; the task that HorsePowerSetup.exe registers
//! does not.

use windows::core::Result;
use windows::Win32::Foundation::{HWND, PROPERTYKEY};
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand,
    PKEY_AppUserModel_RelaunchDisplayNameResource, PKEY_AppUserModel_RelaunchIconResource,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantChangeType, PROPVARIANT, PROPVAR_CHANGE_FLAGS,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};

use crate::environment::windows_folder;

/// Call before the window is first shown, where HorsePower is installed.
pub fn identify(window: HWND) -> Result<()> {
    let Some(system) = windows_folder().map(|windows| windows.join("System32")) else {
        return Ok(());
    };
    let exe = std::env::current_exe().unwrap_or_default();
    // Like the Start menu shortcut: conhost keeps a console window from flashing.
    let command = format!(
        "{} --headless {} /run /tn HorsePower",
        system.join("conhost.exe").display(),
        system.join("schtasks.exe").display()
    );
    let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(window)? };
    let set = |key: &PROPERTYKEY, text: &str| -> Result<()> {
        let mut value = PROPVARIANT::default();
        let text = PROPVARIANT::from(text);
        unsafe {
            PropVariantChangeType(&mut value, &text, PROPVAR_CHANGE_FLAGS(0), VT_LPWSTR)?;
            store.SetValue(key, &value)
        }
    };
    set(&PKEY_AppUserModel_RelaunchCommand, &command)?;
    set(&PKEY_AppUserModel_RelaunchDisplayNameResource, "HorsePower")?;
    let icon = format!("{},0", exe.display());
    set(&PKEY_AppUserModel_RelaunchIconResource, &icon)?;
    // Last: Windows reads the others when this one is set.
    set(&PKEY_AppUserModel_ID, "HorsePower")
}
