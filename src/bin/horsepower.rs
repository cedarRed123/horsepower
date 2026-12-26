//! HorsePower: the myHP settings for this laptop, in one small window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../audio.rs"]
mod audio;
#[path = "../bios.rs"]
mod bios;
#[path = "../device.rs"]
mod device;
#[path = "../dim.rs"]
mod dim;
#[path = "../display.rs"]
mod display;
#[path = "../environment.rs"]
mod environment;
#[path = "../foreground.rs"]
mod foreground;
#[path = "../instance.rs"]
mod instance;
#[path = "../links.rs"]
mod links;
#[allow(dead_code)] // the command-line tool also parses names
#[path = "../modes.rs"]
mod modes;
#[path = "../profiles.rs"]
mod profiles;
#[path = "../settings.rs"]
mod settings;
#[path = "../touchpad.rs"]
mod touchpad;
#[path = "../winpower.rs"]
mod winpower;
#[path = "../wmi.rs"]
mod wmi;

use std::ffi::OsString;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui;
use links::Target;
use settings::{Change, Profile, When};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{
    SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use wmi::BiosSwitch;

const LOGO: &[u8] = include_bytes!("../../assets/horsepower.png");
const MYHP: &str = "AD2F1837.myHP_v10z8vjag6ke6";
const SUPPORT: &[(&str, Target)] = &[
    (
        "Check warranty",
        Target::Page("https://support.hp.com/us-en/check-warranty"),
    ),
    (
        "Manuals and guides",
        Target::Page("https://support.hp.com/us-en/products"),
    ),
    (
        "Find a repair center",
        Target::Page("https://support.hp.com/us-en/help/service-center"),
    ),
    (
        "Start a repair order",
        Target::Page("https://support.hp.com/us-en/repair"),
    ),
    (
        "Contact HP",
        Target::Page("https://support.hp.com/us-en/contact"),
    ),
    (
        "Virtual Assistant",
        Target::Page("https://virtualagent.hpcloud.hp.com/"),
    ),
];
const DIAGNOSTICS: &[(&str, Target)] = &[
    ("HP audio check", Target::HpTool("HPAudioCheck")),
    (
        "HP system test (operating system check)",
        Target::HpTool("HPOSCheck"),
    ),
    (
        "HP hardware diagnostics (download page)",
        Target::Page("https://support.hp.com/us-en/help/hp-pc-hardware-diagnostics"),
    ),
    ("Windows memory test", Target::MemoryTest),
    // Without arguments: its "silentmode" one deletes without a click.
    (
        "HP performance tune-up (deletes temporary files)",
        Target::HpToolViaExplorer("HPPerformanceTuneup"),
    ),
    (
        "HP Support Assistant",
        Target::App(
            "AD2F1837.HPSupportAssistant_v10z8vjag6ke6",
            "AD2F1837.HPSupportAssistant",
        ),
    ),
];
const PRIVACY: &[(&str, Target)] = &[
    ("HP privacy choices (opens myHP)", Target::App(MYHP, "App")),
    (
        "HP Privacy Statement",
        Target::Page("https://www.hp.com/us-en/privacy/privacy.html"),
    ),
    (
        "HP terms of use",
        Target::Page("https://www.hp.com/us-en/terms-of-use.html"),
    ),
    (
        "Windows privacy settings",
        Target::Page("ms-settings:privacy"),
    ),
];
const SPATIAL_AUDIO: Target = Target::App("DTSInc.DTSSoundUnbound_t5j2fzbtdg37r", "App");
const TOUCHPAD_SETTINGS: Target = Target::Page("ms-settings:devices-touchpad");
const BATTERY_CHECK: Target = Target::AppPage(MYHP, "myhp://pcbatterymanager");
const POWER_MODES: [modes::Overlay; 3] = [
    modes::Overlay::BestEfficiency,
    modes::Overlay::Balanced,
    modes::Overlay::BestPerformance,
];
// The icon's rust-and-sand palette, adjusted for a dark window.
const ACCENT: egui::Color32 = egui::Color32::from_rgb(0xff, 0x7a, 0x26);
const RUST: egui::Color32 = egui::Color32::from_rgb(0xc8, 0x42, 0x0a);
const BACKGROUND: egui::Color32 = egui::Color32::from_rgb(0x1f, 0x10, 0x0a);
const SURFACE: egui::Color32 = egui::Color32::from_rgb(0x2e, 0x18, 0x0e);
const RAISED: egui::Color32 = egui::Color32::from_rgb(0x42, 0x22, 0x14);
const SAND: egui::Color32 = egui::Color32::from_rgb(0xff, 0xee, 0xda);

fn theme(context: &egui::Context) {
    context.set_theme(egui::Theme::Dark);
    context.all_styles_mut(|style| {
        let visuals = &mut style.visuals;
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = SURFACE;
        visuals.extreme_bg_color = SURFACE;
        visuals.selection.bg_fill = RUST;
        visuals.selection.stroke.color = SAND;
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.fg_stroke.color = SAND;
        widgets.noninteractive.bg_stroke.color = RAISED;
        for (widget, fill) in [
            (&mut widgets.inactive, SURFACE),
            (&mut widgets.hovered, RAISED),
            (&mut widgets.active, RAISED),
            (&mut widgets.open, RAISED),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.fg_stroke.color = SAND;
        }
        // Checkboxes and slider rails need to stand out from the background.
        widgets.inactive.bg_fill = RAISED;
    });
}

/// A part that could not be read is `None` and its controls are hidden.
struct State {
    profiles: Vec<u8>,
    mode: Option<u8>,
    power_mode: Option<u8>,
    plan: Option<u128>,
    plans: Vec<(u128, String)>,
    on_ac: bool,
    battery: Option<u8>,
    health: Option<u8>,
    details: Option<bios::Battery>,
    speaker: Option<audio::Endpoint>,
    mic: Option<audio::Endpoint>,
    brightness: Option<u8>,
    hdr: Option<bool>,
    gestures: Option<bool>,
    fan: Option<bool>,
    extender: Option<bool>,
}

impl State {
    /// What "save profile" stores. The battery extender is left out on purpose.
    fn snapshot(&self) -> Vec<Change> {
        let mut changes = Vec::new();
        changes.extend(self.mode.map(Change::Mode));
        // After the HP mode, which also moves the Windows power mode.
        changes.extend(self.plan.map(Change::Plan));
        changes.extend(self.power_mode.map(Change::PowerMode));
        for (mic, endpoint) in [(false, &self.speaker), (true, &self.mic)] {
            if let Some(e) = endpoint {
                changes.push(Change::Device {
                    mic,
                    id: e.current.clone(),
                });
                changes.push(Change::Volume {
                    mic,
                    percent: e.volume,
                });
                changes.push(Change::Mute {
                    mic,
                    muted: e.muted,
                });
            }
        }
        changes.extend(self.brightness.map(Change::Brightness));
        changes.extend(self.hdr.map(Change::Hdr));
        changes.extend(self.gestures.map(Change::Gestures));
        changes.extend(self.fan.map(Change::FanAlwaysOn));
        changes
    }
}

/// Full-charge capacity as a share of the design capacity.
fn battery_health() -> Option<u8> {
    let services = wmi::connect(r"root\wmi").ok()?;
    let number = |class: &str, name: &str| {
        let row = wmi::first(&services, &format!("SELECT * FROM {class}")).ok()?;
        wmi::text(&wmi::get(&row, name).ok()?)
            .ok()?
            .parse::<u64>()
            .ok()
    };
    let full = number("BatteryFullChargedCapacity", "FullChargedCapacity")?;
    let design = number("BatteryStaticData", "DesignedCapacity")?;
    (design > 0).then(|| (full * 100 / design).min(100) as u8)
}

/// `switches` are the BIOS switches if already known, as those are slow to read.
fn read(bios: Option<&bios::Bios>, switches: Option<[Option<bool>; 2]>) -> State {
    let [fan, extender] = switches.unwrap_or_else(BiosSwitch::read_all);
    let mut power = SYSTEM_POWER_STATUS::default();
    let battery = unsafe { GetSystemPowerStatus(&mut power) }
        .ok()
        .and((power.BatteryLifePercent <= 100).then_some(power.BatteryLifePercent));
    State {
        profiles: bios
            .and_then(|b| b.support_flags().ok())
            .map(modes::supported)
            .unwrap_or_default(),
        mode: bios.and_then(|b| b.mode().ok()),
        power_mode: bios::power_mode().ok().and_then(|(_, current)| {
            POWER_MODES
                .iter()
                .position(|overlay| *overlay == current)
                .map(|level| level as u8)
        }),
        plan: winpower::active().ok(),
        plans: winpower::plans().unwrap_or_default(),
        on_ac: power.ACLineStatus == 1,
        battery,
        health: battery_health(),
        details: bios.and_then(|b| b.battery()),
        speaker: audio::read(false).ok(),
        mic: audio::read(true).ok(),
        brightness: display::brightness().ok(),
        hdr: display::hdr(),
        gestures: touchpad::gestures().ok(),
        fan,
        extender,
    }
}

fn apply(bios: Option<&bios::Bios>, change: &Change) -> Result<(), String> {
    let text = |err: windows::core::Error| format!("Could not change that setting: {err}");
    match change {
        Change::Mode(mode) => bios.ok_or("No BIOS connection.")?.apply(*mode),
        Change::Plan(plan) => winpower::set(*plan).map_err(text),
        Change::PowerMode(level) => {
            let overlay = POWER_MODES
                .get(usize::from(*level))
                .ok_or("Unknown power mode.")?;
            bios::set_power_mode(*overlay).map_err(text)
        }
        Change::Device { mic, id } => {
            let known = audio::read(*mic).map_err(text)?;
            if !known.devices.iter().any(|(device, _)| device == id) {
                return Err("That audio device is not connected.".to_owned());
            }
            audio::set_default(id).map_err(text)
        }
        Change::Volume { mic, percent } => audio::set_volume(*mic, *percent).map_err(text),
        Change::Mute { mic, muted } => audio::set_mute(*mic, *muted).map_err(text),
        Change::Brightness(percent) => display::set_brightness(*percent).map_err(text),
        Change::Hdr(on) => display::set_hdr(*on).map_err(text),
        Change::Gestures(on) => touchpad::set_gestures(*on).map_err(text),
        Change::FanAlwaysOn(on) => BiosSwitch::FanAlwaysOn.write(*on).map_err(text),
        Change::BatteryExtender(on) => BiosSwitch::BatteryExtender.write(*on).map_err(text),
    }
}

/// Skips what is in `current`, the settings this PC has now, so profiles apply
/// quietly. Reading everything takes a while, so that is done once, by the caller.
fn apply_all(
    bios: Option<&bios::Bios>,
    changes: &[Change],
    mut current: Vec<Change>,
) -> Option<String> {
    let mut failed = Vec::new();
    for change in changes {
        if current.contains(change) {
            continue;
        }
        current.retain(|old| !change.unsettles(old));
        if let Err(err) = apply(bios, change) {
            failed.push(err);
        }
    }
    (!failed.is_empty()).then(|| failed.join("\n"))
}

/// A per-app profile in effect, and what to put back afterwards.
struct Active {
    profile: Profile,
    before: Vec<Change>,
}

fn enter(bios: Option<&bios::Bios>, profile: Profile) -> (Active, Option<String>) {
    let state = read(bios, None);
    let mut current = state.snapshot();
    current.extend(state.extender.map(Change::BatteryExtender));
    let before = settings::altered(&current, &profile.changes);
    let error = apply_all(bios, &profile.changes, current);
    (Active { profile, before }, error)
}

fn leave(bios: Option<&bios::Bios>, active: &mut Option<Active>) -> Option<String> {
    apply_all(bios, &active.take()?.before, Vec::new())
}

fn on_ac() -> Option<bool> {
    let mut power = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut power) }.ok()?;
    Some(power.ACLineStatus == 1)
}

/// Automatic switching, as done by the window or the background process.
struct Switcher {
    on_ac: Option<bool>,
    active: Option<Active>,
    // An app counts once it has kept the focus for two checks, so Alt+Tab does not flap.
    seen: Option<String>,
    focused: Option<String>,
}

impl Switcher {
    /// Only later changes of power source count.
    fn new() -> Self {
        Self {
            on_ac: on_ac(),
            active: None,
            seen: None,
            focused: None,
        }
    }

    /// What was changed by hand stays after the app loses the focus.
    fn keep(&mut self, changes: &[Change]) {
        if let Some(active) = &mut self.active {
            active
                .before
                .retain(|old| !changes.iter().any(|new| new.overwrites(old)));
        }
    }

    /// Applies what the focus and power source call for. `true` if it switched.
    fn tick(
        &mut self,
        bios: Option<&bios::Bios>,
        saved: &[Profile],
        errors: &mut Vec<String>,
    ) -> bool {
        if let Some(app) = foreground::current() {
            if self.seen.as_ref() == Some(&app) {
                self.focused = Some(app.clone());
            }
            self.seen = Some(app);
        }
        let wanted = saved
            .iter()
            .find(|p| p.app.is_some() && p.app == self.focused);
        let mut switched = wanted.map(|p| (&p.name, &p.app, &p.changes))
            != self
                .active
                .as_ref()
                .map(|a| (&a.profile.name, &a.profile.app, &a.profile.changes));
        if switched {
            errors.extend(leave(bios, &mut self.active));
            if let Some(profile) = wanted {
                let (entered, error) = enter(bios, profile.clone());
                self.active = Some(entered);
                errors.extend(error);
            }
        }
        // Plugging in or unplugging applies that power source's profile.
        let now = on_ac();
        if now.is_some() && now != self.on_ac {
            self.on_ac = now;
            let power = now.map(When::power);
            if let Some(profile) = saved.iter().find(|p| Some(p.when) == power) {
                // Underneath an app profile, so leaving the app keeps the power one.
                let app = self.active.as_ref().map(|a| a.profile.clone());
                errors.extend(leave(bios, &mut self.active));
                let current = read(bios, None).snapshot();
                errors.extend(apply_all(bios, &profile.changes, current));
                if let Some(app) = app {
                    let (entered, error) = enter(bios, app);
                    self.active = Some(entered);
                    errors.extend(error);
                }
                switched = true;
            }
        }
        switched
    }
}

/// No window: switches profiles while no HorsePower window is open. Without an
/// automatic profile it only looks at the profile list now and then.
fn background() {
    let Some((_only, false)) = instance::Named::create(instance::BACKGROUND) else {
        return;
    };
    let Some(mut switching) = instance::Switching::new() else {
        return;
    };
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
        return;
    }
    let mut bios = None;
    let mut switcher: Option<Switcher> = None;
    loop {
        let open = instance::exists(instance::WINDOW);
        let saved = if open {
            Vec::new()
        } else {
            profiles::list().unwrap_or_default()
        };
        let mut pause = Duration::from_secs(1);
        if saved.iter().any(Profile::automatic) {
            if switching.acquire() {
                if bios.is_none() {
                    bios = bios::Bios::connect().ok();
                }
                // Nobody is there to show errors to.
                switcher.get_or_insert_with(Switcher::new).tick(
                    bios.as_ref(),
                    &saved,
                    &mut Vec::new(),
                );
            }
        } else {
            // Hand over: put back what an app profile changed, then let go.
            if let Some(mut done) = switcher.take() {
                leave(bios.as_ref(), &mut done.active);
            }
            switching.release();
            if !open {
                pause = Duration::from_secs(5);
            }
        }
        std::thread::sleep(pause);
    }
}

/// Hardware calls take a moment, so they stay off the window's thread.
fn worker(
    commands: Receiver<Vec<Change>>,
    states: Sender<(State, Option<String>)>,
    window: egui::Context,
) {
    let send = |state, error| {
        let _ = states.send((state, error));
        window.request_repaint();
    };
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() };
    let bios = com.ok().and_then(|()| bios::Bios::connect().ok());
    let bios = bios.as_ref();
    let state = read(bios, None);
    let mut switches = [state.fan, state.extender];
    send(state, None);
    let mut read_at = Instant::now();
    // Not ours until the background process has put its own changes back.
    let mut switching = instance::Switching::new();
    let mut switcher: Option<Switcher> = None;
    loop {
        let changes = match commands.recv_timeout(Duration::from_secs(1)) {
            Ok(changes) => changes,
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(switcher) = &mut switcher {
                    leave(bios, &mut switcher.active);
                }
                return;
            }
        };
        // Only a change made here is expected to move the BIOS switches.
        let known = (!changes.iter().any(Change::in_bios)).then_some(switches);
        let current = if changes.len() > 1 {
            read(bios, known).snapshot()
        } else {
            Vec::new()
        };
        let mut errors: Vec<String> = apply_all(bios, &changes, current).into_iter().collect();
        let mut switched = false;
        if switching.as_mut().is_some_and(|s| s.acquire()) {
            let switcher = switcher.get_or_insert_with(Switcher::new);
            switcher.keep(&changes);
            let saved = profiles::list().unwrap_or_default();
            switched = switcher.tick(bios, &saved, &mut errors);
        }
        // Re-read every few seconds so changes made elsewhere show up.
        if changes.is_empty() && !switched && read_at.elapsed() < Duration::from_secs(3) {
            continue;
        }
        let state = read(bios, known.filter(|_| !switched));
        switches = [state.fan, state.extender];
        read_at = Instant::now();
        send(state, (!errors.is_empty()).then(|| errors.join("\n")));
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Performance,
    Audio,
    Display,
    Battery,
    Profiles,
    Device,
    Support,
}

struct App {
    commands: Sender<Vec<Change>>,
    states: Receiver<(State, Option<String>)>,
    state: Option<State>,
    error: Option<String>,
    logo: Option<egui::TextureHandle>,
    tab: Tab,
    name: String,
    when: When,
    app: Option<String>,
    saved: Vec<Profile>,
    worker: Option<JoinHandle<()>>,
    /// Present while background windows are dimmed.
    dimmer: Option<dim::Dim>,
    device_reader: Receiver<Vec<device::Section>>,
    device: Vec<device::Section>,
}

fn toggle(ui: &mut egui::Ui, label: &str, value: Option<bool>, out: &mut Vec<bool>) {
    let Some(mut on) = value else { return };
    if ui.checkbox(&mut on, label).changed() {
        out.push(on);
    }
}

/// A button that opens a page or tool; hidden when this PC does not have it.
fn link(ui: &mut egui::Ui, label: &str, target: Target, error: &mut Option<String>) {
    if links::available(target) && ui.button(label).clicked() {
        *error = links::open(target).err();
    }
}

/// Sends only when the drag or keypress ends, not on every pixel.
fn slider(ui: &mut egui::Ui, label: &str, value: &mut u8) -> Option<u8> {
    ui.label(label);
    let response = ui.add(egui::Slider::new(value, 0..=100).suffix("%"));
    (response.drag_stopped() || (response.changed() && !response.dragged())).then_some(*value)
}

fn audio_section(
    ui: &mut egui::Ui,
    mic: bool,
    endpoint: &mut Option<audio::Endpoint>,
    out: &mut Vec<Change>,
) {
    let Some(e) = endpoint else { return };
    ui.strong(if mic { "Microphone" } else { "Speakers" });
    let current = e
        .devices
        .iter()
        .find(|(id, _)| *id == e.current)
        .map_or("", |(_, name)| name.as_str())
        .to_owned();
    egui::ComboBox::from_id_salt(("device", mic))
        .width(ui.available_width() - 8.0)
        .truncate()
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (id, name) in &e.devices {
                if ui.selectable_label(*id == e.current, name).clicked() && *id != e.current {
                    out.push(Change::Device {
                        mic,
                        id: id.clone(),
                    });
                }
            }
        });
    if let Some(percent) = slider(ui, "Volume", &mut e.volume) {
        out.push(Change::Volume { mic, percent });
    }
    if ui.checkbox(&mut e.muted, "Mute").changed() {
        out.push(Change::Mute {
            mic,
            muted: e.muted,
        });
    }
    ui.add_space(12.0);
}

impl App {
    fn settings_tab(&mut self, ui: &mut egui::Ui, out: &mut Vec<Change>) {
        let Some(state) = &mut self.state else { return };
        let mut flags = Vec::new();
        match self.tab {
            Tab::Performance => {
                if !state.profiles.is_empty() {
                    ui.strong("HP profile");
                }
                for &mode in &state.profiles {
                    let selected = state.mode == Some(mode);
                    let mut text = egui::RichText::new(modes::name(mode)).size(17.0);
                    if selected {
                        text = text.strong().color(egui::Color32::WHITE);
                    }
                    let mut button =
                        egui::Button::new(text).min_size(egui::vec2(ui.available_width(), 38.0));
                    if selected {
                        button = button.fill(ACCENT);
                    }
                    if ui.add(button).clicked() && !selected {
                        out.push(Change::Mode(mode));
                    }
                }
                ui.add_space(8.0);
                toggle(ui, "Fan always on (BIOS)", state.fan, &mut flags);
                out.extend(flags.drain(..).map(Change::FanAlwaysOn));
                ui.add_space(12.0);
                ui.strong("Windows power mode");
                ui.horizontal_wrapped(|ui| {
                    for (level, overlay) in POWER_MODES.iter().enumerate() {
                        let level = level as u8;
                        let selected = state.power_mode == Some(level);
                        if ui.selectable_label(selected, overlay.name()).clicked() && !selected {
                            out.push(Change::PowerMode(level));
                        }
                    }
                });
                ui.add_space(8.0);
                ui.strong("Windows power plan");
                for (plan, name) in &state.plans {
                    let selected = state.plan == Some(*plan);
                    if ui.radio(selected, name).clicked() && !selected {
                        out.push(Change::Plan(*plan));
                    }
                }
            }
            Tab::Audio => {
                audio_section(ui, false, &mut state.speaker, out);
                audio_section(ui, true, &mut state.mic, out);
                link(
                    ui,
                    "Spatial audio (DTS Sound Unbound)",
                    SPATIAL_AUDIO,
                    &mut self.error,
                );
                if ui.button("Restore default").clicked() {
                    for (mic, endpoint, percent) in
                        [(false, &state.speaker, 50), (true, &state.mic, 100)]
                    {
                        if endpoint.is_some() {
                            out.push(Change::Mute { mic, muted: false });
                            out.push(Change::Volume { mic, percent });
                        }
                    }
                }
            }
            Tab::Display => {
                if let Some(brightness) = &mut state.brightness {
                    out.extend(slider(ui, "Brightness", brightness).map(Change::Brightness));
                }
                toggle(ui, "HDR", state.hdr, &mut flags);
                out.extend(flags.drain(..).map(Change::Hdr));
                let mut dimmed = self.dimmer.is_some();
                if ui.checkbox(&mut dimmed, "Dim background windows").changed() {
                    self.dimmer = None;
                    if dimmed {
                        match dim::start() {
                            Ok(dimmer) => self.dimmer = Some(dimmer),
                            Err(error) => self.error = Some(format!("Could not dim: {error}")),
                        }
                    }
                }
                ui.add_space(12.0);
                ui.strong("Touchpad");
                toggle(
                    ui,
                    "Edge swipes for brightness and volume",
                    state.gestures,
                    &mut flags,
                );
                out.extend(flags.drain(..).map(Change::Gestures));
                link(
                    ui,
                    "Touchpad feedback settings",
                    TOUCHPAD_SETTINGS,
                    &mut self.error,
                );
                ui.add_space(12.0);
                if ui.button("Restore default").clicked() {
                    out.extend(state.brightness.map(|_| Change::Brightness(70)));
                    out.extend(state.hdr.map(|_| Change::Hdr(false)));
                    out.extend(state.gestures.map(|_| Change::Gestures(true)));
                    self.dimmer = None;
                }
            }
            Tab::Battery => {
                if let Some(health) = state.health {
                    ui.label(format!("Health: holds {health}% of its original capacity"));
                }
                if let Some(battery) = &state.details {
                    ui.label(format!("Temperature: {} °C", battery.celsius));
                    ui.label(format!("Charge cycles: {}", battery.cycles));
                    ui.collapsing("Advanced information", |ui| {
                        ui.label(format!(
                            "Full charge: {} of {} design",
                            battery.full_capacity, battery.design_capacity
                        ));
                        ui.label(format!(
                            "Voltage: {:.2} V",
                            f32::from(battery.millivolts) / 1000.0
                        ));
                        ui.label(format!("Serial number: {}", battery.serial));
                    });
                    ui.add_space(8.0);
                }
                toggle(
                    ui,
                    "Adaptive Battery Extender (BIOS)",
                    state.extender,
                    &mut flags,
                );
                out.extend(flags.drain(..).map(Change::BatteryExtender));
                ui.add_space(8.0);
                link(
                    ui,
                    "Run HP's battery check (opens myHP)",
                    BATTERY_CHECK,
                    &mut self.error,
                );
            }
            Tab::Profiles => self.profiles_tab(ui, out),
            Tab::Device => {
                if self.device.is_empty() {
                    ui.label("Reading this PC...");
                }
                for section in &self.device {
                    ui.strong(section.title);
                    for (label, value) in &section.rows {
                        ui.small(label);
                        ui.add(egui::Label::new(value).wrap());
                    }
                    ui.add_space(12.0);
                }
            }
            Tab::Support => {
                for (title, entries) in [
                    ("Diagnostics", DIAGNOSTICS),
                    ("HP support", SUPPORT),
                    ("Privacy", PRIVACY),
                ] {
                    ui.strong(title);
                    for &(label, target) in entries {
                        link(ui, label, target, &mut self.error);
                    }
                    ui.add_space(12.0);
                }
            }
        }
    }

    fn profiles_tab(&mut self, ui: &mut egui::Ui, out: &mut Vec<Change>) {
        ui.label("Save the current settings under a name, then bring them back in one click.");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.name)
                    .hint_text("Profile name")
                    .char_limit(40),
            );
        });
        let mut save = None;
        ui.horizontal(|ui| {
            ui.label("While using:");
            app_picker(ui, "new app", &mut self.app);
        });
        ui.horizontal(|ui| {
            ui.label("Use it:");
            when_picker(ui, "new", &mut self.when);
            let name = self.name.trim().to_owned();
            if ui
                .add_enabled(!name.is_empty(), egui::Button::new("Save"))
                .clicked()
            {
                if let Some(state) = &self.state {
                    save = Some(Profile {
                        name,
                        when: self.when,
                        app: self.app.take(),
                        changes: state.snapshot(),
                    });
                    self.name.clear();
                    self.when = When::Manual;
                }
            }
        });
        ui.small(
            "One profile can be set for battery and one for plugged in. \
             A profile bound to an app applies while that app has the focus, then the \
             previous settings return. The installed app also switches while this window is closed.",
        );
        ui.add_space(8.0);
        let mut remove = None;
        for profile in &self.saved {
            ui.horizontal(|ui| {
                if ui.button("Apply").clicked() {
                    out.extend(profile.changes.iter().cloned());
                }
                if ui.button("Delete").clicked() {
                    remove = Some(profile.name.clone());
                }
                let mut when = profile.when;
                when_picker(ui, &profile.name, &mut when);
                if when != profile.when {
                    save = Some(Profile {
                        when,
                        ..profile.clone()
                    });
                }
                ui.label(&profile.name);
            });
            ui.horizontal(|ui| {
                ui.label("While using:");
                let mut app = profile.app.clone();
                app_picker(ui, &profile.name, &mut app);
                if app != profile.app {
                    save = Some(Profile {
                        app,
                        ..profile.clone()
                    });
                }
            });
            ui.add_space(6.0);
        }
        let result = match (save, remove) {
            (Some(profile), _) => profiles::save(&profile),
            (None, Some(name)) => profiles::delete(&name),
            (None, None) => return,
        };
        if let Err(err) = result {
            self.error = Some(format!("Could not update profiles: {err}"));
        }
        self.saved = profiles::list().unwrap_or_default();
    }
}

fn when_picker(ui: &mut egui::Ui, id: &str, when: &mut When) {
    egui::ComboBox::from_id_salt(("when", id))
        .width(130.0)
        .selected_text(when.label())
        .show_ui(ui, |ui| {
            for option in When::ALL {
                ui.selectable_value(when, option, option.label());
            }
        });
}

/// The apps are listed only while the list is open.
fn app_picker(ui: &mut egui::Ui, id: &str, app: &mut Option<String>) {
    egui::ComboBox::from_id_salt(("app", id))
        .width(220.0)
        .truncate()
        .selected_text(app.as_deref().unwrap_or("No app"))
        .show_ui(ui, |ui| {
            ui.selectable_value(app, None, "No app");
            for name in foreground::windowed() {
                ui.selectable_value(app, Some(name.clone()), name);
            }
        });
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        BACKGROUND.to_normalized_gamma_f32()
    }

    /// Closing waits for the worker to put back what an app profile changed.
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.commands = channel().0;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        // Do not overwrite a slider while it is being dragged.
        if !ui.input(|i| i.pointer.any_down()) {
            while let Ok((state, error)) = self.states.try_recv() {
                self.state = Some(state);
                if error.is_some() {
                    self.error = error;
                }
            }
        }
        if let Ok(device) = self.device_reader.try_recv() {
            self.device = device;
        }
        let mut changes = Vec::new();
        egui::Frame::new().inner_margin(18.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(logo) = &self.logo {
                    ui.add(egui::Image::new((logo.id(), egui::vec2(44.0, 44.0))));
                }
                ui.label(
                    egui::RichText::new("HorsePower")
                        .size(26.0)
                        .strong()
                        .color(ACCENT),
                );
            });
            let Some(state) = &self.state else {
                ui.label("Reading this PC...");
                return;
            };
            let source = if state.on_ac {
                "plugged in"
            } else {
                "on battery"
            };
            let battery = state
                .battery
                .map_or(String::new(), |percent| format!("Battery {percent}%, "));
            ui.label(format!("{battery}{source}"));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for (tab, label) in [
                    (Tab::Performance, "Performance"),
                    (Tab::Audio, "Audio"),
                    (Tab::Display, "Display"),
                    (Tab::Battery, "Battery"),
                    (Tab::Profiles, "Profiles"),
                    (Tab::Device, "Device"),
                    (Tab::Support, "Support"),
                ] {
                    ui.selectable_value(&mut self.tab, tab, label);
                }
            });
            ui.separator();
            // Full width, so the scroll bar stays at the window's edge.
            let area = egui::ScrollArea::vertical().auto_shrink([false, true]);
            area.show(ui, |ui| {
                self.settings_tab(ui, &mut changes);
                if let Some(err) = &self.error {
                    ui.add_space(8.0);
                    ui.colored_label(ui.visuals().error_fg_color, err);
                }
            });
        });
        if !changes.is_empty() {
            self.error = None;
            if self.commands.send(changes).is_err() {
                self.error = Some("Lost the hardware connection. Restart HorsePower.".to_owned());
            }
        }
    }
}

fn main() -> eframe::Result {
    // Elevated: never load a DLL from PATH or the current folder.
    if unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_APPLICATION_DIR)
    }
    .is_err()
    {
        std::process::exit(1);
    }
    // Before any thread or COM call.
    if environment::repair().is_none() {
        std::process::exit(1);
    }
    // The one argument, used by the logon task.
    if std::env::args_os()
        .skip(1)
        .eq([OsString::from("--background")])
    {
        background();
        return Ok(());
    }
    // Held until exit, after the worker has put everything back.
    let _open = instance::Named::create(instance::WINDOW);
    let icon = eframe::icon_data::from_png_bytes(LOGO).unwrap_or_default();
    let header = egui::ColorImage::from_rgba_unmultiplied(
        [icon.width as usize, icon.height as usize],
        &icon.rgba,
    );
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon)
            .with_inner_size([440.0, 640.0])
            .with_min_inner_size([360.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native(
        "HorsePower",
        options,
        Box::new(move |context| {
            let logo = (header.width() > 0).then(|| {
                context
                    .egui_ctx
                    .load_texture("logo", header, egui::TextureOptions::LINEAR)
            });
            let (commands, command_queue) = channel();
            let (state_sender, states) = channel();
            theme(&context.egui_ctx);
            let window = context.egui_ctx.clone();
            let worker = std::thread::spawn(move || worker(command_queue, state_sender, window));
            let (device_sender, device_reader) = channel();
            let window = context.egui_ctx.clone();
            std::thread::spawn(move || {
                let _ = device_sender.send(device::read());
                window.request_repaint();
            });
            Ok(Box::new(App {
                commands,
                states,
                state: None,
                error: None,
                logo,
                tab: Tab::Performance,
                name: String::new(),
                when: When::Manual,
                app: None,
                saved: profiles::list().unwrap_or_default(),
                worker: Some(worker),
                dimmer: None,
                device_reader,
                device: Vec::new(),
            }))
        }),
    )
}
