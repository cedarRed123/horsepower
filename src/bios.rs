//! HP BIOS performance profile over `root\wmi`, plus the matching Windows power mode.
//! Protocol as implemented by myHP's HP.SystemControl assemblies. Needs administrator.

use windows::core::{w, Result, BSTR, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::{E_ACCESSDENIED, E_FAIL};
use windows::Win32::System::Com::{
    CoCreateInstance, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, EOAC_NONE,
    RPC_C_AUTHN_LEVEL_PKT_PRIVACY, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Variant::{
    InitVariantFromBuffer, VariantToBuffer, VariantToString, VariantToUInt32, VARIANT,
};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WBEM_INFINITE,
};

use crate::modes::{self, Overlay, BEST_EFFICIENCY, BEST_PERFORMANCE};

const READ: u32 = 1;
const WRITE: u32 = 2;
const PLATFORM_DATA: u32 = 0x0D;
const THERMAL_MODE: u32 = 0x4C;
#[allow(dead_code)] // used by the app, not the command line tool
const BATTERY: u32 = 0x07;

/// What the BIOS reports about the battery (read-only).
#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Battery {
    pub design_capacity: u16,
    pub full_capacity: u16,
    pub cycles: u16,
    pub celsius: u16,
    pub millivolts: u16,
    pub serial: String,
}

impl Battery {
    #[allow(dead_code)]
    fn parse(data: &[u8]) -> Option<Self> {
        let word = |at: usize| Some(u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?]));
        let serial = data.get(0x1C..0x2C)?;
        let celsius = word(0x0A)?;
        Some(Self {
            design_capacity: word(0x00)?,
            full_capacity: word(0x02)?,
            cycles: word(0x08)?,
            // myHP discards readings above 200 as bogus.
            celsius: (celsius <= 200).then_some(celsius)?,
            millivolts: word(0x0C)?,
            serial: serial
                .iter()
                .take_while(|&&byte| byte != 0)
                .filter(|byte| byte.is_ascii_graphic())
                .map(|&byte| char::from(byte))
                .collect(),
        })
    }
}

windows::core::link!("powrprof.dll" "system" fn PowerGetUserConfiguredACPowerMode(mode: *mut GUID) -> u32);
windows::core::link!("powrprof.dll" "system" fn PowerGetUserConfiguredDCPowerMode(mode: *mut GUID) -> u32);
windows::core::link!("powrprof.dll" "system" fn PowerSetUserConfiguredACPowerMode(mode: *const GUID) -> u32);
windows::core::link!("powrprof.dll" "system" fn PowerSetUserConfiguredDCPowerMode(mode: *const GUID) -> u32);

pub struct Bios {
    services: IWbemServices,
    instance: BSTR,
}

impl Bios {
    pub fn connect() -> std::result::Result<Self, String> {
        Self::open().map_err(|err| {
            // WBEM_E_ACCESS_DENIED is what a non-elevated query returns.
            if err.code() == E_ACCESSDENIED || err.code().0 as u32 == 0x8004_1003 {
                "Access denied. Run this from an administrator terminal.".to_owned()
            } else {
                format!("Could not reach the HP BIOS WMI interface: {err}")
            }
        })
    }

    fn open() -> Result<Self> {
        unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let empty = BSTR::new();
            let services = locator.ConnectServer(
                &BSTR::from(r"root\wmi"),
                &empty,
                &empty,
                &empty,
                0,
                &empty,
                None,
            )?;
            // 10 = RPC_C_AUTHN_WINNT, 0 = RPC_C_AUTHZ_NONE
            CoSetProxyBlanket(
                &services,
                10,
                0,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_PKT_PRIVACY,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )?;
            let rows = services.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from("SELECT * FROM hpqBIntM"),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )?;
            let mut row = [None];
            let mut count = 0;
            rows.Next(WBEM_INFINITE, &mut row, &mut count).ok()?;
            let row = row[0]
                .take()
                .ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            let mut path = VARIANT::default();
            row.Get(w!("__PATH"), 0, &mut path, None, None)?;
            Ok(Self {
                instance: string(&path)?,
                services,
            })
        }
    }

    fn class(&self, name: &str) -> Result<IWbemClassObject> {
        let mut object = None;
        unsafe {
            self.services.GetObject(
                &BSTR::from(name),
                WBEM_GENERIC_FLAG_TYPE(0),
                None,
                Some(&mut object),
                None,
            )?
        };
        object.ok_or_else(|| E_FAIL.into())
    }

    /// Runs one BIOS command and returns `output` bytes.
    fn call(&self, command: u32, kind: u32, input: &[u8], output: usize) -> Result<Vec<u8>> {
        let method = format!("hpqBIOSInt{output}");
        unsafe {
            let data = self.class("hpqBDataIn")?.SpawnInstance(0)?;
            put(&data, "Sign", &bytes(b"SECU")?)?;
            put(&data, "Command", &VARIANT::from(command as i32))?;
            put(&data, "CommandType", &VARIANT::from(kind as i32))?;
            put(&data, "Size", &VARIANT::from(input.len() as i32))?;
            put(&data, "hpqBData", &bytes(input)?)?;

            let mut signature = None;
            let mut unused = None;
            self.class("hpqBIntM")?.GetMethod(
                &HSTRING::from(method.as_str()),
                0,
                &mut signature,
                &mut unused,
            )?;
            let signature = signature.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            let arguments = signature.SpawnInstance(0)?;
            let data: windows::core::IUnknown = windows::core::Interface::cast(&data)?;
            put(&arguments, "InData", &VARIANT::from(data))?;

            let mut reply = None;
            self.services.ExecMethod(
                &self.instance,
                &BSTR::from(method.as_str()),
                WBEM_GENERIC_FLAG_TYPE(0),
                None,
                &arguments,
                Some(&mut reply),
                None,
            )?;
            let reply = reply.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            let out = get(&reply, "OutData")?;
            let out: IWbemClassObject =
                windows::core::Interface::cast(&windows::core::IUnknown::try_from(&out)?)?;
            let code = VariantToUInt32(&get(&out, "rwReturnCode")?)?;
            if code != 0 {
                return Err(windows::core::Error::new(
                    E_FAIL,
                    format!("BIOS returned code {code}"),
                ));
            }
            let mut buffer = vec![0u8; output];
            if output > 0 {
                VariantToBuffer(
                    &get(&out, "Data")?,
                    buffer.as_mut_ptr().cast(),
                    output as u32,
                )?;
            }
            Ok(buffer)
        }
    }

    pub fn support_flags(&self) -> Result<u8> {
        Ok(self.call(READ, PLATFORM_DATA, &[], 128)?[6])
    }

    pub fn mode(&self) -> Result<u8> {
        Ok(self.call(READ, THERMAL_MODE, &[], 4)?[0])
    }

    /// The first battery, or `None` when the BIOS gives nothing usable.
    #[allow(dead_code)]
    pub fn battery(&self) -> Option<Battery> {
        Battery::parse(&self.call(READ, BATTERY, &[0], 128).ok()?)
    }

    fn set_mode(&self, mode: u8) -> Result<()> {
        self.call(WRITE, THERMAL_MODE, &[mode, 0, 0, 0], 0)?;
        Ok(())
    }

    /// Switches profile the way myHP does: check support, write the BIOS,
    /// set the matching Windows power mode, read the BIOS back.
    pub fn apply(&self, mode: u8) -> std::result::Result<(), String> {
        let read = |err| format!("Could not read the BIOS profile: {err}");
        if !modes::supported(self.support_flags().map_err(read)?).contains(&mode) {
            return Err(format!(
                "{} is not supported by this PC.",
                modes::name(mode)
            ));
        }
        self.set_mode(mode)
            .map_err(|err| format!("BIOS rejected the change: {err}"))?;
        set_power_mode(Overlay::for_mode(mode))
            .map_err(|err| format!("BIOS changed, but the Windows power mode did not: {err}"))?;
        let actual = self.mode().map_err(read)?;
        if actual != mode {
            return Err(format!(
                "BIOS reads back {} after the change.",
                modes::name(actual)
            ));
        }
        Ok(())
    }
}

fn bytes(value: &[u8]) -> Result<VARIANT> {
    unsafe { InitVariantFromBuffer(value.as_ptr().cast(), value.len() as u32) }
}

fn put(object: &IWbemClassObject, name: &str, value: &VARIANT) -> Result<()> {
    unsafe { object.Put(&HSTRING::from(name), 0, value, 0) }
}

fn get(object: &IWbemClassObject, name: &str) -> Result<VARIANT> {
    let mut value = VARIANT::default();
    unsafe { object.Get(&HSTRING::from(name), 0, &mut value, None, None)? };
    Ok(value)
}

fn on_ac() -> Result<bool> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status)? };
    Ok(status.ACLineStatus == 1)
}

fn check(code: u32) -> Result<()> {
    windows::Win32::Foundation::WIN32_ERROR(code).ok()
}

/// The Windows power mode for the current power source.
pub fn power_mode() -> Result<(bool, Overlay)> {
    let ac = on_ac()?;
    let mut guid = GUID::zeroed();
    check(unsafe {
        if ac {
            PowerGetUserConfiguredACPowerMode(&mut guid)
        } else {
            PowerGetUserConfiguredDCPowerMode(&mut guid)
        }
    })?;
    let overlay = match guid.to_u128() {
        BEST_PERFORMANCE => Overlay::BestPerformance,
        BEST_EFFICIENCY => Overlay::BestEfficiency,
        0 => Overlay::Balanced,
        other => Overlay::Other(other),
    };
    Ok((ac, overlay))
}

pub fn set_power_mode(overlay: Overlay) -> Result<()> {
    let guid = GUID::from_u128(overlay.guid());
    check(unsafe {
        if on_ac()? {
            PowerSetUserConfiguredACPowerMode(&guid)
        } else {
            PowerSetUserConfiguredDCPowerMode(&guid)
        }
    })
}

fn string(value: &VARIANT) -> Result<BSTR> {
    let mut buffer = [0u16; 512];
    unsafe { VariantToString(value, &mut buffer)? };
    let end = buffer.iter().position(|&unit| unit == 0).unwrap_or(0);
    Ok(BSTR::from(String::from_utf16_lossy(&buffer[..end])))
}
