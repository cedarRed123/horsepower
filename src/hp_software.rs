//! HP's own apps and services that HorsePower does the work of: the memory they
//! take, whether they start by themselves, and turning that off and on again.
//!
//! What was changed here is remembered first, so that "Put back" restores exactly
//! what was there. All of it is done with Windows' own switches; nothing is removed.

use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;
use windows::core::{w, Error, Owned, Result, HSTRING, PCWSTR};
use windows::ApplicationModel::Package;
use windows::Management::Deployment::{PackageManager, PackageStatus};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_TIMEOUT};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::ProcessStatus::{
    K32EnumProcesses, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD,
    RRF_RT_REG_DWORD,
};
use windows::Win32::System::Services::{
    ChangeServiceConfigW, CloseServiceHandle, ControlService, OpenSCManagerW, OpenServiceW,
    QueryServiceConfigW, QueryServiceStatusEx, StartServiceW, ENUM_SERVICE_TYPE,
    QUERY_SERVICE_CONFIGW, SC_HANDLE, SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO,
    SERVICE_AUTO_START, SERVICE_CHANGE_CONFIG, SERVICE_CONTROL_STOP, SERVICE_DEMAND_START,
    SERVICE_DISABLED, SERVICE_ERROR, SERVICE_NO_CHANGE, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS,
    SERVICE_START, SERVICE_START_TYPE, SERVICE_STATUS, SERVICE_STATUS_PROCESS, SERVICE_STOP,
    SERVICE_STOPPED,
};
use windows::Win32::System::Threading::{
    OpenProcess, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows::Win32::UI::Shell::FOLDERID_ProgramFiles;

use crate::environment::known_folder;
use crate::store::Key;
use crate::widgets::{panel, pill, Rows, MUTED};
use crate::{foreground, links, tasks};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Start {
    Automatic,
    /// Only when it is opened.
    Manual,
    Off,
}

impl Start {
    const ALL: [Self; 3] = [Self::Automatic, Self::Manual, Self::Off];

    fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Manual => "Manual",
            Self::Off => "Off",
        }
    }
}

enum Kind {
    /// A Windows service, by its short name.
    Service(&'static str),
    App {
        /// The package family name.
        family: &'static str,
        /// The id of its application in that package.
        id: &'static str,
        /// The entry it has in Windows' list of startup apps.
        startup: Option<&'static str>,
        /// What the names of its scheduled tasks start with.
        tasks: &'static [&'static str],
        /// Its other programs' folders, in `Program Files\HP`.
        folders: &'static [&'static str],
    },
}

struct Known {
    name: &'static str,
    hint: &'static str,
    kind: Kind,
}

/// Not in this list, because the PC or HorsePower needs them: the DTS and Realtek
/// audio services, the touchpad's, and the drivers behind HP's BIOS interface.
const KNOWN: [Known; 9] = [
    Known {
        name: "myHP",
        hint: "HP's settings app and its background programs. While it is off, the battery \
               check and HP privacy choices do not open.",
        kind: Kind::App {
            family: "AD2F1837.myHP_v10z8vjag6ke6",
            id: "App",
            startup: Some("HPAudioSwitch"),
            tasks: &[],
            folders: &[],
        },
    },
    Known {
        name: "HP Command Center",
        hint: "HP's app for the thermal profile, which HorsePower sets in the BIOS itself.",
        kind: Kind::App {
            family: "AD2F1837.HPThermalControl_v10z8vjag6ke6",
            id: "App",
            startup: None,
            tasks: &[],
            folders: &[],
        },
    },
    Known {
        name: "OMEN Gaming Hub",
        hint: "HP's gaming app, with its overlay and install monitor.",
        kind: Kind::App {
            family: "AD2F1837.OMENCommandCenter_v10z8vjag6ke6",
            id: "AD2F1837.OMENCommandCenter",
            startup: Some("OmenBackground"),
            tasks: &["OmenInstallMonitor", "OmenOverlay"],
            folders: &["OmenInstallMonitor", "Overlay"],
        },
    },
    Known {
        name: "HP Support Assistant",
        hint: "Finds driver and BIOS updates, which HorsePower does not. On Manual, open it \
               now and then to look for them.",
        kind: Kind::App {
            family: "AD2F1837.HPSupportAssistant_v10z8vjag6ke6",
            id: "AD2F1837.HPSupportAssistant",
            startup: None,
            tasks: &[],
            folders: &[],
        },
    },
    Known {
        name: "HP App Helper",
        hint: "Lets HP's apps start each other and adjust the network.",
        kind: Kind::Service("HPAppHelperCap"),
    },
    Known {
        name: "HP Diagnostics",
        hint: "Tests hardware for HP's apps.",
        kind: Kind::Service("HPDiagsCap"),
    },
    Known {
        name: "HP Network",
        hint: "Connects HP's apps to HP's cloud.",
        kind: Kind::Service("HPNetworkCap"),
    },
    Known {
        name: "HP System Info",
        hint: "Tells HP's apps about this PC and its BIOS.",
        kind: Kind::Service("HPSysInfoCap"),
    },
    Known {
        name: "HP Insights Analytics",
        hint: "Collects usage data for HP.",
        kind: Kind::Service("HpTouchpointAnalyticsService"),
    },
];

/// Closed when dropped.
struct ServiceHandle(SC_HANDLE);

impl Drop for ServiceHandle {
    fn drop(&mut self) {
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}

fn service(name: &str, access: u32) -> Result<ServiceHandle> {
    unsafe {
        let manager = ServiceHandle(OpenSCManagerW(None, None, SC_MANAGER_CONNECT)?);
        Ok(ServiceHandle(OpenServiceW(
            manager.0,
            &HSTRING::from(name),
            access,
        )?))
    }
}

fn start_type(name: &str) -> Result<u32> {
    let service = service(name, SERVICE_QUERY_CONFIG)?;
    // The most that Windows returns, aligned for the structure.
    let mut buffer = [0u64; 1024];
    let mut needed = 0;
    unsafe {
        let config = buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
        QueryServiceConfigW(
            service.0,
            Some(config),
            size_of_val(&buffer) as u32,
            &mut needed,
        )?;
        Ok((*config).dwStartType.0)
    }
}

fn set_start_type(name: &str, start: u32) -> Result<()> {
    if ![
        SERVICE_AUTO_START.0,
        SERVICE_DEMAND_START.0,
        SERVICE_DISABLED.0,
    ]
    .contains(&start)
    {
        return Err(Error::from_hresult(
            windows::Win32::Foundation::E_INVALIDARG,
        ));
    }
    let service = service(name, SERVICE_CHANGE_CONFIG)?;
    unsafe {
        ChangeServiceConfigW(
            service.0,
            ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
            SERVICE_START_TYPE(start),
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
    }
}

fn service_status(service: &ServiceHandle) -> Result<SERVICE_STATUS_PROCESS> {
    let mut status = SERVICE_STATUS_PROCESS::default();
    let mut needed = 0;
    // SAFETY: plain numbers, seen as the bytes the call fills in.
    let bytes = unsafe {
        std::slice::from_raw_parts_mut(
            (&mut status as *mut SERVICE_STATUS_PROCESS).cast::<u8>(),
            size_of::<SERVICE_STATUS_PROCESS>(),
        )
    };
    unsafe { QueryServiceStatusEx(service.0, SC_STATUS_PROCESS_INFO, Some(bytes), &mut needed)? };
    Ok(status)
}

/// `None` while it is stopped.
fn service_process(name: &str) -> Option<u32> {
    let service = service(name, SERVICE_QUERY_STATUS).ok()?;
    let id = service_status(&service).ok()?.dwProcessId;
    (id != 0).then_some(id)
}

fn stop_service(name: &str) -> Result<()> {
    let service = service(name, SERVICE_QUERY_STATUS | SERVICE_STOP)?;
    let begun = Instant::now();
    let mut asked = false;
    while service_status(&service)?.dwCurrentState != SERVICE_STOPPED {
        if !asked {
            // Refused while it is still starting; asked again then.
            let mut status = SERVICE_STATUS::default();
            asked = unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) }.is_ok();
        }
        if begun.elapsed() > Duration::from_secs(20) {
            return Err(Error::from_hresult(ERROR_TIMEOUT.to_hresult()));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn start_service(name: &str) -> Result<()> {
    let service = service(name, SERVICE_QUERY_STATUS | SERVICE_START)?;
    if service_status(&service)?.dwCurrentState == SERVICE_STOPPED {
        unsafe { StartServiceW(service.0, None)? };
    }
    Ok(())
}

/// The signed-in user's copy of a Store app.
fn package(family: &str) -> Result<Package> {
    PackageManager::new()?
        .FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family))?
        .First()?
        .Current()
}

/// A number under the user's own registry key.
fn user_number(path: &str, name: PCWSTR) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    }
    .is_ok()
    .then_some(value)
}

fn set_user_number(path: &str, name: PCWSTR, value: Option<u32>) -> Result<()> {
    let path = HSTRING::from(path);
    let code = unsafe {
        match value {
            Some(value) => RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &path,
                name,
                REG_DWORD.0,
                Some((&value as *const u32).cast()),
                4,
            ),
            None => RegDeleteKeyValueW(HKEY_CURRENT_USER, &path, name),
        }
    };
    if value.is_none() && code == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    code.ok()
}

/// Windows' "Let this app run in background" setting of one app.
fn background_path(family: &str) -> String {
    format!(r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications\{family}")
}

/// Where Windows keeps whether an app's startup entry is on.
fn startup_path(family: &str, id: &str) -> String {
    format!(
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData\{family}\{id}"
    )
}

/// One switch of Windows that decides whether something runs by itself.
enum Lever {
    /// Its number is the service's start type.
    Service(&'static str),
    /// 1 while Windows keeps the app from running at all.
    Blocked(&'static str),
    /// 1 while the app may not run in the background.
    Background(&'static str),
    /// Windows' state of the startup entry: 2 is on, 1 is turned off by the user.
    Startup(&'static str, &'static str),
    /// 1 while the scheduled task is on.
    Task(String),
}

const STARTUP_ON: u32 = 2;
const STARTUP_OFF: u32 = 1;

impl Lever {
    /// Its name among the remembered values.
    fn id(&self) -> String {
        match self {
            Self::Service(name) => format!("service {name}"),
            Self::Blocked(family) => format!("blocked {family}"),
            Self::Background(family) => format!("background {family}"),
            Self::Startup(family, id) => format!("startup {family} {id}"),
            Self::Task(name) => format!("task {name}"),
        }
    }

    /// `None` if this PC does not have it.
    fn read(&self) -> Option<u32> {
        match self {
            Self::Service(name) => start_type(name).ok(),
            Self::Blocked(family) => {
                let status = package(family).and_then(|package| package.Status()?.Disabled());
                status.ok().map(u32::from)
            }
            Self::Background(family) => {
                let value = user_number(&background_path(family), w!("Disabled"));
                Some(u32::from(value.is_some_and(|value| value != 0)))
            }
            Self::Startup(family, id) => user_number(&startup_path(family, id), w!("State")),
            Self::Task(name) => tasks::enabled(name).ok().map(u32::from),
        }
    }

    fn write(&self, value: u32) -> Result<()> {
        match self {
            Self::Service(name) => set_start_type(name, value),
            Self::Blocked(family) => {
                let name = package(family)?.Id()?.FullName()?;
                let manager = PackageManager::new()?;
                if value != 0 {
                    manager.SetPackageStatus(&name, PackageStatus::Disabled)
                } else {
                    manager.ClearPackageStatus(&name, PackageStatus::Disabled)
                }
            }
            Self::Background(family) => {
                let value = (value != 0).then_some(1);
                let path = background_path(family);
                set_user_number(&path, w!("Disabled"), value)?;
                set_user_number(&path, w!("DisabledByUser"), value)
            }
            Self::Startup(family, id) => {
                set_user_number(&startup_path(family, id), w!("State"), Some(value))
            }
            Self::Task(name) => tasks::enable(name, value != 0),
        }
    }

    /// What it has to be for `start`, or `None` to leave it as it was before.
    fn wanted(&self, start: Start, current: u32) -> Option<u32> {
        let automatic = start == Start::Automatic;
        match self {
            Self::Service(_) => Some(match start {
                Start::Automatic => SERVICE_AUTO_START.0,
                Start::Manual => SERVICE_DEMAND_START.0,
                Start::Off => SERVICE_DISABLED.0,
            }),
            Self::Blocked(_) => Some(u32::from(start == Start::Off)),
            Self::Background(_) => Some(u32::from(!automatic)),
            // What the user had turned off before stays off.
            Self::Startup(..) if automatic => None,
            Self::Startup(..) if current == STARTUP_ON => Some(STARTUP_OFF),
            Self::Startup(..) => Some(current),
            Self::Task(_) if automatic => None,
            Self::Task(_) => Some(0),
        }
    }
}

impl Known {
    fn levers(&self) -> Vec<Lever> {
        match self.kind {
            Kind::Service(name) => vec![Lever::Service(name)],
            Kind::App {
                family,
                startup,
                tasks,
                ..
            } => {
                let mut levers = vec![Lever::Blocked(family), Lever::Background(family)];
                levers.extend(startup.map(|id| Lever::Startup(family, id)));
                if !tasks.is_empty() {
                    let names = tasks::named(tasks).unwrap_or_default();
                    levers.extend(names.into_iter().map(Lever::Task));
                }
                levers
            }
        }
    }

    /// `None` if this PC does not have it.
    fn start(&self) -> Option<Start> {
        let mut start = Start::Manual;
        for lever in self.levers() {
            match (&lever, lever.read()) {
                (Lever::Service(_) | Lever::Blocked(_), None) => return None,
                (Lever::Blocked(_), Some(1)) => return Some(Start::Off),
                (Lever::Service(_), Some(value)) if value == SERVICE_DISABLED.0 => {
                    return Some(Start::Off)
                }
                (Lever::Service(_), Some(value)) if value == SERVICE_AUTO_START.0 => {
                    start = Start::Automatic;
                }
                (Lever::Background(_), Some(0))
                | (Lever::Startup(..), Some(STARTUP_ON))
                | (Lever::Task(_), Some(1)) => start = Start::Automatic,
                _ => {}
            }
        }
        Some(start)
    }

    /// Whether this program is part of it. `path` is in lower case.
    fn owns(&self, id: u32, path: &str, service: Option<u32>, files: &str) -> bool {
        match self.kind {
            Kind::Service(_) => service == Some(id),
            Kind::App {
                family, folders, ..
            } => {
                // As in WindowsApps\Name_version_architecture__publisher.
                let name = family.split('_').next().unwrap_or(family).to_lowercase();
                path.starts_with(&format!(r"{files}\windowsapps\{name}_"))
                    || folders.iter().any(|folder| {
                        path.starts_with(&format!(r"{files}\hp\{}\", folder.to_lowercase()))
                    })
            }
        }
    }

    fn processes(&self, running: &[(u32, String)]) -> Vec<u32> {
        let files = known_folder(&FOLDERID_ProgramFiles);
        let Some(files) = files.and_then(|files| Some(files.to_str()?.to_lowercase())) else {
            return Vec::new();
        };
        let service = match self.kind {
            Kind::Service(name) => service_process(name),
            Kind::App { .. } => None,
        };
        running
            .iter()
            .filter(|(id, path)| self.owns(*id, path, service, &files))
            .map(|(id, _)| *id)
            .collect()
    }

    fn close(&self) -> Result<()> {
        if let Kind::Service(name) = self.kind {
            return stop_service(name);
        }
        for lever in self.levers() {
            if let Lever::Task(name) = lever {
                let _ = tasks::stop(&name); // fails if it is not running
            }
        }
        // Again for what one of them started meanwhile.
        for _ in 0..10 {
            let open = self.processes(&running());
            if open.is_empty() {
                return Ok(());
            }
            for id in open {
                let Some(path) = foreground::path(id).map(|path| path.to_lowercase()) else {
                    continue;
                };
                let files = known_folder(&FOLDERID_ProgramFiles)
                    .and_then(|files| Some(files.to_str()?.to_lowercase()));
                let Some(files) = files else {
                    continue;
                };
                let service = match self.kind {
                    Kind::Service(name) => service_process(name),
                    Kind::App { .. } => None,
                };
                if !self.owns(id, &path, service, &files) {
                    continue;
                }
                unsafe {
                    // Refused for one that is already ending.
                    if let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, id) {
                        let _ = TerminateProcess(*Owned::new(process), 1);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        Err(Error::from_hresult(ERROR_TIMEOUT.to_hresult()))
    }

    fn set(&self, memory: &Key, start: Start) -> Result<()> {
        for lever in self.levers() {
            let Some(current) = lever.read() else {
                continue;
            };
            let id = lever.id();
            let before = memory.number(&id);
            let wanted = lever.wanted(start, current).or(before).unwrap_or(current);
            if wanted != current {
                // First, so that nothing is changed that cannot be put back.
                if before.is_none() {
                    memory.set_number(&id, current)?;
                }
                lever.write(wanted)?;
            }
            if before == Some(wanted) {
                memory.delete(&id)?;
            }
        }
        self.settle(start)
    }

    /// Whether something about it can be put back.
    fn changed(&self, memory: &Key) -> bool {
        let mut levers = self.levers().into_iter();
        levers.any(|lever| memory.number(&lever.id()).is_some())
    }

    fn put_back(&self, memory: &Key) -> Result<()> {
        let mut changed = false;
        for lever in self.levers() {
            if let Some(before) = memory.number(&lever.id()) {
                lever.write(before)?;
                memory.delete(&lever.id())?;
                changed = true;
            }
        }
        match self.start() {
            Some(start) if changed => self.settle(start),
            _ => Ok(()),
        }
    }

    /// Apps that start by themselves do so at the next sign-in.
    fn settle(&self, start: Start) -> Result<()> {
        match (start, &self.kind) {
            (Start::Automatic, Kind::Service(name)) => start_service(name),
            (Start::Automatic, Kind::App { .. }) => Ok(()),
            _ => self.close(),
        }
    }
}

/// Every process, with the path of its program in lower case.
fn running() -> Vec<(u32, String)> {
    let mut ids = vec![0u32; 8192];
    let mut filled = 0;
    let size = (ids.len() * 4) as u32;
    if !unsafe { K32EnumProcesses(ids.as_mut_ptr(), size, &mut filled) }.as_bool() {
        return Vec::new();
    }
    ids.truncate(filled as usize / 4);
    ids.into_iter()
        .filter_map(|id| Some((id, foreground::path(id)?.to_lowercase())))
        .collect()
}

fn bytes_in_use(id: u32) -> Option<usize> {
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    unsafe {
        let process = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?);
        K32GetProcessMemoryInfo(*process, &mut counters, size)
            .as_bool()
            .then_some(counters.WorkingSetSize)
    }
}

/// One entry of the list as it is now.
struct Program {
    known: &'static Known,
    start: Start,
    processes: usize,
    megabytes: usize,
}

fn read() -> Vec<Program> {
    static LIST: [Known; KNOWN.len()] = KNOWN;
    let running = running();
    let programs = LIST.iter().filter_map(|known| {
        let start = known.start()?;
        let processes = known.processes(&running);
        let bytes: usize = processes.iter().filter_map(|id| bytes_in_use(*id)).sum();
        Some(Program {
            known,
            start,
            processes: processes.len(),
            megabytes: bytes.div_ceil(1 << 20),
        })
    });
    programs.collect()
}

enum Order {
    Read,
    Set(&'static Known, Start),
    Close(&'static Known),
    /// Only an administrator may start the services, so an app that is opened from
    /// the Start menu does without those that are not running.
    Open(&'static Known),
    AllManual,
    CloseAll,
    PutBack,
}

/// What an order did: the list now, whether something can be put back, and errors.
struct Report {
    programs: Vec<Program>,
    changed: bool,
    errors: Vec<String>,
}

fn carry_out(order: &Order) -> Report {
    let mut errors = Vec::new();
    let mut opened = Ok(());
    let mut note = |known: &Known, result: Result<()>| {
        if let Err(err) = result {
            errors.push(format!("{}: {err}", known.name));
        }
    };
    let programs = read();
    let present = || programs.iter().map(|program| program.known);
    let memory = Key::open("HpSoftware");
    let set = |known: &Known, start| match &memory {
        Ok(memory) => known.set(memory, start),
        Err(err) => Err(err.clone()),
    };
    match order {
        Order::Read => {}
        Order::Set(known, start) => note(known, set(known, *start)),
        Order::Close(known) => note(known, known.close()),
        Order::Open(app) => {
            for program in &programs {
                if let (Kind::Service(name), false) =
                    (&program.known.kind, program.start == Start::Off)
                {
                    note(program.known, start_service(name));
                }
            }
            if let Kind::App { family, id, .. } = app.kind {
                opened = links::open(links::Target::App(family, id));
            }
        }
        Order::CloseAll => present().for_each(|known| note(known, known.close())),
        Order::AllManual => {
            for program in &programs {
                let known = program.known;
                // What was off before HorsePower came along stays off.
                let ours = |memory: &Key| known.changed(memory);
                if program.start != Start::Off || memory.as_ref().is_ok_and(ours) {
                    note(known, set(known, Start::Manual));
                }
            }
        }
        Order::PutBack => {
            for known in present() {
                let result = memory.as_ref().map_err(Clone::clone);
                note(known, result.and_then(|memory| known.put_back(memory)));
            }
        }
    }
    errors.extend(opened.err());
    let remembered = memory.map(|memory| memory.texts()).unwrap_or_default();
    let ids: HashSet<String> = remembered.into_iter().map(|(name, _)| name).collect();
    Report {
        programs: if matches!(order, Order::Read) {
            programs
        } else {
            read()
        },
        changed: !ids.is_empty(),
        errors,
    }
}

/// Puts back every HP software change HorsePower remembers. For uninstall.
pub fn restore_all() -> Vec<String> {
    carry_out(&Order::PutBack).errors
}

/// The page. Windows answers slowly here, so a thread does the asking.
pub struct Controls {
    orders: Sender<Order>,
    reports: Receiver<Report>,
    report: Option<Report>,
    /// An order other than reading is being carried out.
    busy: bool,
    /// Orders without a report yet.
    waiting: usize,
    asked: Instant,
}

const EVERY: Duration = Duration::from_secs(3);

impl Controls {
    pub fn new(window: egui::Context) -> Self {
        let (orders, queue) = channel::<Order>();
        let (sender, reports) = channel();
        std::thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            for order in queue {
                if sender.send(carry_out(&order)).is_err() {
                    break;
                }
                window.request_repaint();
            }
        });
        Self {
            orders,
            reports,
            report: None,
            busy: false,
            waiting: 0,
            asked: Instant::now(),
        }
    }

    fn ask(&mut self, order: Order) {
        self.busy = !matches!(order, Order::Read);
        self.waiting += usize::from(self.orders.send(order).is_ok());
        self.asked = Instant::now();
    }

    pub fn show(&mut self, ui: &mut egui::Ui, error: &mut Option<String>) {
        while let Ok(report) = self.reports.try_recv() {
            self.waiting = self.waiting.saturating_sub(1);
            if self.busy && self.waiting == 0 {
                *error = (!report.errors.is_empty()).then(|| report.errors.join("\n"));
                self.busy = false;
            }
            self.report = Some(report);
        }
        if self.waiting == 0 && (self.report.is_none() || self.asked.elapsed() >= EVERY) {
            self.ask(Order::Read);
        }
        ui.ctx().request_repaint_after(EVERY);
        let Some(report) = &self.report else {
            ui.label("Reading this PC...");
            return;
        };
        let mut order = None;
        ui.add_enabled_ui(!self.busy, |ui| {
            panel(ui, "HP software", |rows| {
                rows.full(|ui| {
                    ui.label(
                        "HorsePower works without these HP programs. On Manual they no longer \
                         start by themselves. Open the apps here then, so that the services \
                         they need start too. Off keeps them from running at all.",
                    );
                });
                let megabytes: usize = report.programs.iter().map(|p| p.megabytes).sum();
                rows.fact("Memory they use now", &format!("{megabytes} MB"));
                rows.full(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (label, all) in [
                            ("Set all to manual", Order::AllManual),
                            ("Close all now", Order::CloseAll),
                        ] {
                            if ui.add(pill(label)).clicked() {
                                order = Some(all);
                            }
                        }
                        let button = ui.add_enabled(report.changed, pill("Put back"));
                        let hint = "Makes everything start again as before you changed it here.";
                        if button.on_hover_text(hint).clicked() {
                            order = Some(Order::PutBack);
                        }
                        if self.busy {
                            ui.spinner();
                        }
                    });
                });
            });
            for (title, services) in [("Apps", false), ("Services", true)] {
                let is_service = |p: &&Program| matches!(p.known.kind, Kind::Service(_));
                let mut programs = report
                    .programs
                    .iter()
                    .filter(|program| is_service(program) == services)
                    .peekable();
                if programs.peek().is_some() {
                    panel(ui, title, |rows| {
                        for program in programs {
                            order = program_row(rows, program).or(order.take());
                        }
                    });
                }
            }
        });
        if let Some(order) = order {
            self.ask(order);
        }
    }
}

fn program_row(rows: &mut Rows, program: &Program) -> Option<Order> {
    let known = program.known;
    let mut order = None;
    rows.row(known.name, known.hint, |ui| {
        egui::ComboBox::from_id_salt(("start", known.name))
            .width(120.0)
            .selected_text(program.start.label())
            .show_ui(ui, |ui| {
                for start in Start::ALL {
                    let selected = start == program.start;
                    if ui.selectable_label(selected, start.label()).clicked() && !selected {
                        order = Some(Order::Set(known, start));
                    }
                }
            });
        if program.processes > 0 {
            if ui.add(pill("Close")).clicked() {
                order = Some(Order::Close(known));
            }
            let text = format!("{} MB", program.megabytes);
            ui.label(egui::RichText::new(text).color(MUTED));
        } else if matches!(known.kind, Kind::App { .. })
            && program.start != Start::Off
            && ui.add(pill("Open")).clicked()
        {
            order = Some(Order::Open(known));
        }
    });
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str) -> &'static Known {
        static LIST: [Known; KNOWN.len()] = KNOWN;
        LIST.iter().find(|known| known.name == name).unwrap()
    }

    // These are the programs that get ended, so nothing else may match.
    #[test]
    fn finds_only_its_own_programs() {
        let files = r"c:\program files";
        let owns = |name, path: &str| known(name).owns(7, path, None, files);
        let app = r"c:\program files\windowsapps\ad2f1837.myhp_62.1.0.0_x64__v10z8vjag6ke6\a.exe";
        assert!(owns("myHP", app));
        assert!(!owns("HP Command Center", app));
        assert!(!owns("myHP", &app.replace("myhp_", "myhpother_")));
        assert!(!owns("myHP", &app.replace(files, r"c:\users\me")));
        assert!(!owns("myHP", r"c:\program files\horsepower\horsepower.exe"));
        let monitor = r"c:\program files\hp\omeninstallmonitor\omeninstallmonitor.exe";
        assert!(owns("OMEN Gaming Hub", monitor));
        assert!(!owns("myHP", monitor));
        assert!(!owns("OMEN Gaming Hub", r"c:\program files\hp\other\a.exe"));

        // A service is known by its process only, never by a path.
        let service = known("HP Network");
        assert!(service.owns(7, "", Some(7), files));
        assert!(!service.owns(8, app, Some(7), files));
        assert!(!service.owns(7, app, None, files));
    }

    #[test]
    fn automatic_leaves_what_the_user_had_turned_off() {
        let entry = Lever::Startup("family", "id");
        assert_eq!(entry.wanted(Start::Automatic, STARTUP_OFF), None);
        assert_eq!(entry.wanted(Start::Off, STARTUP_ON), Some(STARTUP_OFF));
        assert_eq!(entry.wanted(Start::Manual, 0), Some(0));
        let task = Lever::Task("task".to_owned());
        assert_eq!(task.wanted(Start::Automatic, 0), None);
        assert_eq!(task.wanted(Start::Manual, 1), Some(0));
        // Manual still lets the app be opened.
        let blocked = Lever::Blocked("family");
        assert_eq!(blocked.wanted(Start::Manual, 1), Some(0));
        assert_eq!(blocked.wanted(Start::Off, 0), Some(1));
    }
}
