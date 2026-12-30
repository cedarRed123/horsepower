//! What this PC is, read locally from WMI. Nothing is sent anywhere.

use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Wmi::{IWbemClassObject, IWbemServices};

use crate::wmi;

pub struct Section {
    pub title: &'static str,
    pub rows: Vec<(String, String)>,
}

fn field(row: &IWbemClassObject, name: &str) -> Option<String> {
    let value = wmi::text(&wmi::get(row, name).ok()?).ok()?;
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn rows(services: &IWbemServices, class: &str) -> Vec<IWbemClassObject> {
    wmi::all(services, &format!("SELECT * FROM {class}")).unwrap_or_default()
}

/// One labelled line per `(label, class, property)` that has a value.
fn lines(services: &IWbemServices, wanted: &[(&str, &str, &str)]) -> Vec<(String, String)> {
    wanted
        .iter()
        .filter_map(|&(label, class, property)| {
            let value = field(rows(services, class).first()?, property)?;
            Some((label.to_owned(), value))
        })
        .collect()
}

fn gigabytes(bytes: u64) -> String {
    format!("{} GB", bytes >> 30)
}

fn memory(services: &IWbemServices) -> Vec<(String, String)> {
    let mut total = 0;
    let mut modules = Vec::new();
    for (index, row) in rows(services, "Win32_PhysicalMemory").iter().enumerate() {
        let Some(bytes) = field(row, "Capacity").and_then(|c| c.parse::<u64>().ok()) else {
            continue;
        };
        total += bytes;
        let mut parts = vec![gigabytes(bytes)];
        parts.extend(field(row, "Manufacturer"));
        parts.extend(field(row, "Speed").map(|speed| format!("{speed} MHz")));
        let slot = field(row, "DeviceLocator").map(|slot| format!(" ({slot})"));
        let label = format!("Module {}{}", index + 1, slot.unwrap_or_default());
        modules.push((label, parts.join(" ")));
    }
    if total > 0 {
        modules.insert(0, ("Installed".to_owned(), gigabytes(total)));
    }
    modules
}

fn graphics(services: &IWbemServices) -> Vec<(String, String)> {
    let mut lines = Vec::new();
    for row in rows(services, "Win32_VideoController") {
        let Some(name) = field(&row, "Name") else {
            continue;
        };
        let mut parts = Vec::new();
        if let (Some(width), Some(height)) = (
            field(&row, "CurrentHorizontalResolution"),
            field(&row, "CurrentVerticalResolution"),
        ) {
            parts.push(format!("{width} x {height}"));
        }
        parts.extend(field(&row, "CurrentRefreshRate").map(|rate| format!("{rate} Hz")));
        parts.extend(field(&row, "DriverVersion").map(|version| format!("driver {version}")));
        lines.push((name, parts.join(", ")));
    }
    lines
}

fn audio(services: &IWbemServices) -> Vec<(String, String)> {
    let all = |query| wmi::all(services, query).unwrap_or_default();
    // Windows' code for a device that was turned off.
    let query =
        "SELECT * FROM Win32_PnPEntity WHERE PNPClass='MEDIA' AND ConfigManagerErrorCode=22";
    let disabled: Vec<_> = all(query)
        .iter()
        .filter_map(|row| field(row, "DeviceID"))
        .collect();
    all("SELECT * FROM Win32_PnPSignedDriver WHERE DeviceClass='MEDIA'")
        .iter()
        .filter_map(|row| {
            let version = field(row, "DriverVersion").unwrap_or_default();
            let off = field(row, "DeviceID").is_some_and(|id| disabled.contains(&id));
            let state = if off { "disabled" } else { "enabled" };
            Some((
                field(row, "DeviceName")?,
                format!("{state}, driver {version}"),
            ))
        })
        .collect()
}

fn hp_bios_preferences() -> Vec<(String, String)> {
    let Ok(services) = wmi::connect(r"root\HP\InstrumentedBIOS") else {
        return Vec::new();
    };
    let mut settings: Vec<_> = rows(&services, "HP_BIOSEnumeration")
        .iter()
        .filter_map(|row| {
            let name = field(row, "Name")?;
            let value = field(row, "CurrentValue")?;
            Some((name, value))
        })
        .collect();
    settings.sort_unstable();
    settings.dedup();
    settings
}

/// COM may already be STA on the window thread. That is still usable for WMI.
fn com_ready() -> bool {
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    hr.is_ok() || hr == RPC_E_CHANGED_MODE
}

/// The firmware version Windows reports, if WMI answers.
pub fn bios_version() -> Option<String> {
    if !com_ready() {
        return None;
    }
    let services = wmi::connect(r"root\cimv2").ok()?;
    field(rows(&services, "Win32_BIOS").first()?, "SMBIOSBIOSVersion")
}

/// Slow (a second or two), so call it off the window's thread.
pub fn read() -> Vec<Section> {
    if !com_ready() {
        return Vec::new();
    }
    let Ok(services) = wmi::connect(r"root\cimv2") else {
        return Vec::new();
    };
    let computer = lines(
        &services,
        &[
            ("Model", "Win32_ComputerSystem", "Model"),
            ("Product number", "Win32_ComputerSystem", "SystemSKUNumber"),
            ("Serial number", "Win32_BIOS", "SerialNumber"),
            ("BIOS version", "Win32_BIOS", "SMBIOSBIOSVersion"),
            ("System board", "Win32_BaseBoard", "Product"),
            ("Board version", "Win32_BaseBoard", "Version"),
            ("Processor", "Win32_Processor", "Name"),
            ("Windows", "Win32_OperatingSystem", "Caption"),
            ("Windows version", "Win32_OperatingSystem", "Version"),
        ],
    );
    [
        ("This PC", computer),
        ("Memory", memory(&services)),
        ("Graphics", graphics(&services)),
        ("Audio devices", audio(&services)),
        ("HP BIOS settings (read-only)", hp_bios_preferences()),
    ]
    .into_iter()
    .filter(|(_, rows)| !rows.is_empty())
    .map(|(title, rows)| Section { title, rows })
    .collect()
}
