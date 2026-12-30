//! Small WMI helpers, and the few HP BIOS settings that are safe to flip.

use windows::core::{Interface, Result, BSTR, HSTRING, PCWSTR};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{
    CoCreateInstance, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, EOAC_NONE,
    RPC_C_AUTHN_LEVEL_PKT_PRIVACY, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Variant::{VariantToString, VariantToUInt32, VARIANT};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WBEM_INFINITE,
};

pub fn connect(namespace: &str) -> Result<IWbemServices> {
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let empty = BSTR::new();
        let services = locator.ConnectServer(
            &BSTR::from(namespace),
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
        Ok(services)
    }
}

pub fn all(services: &IWbemServices, query: &str) -> Result<Vec<IWbemClassObject>> {
    unsafe {
        let rows = services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(query),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )?;
        let mut found = Vec::new();
        loop {
            let mut row = [None];
            let mut count = 0;
            rows.Next(WBEM_INFINITE, &mut row, &mut count).ok()?;
            match row[0].take() {
                Some(row) => found.push(row),
                None => return Ok(found),
            }
        }
    }
}

pub fn first(services: &IWbemServices, query: &str) -> Result<IWbemClassObject> {
    all(services, query)?
        .into_iter()
        .next()
        .ok_or_else(|| E_FAIL.into())
}

pub fn get(object: &IWbemClassObject, name: &str) -> Result<VARIANT> {
    let mut value = VARIANT::default();
    unsafe { object.Get(&HSTRING::from(name), 0, &mut value, None, None)? };
    Ok(value)
}

pub fn text(value: &VARIANT) -> Result<String> {
    let mut buffer = [0u16; 512];
    unsafe { VariantToString(value, &mut buffer)? };
    let end = buffer.iter().position(|&unit| unit == 0).unwrap_or(0);
    Ok(String::from_utf16_lossy(&buffer[..end]))
}

/// Calls a method on the first instance of `class` and returns its output, if any.
pub fn call(
    services: &IWbemServices,
    class: &str,
    method: &str,
    arguments: &[(&str, VARIANT)],
) -> Result<Option<IWbemClassObject>> {
    let instance = first(services, &format!("SELECT * FROM {class}"))?;
    let path = BSTR::from(text(&get(&instance, "__PATH")?)?);
    unsafe {
        let mut definition = None;
        services.GetObject(
            &BSTR::from(class),
            WBEM_GENERIC_FLAG_TYPE(0),
            None,
            Some(&mut definition),
            None,
        )?;
        let definition = definition.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let mut signature = None;
        let mut unused = None;
        definition.GetMethod(&HSTRING::from(method), 0, &mut signature, &mut unused)?;
        let input = signature
            .ok_or_else(|| windows::core::Error::from(E_FAIL))?
            .SpawnInstance(0)?;
        for (name, value) in arguments {
            input
                .cast::<IWbemClassObject>()?
                .Put(&HSTRING::from(*name), 0, value, 0)?;
        }
        let mut output = None;
        services.ExecMethod(
            &path,
            &BSTR::from(method),
            WBEM_GENERIC_FLAG_TYPE(0),
            None,
            &input,
            Some(&mut output),
            None,
        )?;
        Ok(output)
    }
}

fn row_named<'a>(rows: &'a [IWbemClassObject], name: &str) -> Option<&'a IWbemClassObject> {
    rows.iter().find(|row| {
        get(row, "Name")
            .and_then(|n| text(&n))
            .is_ok_and(|n| n == name)
    })
}

/// HP BIOS switches this app may touch. Nothing else in the BIOS is reachable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiosSwitch {
    FanAlwaysOn,
    BatteryExtender,
}

/// The BIOS switches. `None` for one that cannot be read.
#[derive(Clone, Default, PartialEq)]
pub struct BiosSwitches {
    pub fan: Option<bool>,
    pub extender: Option<bool>,
    /// What the battery extender is doing, in the BIOS's words.
    pub extender_status: Option<String>,
}

impl BiosSwitches {
    /// Together, because HP's provider lists every BIOS setting for each query.
    pub fn read() -> Self {
        const STATUS: &str = "Adaptive Battery Extender Status";
        let (fan, extender) = (BiosSwitch::FanAlwaysOn, BiosSwitch::BatteryExtender);
        let query = format!(
            "SELECT * FROM HP_BIOSEnumeration WHERE Name='{}' OR Name='{}' OR Name='{STATUS}'",
            fan.name(),
            extender.name(),
        );
        let rows = connect(r"root\HP\InstrumentedBIOS")
            .and_then(|services| all(&services, &query))
            .unwrap_or_default();
        let value = |name| text(&get(row_named(&rows, name)?, "CurrentValue").ok()?).ok();
        // Another wording is not one that `write` could set.
        let on = |switch: BiosSwitch| match value(switch.name())?.as_str() {
            "Enable" => Some(true),
            "Disable" => Some(false),
            _ => None,
        };
        Self {
            fan: on(fan),
            extender: on(extender),
            extender_status: value(STATUS),
        }
    }
}

impl BiosSwitch {
    pub fn name(self) -> &'static str {
        match self {
            Self::FanAlwaysOn => "Fan Always On",
            Self::BatteryExtender => "Adaptive Battery Extender",
        }
    }

    pub fn write(self, on: bool) -> Result<()> {
        let services = connect(r"root\HP\InstrumentedBIOS")?;
        let value = if on { "Enable" } else { "Disable" };
        let string = |value: &str| VARIANT::from(BSTR::from(value));
        let output = call(
            &services,
            "HP_BIOSSettingInterface",
            "SetBIOSSetting",
            &[
                ("Name", string(self.name())),
                ("Value", string(value)),
                // No BIOS setup password.
                ("Password", string("<utf-16/>")),
            ],
        )?
        .ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let code = unsafe { VariantToUInt32(&get(&output, "Return")?)? };
        if code != 0 {
            return Err(windows::core::Error::new(
                E_FAIL,
                format!(
                    "BIOS returned code {code}. If a BIOS setup password is set, HorsePower cannot change this switch."
                ),
            ));
        }
        let actual = match self {
            Self::FanAlwaysOn => BiosSwitches::read().fan,
            Self::BatteryExtender => BiosSwitches::read().extender,
        };
        if actual != Some(on) {
            return Err(windows::core::Error::new(
                E_FAIL,
                format!("{} did not read back as asked.", self.name()),
            ));
        }
        Ok(())
    }
}
