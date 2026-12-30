use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;
use windows::core::BOOL;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{HANDLE, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};

use crate::widgets::{icon, Rows};

pub const BRIGHTNESS_ICONS: (&str, &str) = (icon::DIM, icon::BRIGHT);

#[derive(Clone, Copy)]
enum Setting {
    Brightness,
    Contrast,
}

impl Setting {
    fn flag(self) -> u32 {
        match self {
            Self::Brightness => MC_CAPS_BRIGHTNESS,
            Self::Contrast => MC_CAPS_CONTRAST,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Brightness => "Brightness",
            Self::Contrast => "Contrast",
        }
    }

    fn read(self, monitor: HANDLE) -> Option<Level> {
        let (mut min, mut value, mut max) = (0, 0, 0);
        let result = unsafe {
            match self {
                Self::Brightness => GetMonitorBrightness(monitor, &mut min, &mut value, &mut max),
                Self::Contrast => GetMonitorContrast(monitor, &mut min, &mut value, &mut max),
            }
        };
        (result != 0 && min < max && (min..=max).contains(&value)).then_some(Level {
            min,
            value,
            max,
        })
    }

    fn write(self, monitor: HANDLE, value: u32) -> windows::core::Result<()> {
        let result = unsafe {
            match self {
                Self::Brightness => SetMonitorBrightness(monitor, value),
                Self::Contrast => SetMonitorContrast(monitor, value),
            }
        };
        if result == 0 {
            Err(windows::core::Error::from_thread())
        } else {
            Ok(())
        }
    }
}

struct Level {
    min: u32,
    value: u32,
    max: u32,
}

impl Level {
    fn percent(&self) -> u8 {
        let span = u64::from(self.max - self.min);
        ((u64::from(self.value - self.min) * 100 + span / 2) / span) as u8
    }

    fn value_at(&self, percent: u8) -> u32 {
        self.min
            + ((u64::from(self.max - self.min) * u64::from(percent.min(100)) + 50) / 100) as u32
    }
}

struct Physical(Vec<PHYSICAL_MONITOR>);

impl Physical {
    fn one(monitor: HMONITOR) -> Option<Self> {
        let mut count = 0;
        unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count) }.ok()?;
        if count != 1 {
            return None;
        }
        let mut physical = Self(vec![PHYSICAL_MONITOR::default()]);
        unsafe { GetPhysicalMonitorsFromHMONITOR(monitor, &mut physical.0) }.ok()?;
        Some(physical)
    }
}

impl Drop for Physical {
    fn drop(&mut self) {
        for monitor in &self.0 {
            let handle = monitor.hPhysicalMonitor;
            if !handle.is_invalid() {
                let _ = unsafe { DestroyPhysicalMonitor(handle) };
            }
        }
    }
}

struct Target {
    source: String,
    id: String,
    name: String,
}

fn wide(value: &[u16]) -> String {
    let end = value.iter().position(|&c| c == 0).unwrap_or(value.len());
    String::from_utf16_lossy(&value[..end])
}

#[allow(clippy::field_reassign_with_default)]
fn targets() -> windows::core::Result<Vec<Target>> {
    let (mut paths, mut modes) = (0, 0);
    unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) }.ok()?;
    let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
    let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
    unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut paths,
            path.as_mut_ptr(),
            &mut modes,
            mode.as_mut_ptr(),
            None,
        )
    }
    .ok()?;
    path.truncate(paths as usize);
    let mut displays = Vec::new();
    for active in &path {
        let source = active.sourceInfo;
        let target = active.targetInfo;
        if !matches!(
            target.outputTechnology,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HD15
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DVI
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EXTERNAL
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_USB_TUNNEL
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EXTERNAL
                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_WIRED
        ) {
            continue;
        }
        // A cloned source cannot identify which physical display owns its settings.
        if path
            .iter()
            .filter(|p| p.sourceInfo.adapterId == source.adapterId && p.sourceInfo.id == source.id)
            .count()
            != 1
        {
            continue;
        }
        let mut from = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
        from.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        from.header.size = std::mem::size_of_val(&from) as u32;
        from.header.adapterId = source.adapterId;
        from.header.id = source.id;
        let mut to = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
        to.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
        to.header.size = std::mem::size_of_val(&to) as u32;
        to.header.adapterId = target.adapterId;
        to.header.id = target.id;
        if unsafe { DisplayConfigGetDeviceInfo(&mut from.header) } != 0
            || unsafe { DisplayConfigGetDeviceInfo(&mut to.header) } != 0
        {
            continue;
        }
        let id = wide(&to.monitorDevicePath);
        if !id.is_empty() {
            displays.push(Target {
                source: wide(&from.viewGdiDeviceName),
                id,
                name: wide(&to.monitorFriendlyDeviceName),
            });
        }
    }
    Ok(displays)
}

unsafe extern "system" fn enum_monitor(
    monitor: HMONITOR,
    _: HDC,
    _: *mut RECT,
    data: LPARAM,
) -> BOOL {
    // EnumDisplayMonitors invokes this synchronously, with a live vector.
    unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) }.push(monitor);
    BOOL(1)
}

fn monitor_handles() -> Vec<HMONITOR> {
    let mut monitors = Vec::<HMONITOR>::new();
    let completed = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(enum_monitor),
            LPARAM(&mut monitors as *mut _ as isize),
        )
    };
    if !completed.as_bool() {
        monitors.clear();
    }
    monitors
}

fn visit(id: Option<&str>, mut inspect: impl FnMut(&Target, &PHYSICAL_MONITOR, u32)) {
    let Ok(targets) = targets() else { return };
    for monitor in monitor_handles() {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of_val(&info) as u32;
        if !unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) }.as_bool() {
            continue;
        }
        let source = wide(&info.szDevice);
        let Some(target) = targets.iter().find(|target| target.source == source) else {
            continue;
        };
        if id.is_some_and(|id| target.id != id) {
            continue;
        }
        if targets
            .iter()
            .filter(|candidate| candidate.id == target.id)
            .count()
            != 1
        {
            continue;
        }
        let Some(physical) = Physical::one(monitor) else {
            continue;
        };
        let physical_monitor = &physical.0[0];
        let (mut caps, mut temperatures) = (0, 0);
        if unsafe {
            GetMonitorCapabilities(
                physical_monitor.hPhysicalMonitor,
                &mut caps,
                &mut temperatures,
            )
        } != 0
        {
            inspect(target, physical_monitor, caps);
        }
    }
}

struct Monitor {
    id: String,
    name: String,
    brightness: Option<u8>,
    contrast: Option<u8>,
}

fn read() -> Vec<Monitor> {
    let mut monitors = Vec::new();
    visit(None, |target, monitor, caps| {
        let read = |setting: Setting| {
            (caps & setting.flag() != 0)
                .then(|| {
                    setting
                        .read(monitor.hPhysicalMonitor)
                        .map(|level| level.percent())
                })
                .flatten()
        };
        let brightness = read(Setting::Brightness);
        let contrast = read(Setting::Contrast);
        if brightness.is_some() || contrast.is_some() {
            let name = if target.name.is_empty() {
                let description = monitor.szPhysicalMonitorDescription;
                wide(&description)
            } else {
                target.name.clone()
            };
            monitors.push(Monitor {
                id: target.id.clone(),
                name,
                brightness,
                contrast,
            });
        }
    });
    monitors
}

fn set(id: &str, setting: Setting, percent: u8) -> Result<(), String> {
    let mut result = Err(format!(
        "{} is unavailable for this monitor.",
        setting.label()
    ));
    visit(Some(id), |_, monitor, caps| {
        if caps & setting.flag() == 0 {
            return;
        }
        let handle = monitor.hPhysicalMonitor;
        let Some(level) = setting.read(handle) else {
            return;
        };
        let value = level.value_at(percent);
        result = (|| {
            if value == level.value {
                return Ok(());
            }
            setting
                .write(handle, value)
                .map_err(|err| format!("Could not set {}: {err}", setting.label()))?;
            Ok(())
        })();
    });
    result
}

enum Request {
    Read,
    Set(String, Setting, u8),
}

type Update = (Vec<Monitor>, Option<String>);

pub struct Controls {
    requests: Sender<Request>,
    updates: Receiver<Update>,
    monitors: Vec<Monitor>,
    last: Option<Instant>,
    pending: usize,
}

impl Controls {
    pub fn new(window: egui::Context) -> Self {
        let (requests, queued) = channel();
        let (sender, updates) = channel();
        std::thread::spawn(move || {
            while let Ok(request) = queued.recv() {
                let mut request = request;
                while let Ok(more) = queued.try_recv() {
                    request = more;
                }
                let live = matches!(request, Request::Set(..));
                let error = match request {
                    Request::Read => None,
                    Request::Set(id, setting, percent) => set(&id, setting, percent).err(),
                };
                if live {
                    if sender.send((Vec::new(), error)).is_err() {
                        break;
                    }
                } else if sender.send((read(), error)).is_err() {
                    break;
                }
                window.request_repaint();
            }
        });
        Self {
            requests,
            updates,
            monitors: Vec::new(),
            last: None,
            pending: 0,
        }
    }

    /// Before `show`. Reads the monitors again now and then.
    pub fn update(&mut self, ui: &egui::Ui, error: &mut Option<String>) {
        let moving_slider = ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
        if !moving_slider {
            while let Ok((monitors, failure)) = self.updates.try_recv() {
                self.pending -= 1;
                if self.pending == 0 && !monitors.is_empty() {
                    self.monitors = monitors;
                }
                if failure.is_some() {
                    *error = failure;
                }
            }
        }
        if self.pending == 0
            && !moving_slider
            && self
                .last
                .is_none_or(|last| last.elapsed() >= Duration::from_secs(10))
        {
            self.pending += usize::from(self.requests.send(Request::Read).is_ok());
            self.last = Some(Instant::now());
        }
    }

    pub fn show(&mut self, rows: &mut Rows) {
        for monitor in &mut self.monitors {
            rows.section(if monitor.name.is_empty() {
                "External monitor"
            } else {
                &monitor.name
            });
            for (setting, icons, value) in [
                (
                    Setting::Brightness,
                    BRIGHTNESS_ICONS,
                    &mut monitor.brightness,
                ),
                (
                    Setting::Contrast,
                    (icon::DIM, icon::CONTRAST),
                    &mut monitor.contrast,
                ),
            ] {
                let percent = value
                    .as_mut()
                    .and_then(|value| rows.slider(setting.label(), icons, value));
                if let Some(percent) = percent {
                    let request = Request::Set(monitor.id.clone(), setting, percent);
                    self.pending += usize::from(self.requests.send(request).is_ok());
                    self.last = Some(Instant::now());
                }
            }
        }
    }
}
