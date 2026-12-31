#[path = "account.rs"]
mod account;
#[path = "audio.rs"]
mod audio;
#[path = "bios.rs"]
mod bios;
#[path = "compatibility.rs"]
mod compatibility;
#[path = "device.rs"]
mod device;
#[path = "dim.rs"]
mod dim;
#[path = "display.rs"]
mod display;
#[path = "dts.rs"]
mod dts;
#[path = "environment.rs"]
mod environment;
#[path = "external_display.rs"]
mod external_display;
#[path = "foreground.rs"]
mod foreground;
#[path = "hp_software.rs"]
mod hp_software;
#[path = "instance.rs"]
mod instance;
#[path = "links.rs"]
mod links;
#[allow(dead_code)] // the command-line tool also parses names
#[path = "modes.rs"]
mod modes;
#[path = "noise.rs"]
mod noise;
#[path = "options.rs"]
mod options;
#[path = "profiles.rs"]
mod profiles;
#[path = "rpc.rs"]
mod rpc;
#[path = "settings.rs"]
mod settings;
#[path = "speaker_swap.rs"]
mod speaker_swap;
#[path = "store.rs"]
mod store;
#[path = "taskbar.rs"]
mod taskbar;
#[path = "tasks.rs"]
mod tasks;
#[path = "touchpad.rs"]
mod touchpad;
#[path = "tray.rs"]
mod tray;
#[path = "update.rs"]
mod update;
#[path = "widgets.rs"]
mod widgets;
#[path = "winpower.rs"]
mod winpower;
#[path = "wmi.rs"]
mod wmi;

use std::ffi::OsString;
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use compatibility::Problem;
use eframe::egui;
use links::Target;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use settings::{Change, Profile, When};
use widgets::{card, icon, panel, pill, preview_every, restore_default, tile, Rows};
use widgets::{ACCENT, BACKGROUND, BADGE, MUTED, RAISED, SAND, SURFACE};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{
    SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use wmi::{BiosSwitch, BiosSwitches};

const LOGO: &[u8] = include_bytes!("../assets/horsepower.png");
const RELEASES: Target = Target::Page("https://github.com/cedarRed123/horsepower/releases");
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
    ("HP audio check", AUDIO_CHECK),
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
    (
        "HP Presence Video (Microsoft Store)",
        Target::Page("ms-windows-store://pdp/?ProductId=XP8BSLZ2T2WGKS"),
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
const ENERGY_SAVER: Target = Target::Page("ms-settings:powersleep");
const AUDIO_CHECK: Target = Target::HpTool("HPAudioCheck");
const BATTERY_CHECK: Target = Target::AppPage(MYHP, "myhp://pcbatterymanager");
const POWER_MODES: [modes::Overlay; 3] = [
    modes::Overlay::BestEfficiency,
    modes::Overlay::Balanced,
    modes::Overlay::BestPerformance,
];
/// A part that could not be read is `None` and its controls are hidden.
#[derive(Clone)]
struct State {
    profiles: Vec<u8>,
    mode: Option<u8>,
    power_mode: Option<u8>,
    plan: Option<u128>,
    plans: Vec<(u128, String)>,
    on_ac: bool,
    energy_saver: bool,
    battery: Option<u8>,
    health: Option<u8>,
    details: Option<bios::Battery>,
    speaker: Option<audio::Endpoint>,
    speaker_swap: Option<bool>,
    mic: Option<audio::Endpoint>,
    noise: Option<u8>,
    brightness: Option<u8>,
    hdr: Option<bool>,
    gestures: Option<bool>,
    switches: BiosSwitches,
    sound: OutputSound,
}

/// What DTS does to one speaker or headphones.
#[derive(Clone)]
struct OutputSound {
    output: String,
    sound: Option<dts::Sound>,
}

impl OutputSound {
    fn read(output: String, equaliser: bool) -> Self {
        let sound = dts::read(&output, equaliser).ok().flatten();
        Self { output, sound }
    }

    fn preset(&self) -> Option<u8> {
        self.sound.as_ref()?.preset
    }
}

/// Parts of the state that are slow to read, if they are known already.
#[derive(Clone, Default)]
struct Known {
    switches: Option<BiosSwitches>,
    sound: Option<OutputSound>,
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
        changes.extend(self.sound.preset().map(Change::Preset));
        changes.extend(self.noise.map(Change::Noise));
        changes.extend(self.brightness.map(Change::Brightness));
        changes.extend(self.hdr.map(Change::Hdr));
        changes.extend(self.gestures.map(Change::Gestures));
        changes.extend(self.switches.fan.map(Change::FanAlwaysOn));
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

fn read(bios: Option<&bios::Bios>, known: Known) -> State {
    let speaker = audio::read(false).ok();
    let output = speaker.as_ref().map_or("", |e| &e.current);
    // Windows may have moved to another output since.
    let sound = known.sound.filter(|sound| sound.output == output);
    let sound = sound.unwrap_or_else(|| OutputSound::read(output.to_owned(), true));
    let mic = audio::read(true).ok();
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
        energy_saver: power.SystemStatusFlag == 1,
        battery,
        health: battery_health(),
        details: bios.and_then(|b| b.battery()),
        speaker,
        speaker_swap: speaker_swap::read().ok(),
        noise: mic.as_ref().and_then(|e| noise::read(&e.current)),
        mic,
        brightness: display::brightness().ok(),
        hdr: display::hdr(),
        gestures: touchpad::gestures().ok(),
        switches: known.switches.unwrap_or_else(BiosSwitches::read),
        sound,
    }
}

/// Without the equaliser, which is not part of a profile.
fn read_for_profile(bios: Option<&bios::Bios>) -> State {
    let output = audio::current(false).unwrap_or_default();
    let known = Known {
        switches: None,
        sound: Some(OutputSound::read(output, false)),
    };
    read(bios, known)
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
            audio::set_default(*mic, id).map_err(text)
        }
        Change::Volume { mic, .. } | Change::Mute { mic, .. } => {
            set_on_device(&audio::current(*mic).map_err(text)?, change)
        }
        Change::Preset(_) | Change::Equaliser { .. } => {
            set_on_device(&audio::current(false).map_err(text)?, change)
        }
        Change::Noise(_) => set_on_device(&audio::current(true).map_err(text)?, change),
        Change::SpeakerSwap(on) => speaker_swap::set(*on),
        Change::Brightness(percent) => display::set_brightness(*percent).map_err(text),
        Change::Hdr(on) => display::set_hdr(*on).map_err(text),
        Change::Gestures(on) => touchpad::set_gestures(*on).map_err(text),
        Change::FanAlwaysOn(on) => BiosSwitch::FanAlwaysOn.write(*on).map_err(text),
        Change::BatteryExtender(on) => BiosSwitch::BatteryExtender.write(*on).map_err(text),
    }
}

/// For what each audio device keeps for itself; does nothing for other changes.
fn set_on_device(device: &str, change: &Change) -> Result<(), String> {
    let text = |err: windows::core::Error| format!("Could not change that setting: {err}");
    match change {
        Change::Volume { percent, .. } => audio::set_volume(device, *percent).map_err(text),
        Change::Mute { muted, .. } => audio::set_mute(device, *muted).map_err(text),
        Change::Preset(preset) => dts::set_preset(device, *preset),
        Change::Noise(mode) => noise::set(device, *mode),
        Change::Equaliser { preset, on, gains } => {
            let (on, gains) = (*on, *gains);
            dts::set_equaliser(device, *preset, &dts::Equaliser { on, gains })
        }
        _ => Ok(()),
    }
}

/// Skips what is in `current`, the settings this PC has now, so profiles apply
/// quietly. Reading everything takes a while, so that is done once, by the caller.
/// Returns what is in effect now, and what went wrong.
fn apply_all(
    bios: Option<&bios::Bios>,
    changes: &[Change],
    mut current: Vec<Change>,
) -> (Vec<Change>, Vec<String>) {
    let mut failed = Vec::new();
    let mut missing: Vec<&Change> = Vec::new();
    let mut done = Vec::new();
    for change in changes {
        // The volume of an audio device that is not there is not for another one.
        if missing.iter().any(|device| device.unsettles(change)) {
            continue;
        }
        if current.contains(change) {
            done.push(change.clone());
            continue;
        }
        current.retain(|old| !change.unsettles(old));
        if let Err(err) = apply(bios, change) {
            failed.push(err);
            if matches!(change, Change::Device { .. }) {
                missing.push(change);
            }
        } else {
            done.push(change.clone());
        }
    }
    (done, failed)
}

/// A per-app profile in effect, and what to put back afterwards.
struct Active {
    profile: Profile,
    /// Everything but the power mode and what each audio device keeps for itself.
    before: Vec<Change>,
    /// Windows keeps one for battery and one for plugged in, in this order.
    power_modes: [Option<modes::Overlay>; 2],
    /// Volume, mute, preset and noise reduction, with the id of the audio device they belong to.
    levels: Vec<(String, Change)>,
    /// The devices for calls, for each side whose device the profile sets.
    calls: Vec<(bool, String)>,
}

impl Active {
    /// For the power source in use. The first call for each source counts.
    fn remember_power_mode(&mut self) {
        for ac in [false, true] {
            if let Ok(overlay) = bios::power_mode_for(ac) {
                self.power_modes[usize::from(ac)].get_or_insert(overlay);
            }
        }
    }
}

/// What `changes` will overwrite of what the audio devices it uses keep for themselves.
fn levels(state: &State, changes: &[Change]) -> Vec<(String, Change)> {
    let mut levels = Vec::new();
    for (mic, endpoint) in [(false, &state.speaker), (true, &state.mic)] {
        let chosen = changes.iter().find_map(|change| match change {
            Change::Device { mic: side, id } if *side == mic => Some(id),
            _ => None,
        });
        let Some(device) = chosen.or(endpoint.as_ref().map(|e| &e.current)) else {
            continue;
        };
        let Ok((percent, muted)) = audio::level(device) else {
            continue; // not connected
        };
        let mut current = vec![Change::Volume { mic, percent }, Change::Mute { mic, muted }];
        if !mic && changes.iter().any(|c| matches!(c, Change::Preset(_))) {
            let preset = if *device == state.sound.output {
                state.sound.preset()
            } else {
                OutputSound::read(device.clone(), false).preset()
            };
            current.extend(preset.map(Change::Preset));
        }
        if mic && changes.iter().any(|c| matches!(c, Change::Noise(_))) {
            current.extend(noise::read(device).map(Change::Noise));
        }
        for old in current {
            if changes
                .iter()
                .any(|new| *new != old && new.overwrites(&old))
            {
                levels.push((device.clone(), old));
            }
        }
    }
    levels
}

fn enter(bios: Option<&bios::Bios>, profile: Profile) -> (Active, Vec<String>) {
    let state = read_for_profile(bios);
    let mut current = state.snapshot();
    current.extend(state.switches.extender.map(Change::BatteryExtender));
    let mut before = settings::altered(&current, &profile.changes);
    before.retain(|old| !matches!(old, Change::PowerMode(_)) && old.of_device().is_none());
    let moves_power_mode = profile
        .changes
        .iter()
        .any(|new| !current.contains(new) && new.unsettles(&Change::PowerMode(0)));
    let mut active = Active {
        levels: levels(&state, &profile.changes),
        calls: before
            .iter()
            .filter_map(|old| match old {
                Change::Device { mic, .. } => Some((*mic, audio::calls(*mic).ok()?)),
                _ => None,
            })
            .collect(),
        profile,
        before,
        power_modes: [None; 2],
    };
    if moves_power_mode {
        active.remember_power_mode();
    }
    let (done, errors) = apply_all(bios, &active.profile.changes, current);
    active.before.retain(|old| {
        !matches!(old, Change::Device { .. }) || done.iter().any(|new| new.overwrites(old))
    });
    (active, errors)
}

fn leave(bios: Option<&bios::Bios>, active: &mut Option<Active>) -> Vec<String> {
    let Some(active) = active.take() else {
        return Vec::new();
    };
    let (_, mut errors) = apply_all(bios, &active.before, Vec::new());
    for (mic, calls) in active.calls {
        // Not if the device was since chosen by hand, or never changed.
        let device = |old: &Change| matches!(old, Change::Device { mic: side, .. } if *side == mic);
        if active.before.iter().any(device) && audio::calls(mic).ok().as_ref() != Some(&calls) {
            let _ = audio::set_calls(&calls);
        }
    }
    // After the HP mode, which moves the power mode.
    for (ac, overlay) in [false, true].into_iter().zip(active.power_modes) {
        let Some(overlay) = overlay else { continue };
        if let Err(err) = bios::set_power_mode_for(ac, overlay) {
            errors.push(format!("Could not put the Windows power mode back: {err}"));
        }
    }
    for (device, level) in &active.levels {
        // Fails when the device was unplugged. It then keeps the profile's level.
        let _ = set_on_device(device, level);
    }
    errors
}

/// `None` while Windows does not know, for example just after waking up.
fn on_ac() -> Option<bool> {
    let mut power = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut power) }.ok()?;
    match power.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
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
    /// The first known power source is applied on the first tick, then later changes.
    fn new() -> Self {
        Self {
            on_ac: None,
            active: None,
            seen: None,
            focused: None,
        }
    }

    /// What was changed by hand, just now, stays after the app loses the focus.
    fn keep(&mut self, changes: &[Change]) {
        let Some(active) = &mut self.active else {
            return;
        };
        active
            .before
            .retain(|old| !changes.iter().any(|new| new.overwrites(old)));
        for new in changes {
            match new {
                // Putting the power plan back may move the brightness.
                Change::Brightness(_) if active.before.iter().any(|old| old.unsettles(new)) => {
                    active.before.push(new.clone());
                }
                Change::Mode(_) | Change::PowerMode(_) => {
                    if let Ok((ac, overlay)) = bios::power_mode() {
                        if let Some(old) = &mut active.power_modes[usize::from(ac)] {
                            *old = overlay;
                        }
                    }
                }
                _ => {
                    let device = new.of_device().map(audio::current);
                    if let Some(Ok(device)) = device {
                        active
                            .levels
                            .retain(|(id, old)| *id != device || !new.overwrites(old));
                    }
                }
            }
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
        } else if self.active.is_some() {
            // HorsePower has the focus. That counts as leaving an app only once it has closed.
            let open = foreground::windowed();
            if self.focused.as_ref().is_some_and(|app| !open.contains(app)) {
                self.seen = None;
                self.focused = None;
            }
        }
        let now = on_ac();
        let previous = self.on_ac;
        let moved = now.is_some() && previous.is_some() && now != previous;
        // Sign-in and a newly started switcher have no previous source yet.
        let started = previous.is_none() && now.is_some();
        self.on_ac = now.or(self.on_ac);
        if moved {
            if let Some(active) = &mut self.active {
                active.remember_power_mode();
            }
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
        // The first known source, and later plug or unplug, apply that profile.
        if started || moved {
            let power = now.map(When::power);
            if let Some(profile) = saved.iter().find(|p| Some(p.when) == power) {
                // Underneath an app profile, so leaving the app keeps the power one.
                let app = self.active.as_ref().map(|a| a.profile.clone());
                errors.extend(leave(bios, &mut self.active));
                let current = read_for_profile(bios).snapshot();
                errors.extend(apply_all(bios, &profile.changes, current).1);
                if let Some(app) = app {
                    let (entered, error) = enter(bios, app);
                    self.active = Some(entered);
                    errors.extend(error);
                }
                switched = true;
            } else if moved {
                if let Some(active) = &self.active {
                    // Its power mode has only been set for the other source.
                    let mode = active.profile.changes.iter();
                    let mode: Vec<_> = mode
                        .filter(|change| matches!(change, Change::PowerMode(_)))
                        .cloned()
                        .collect();
                    errors.extend(apply_all(bios, &mode, Vec::new()).1);
                    switched = true;
                }
            }
        }
        switched
    }
}

/// Starts this same exe with this process's rights and nothing of the user's
/// environment.
fn start(argument: Option<&str>) -> Option<()> {
    let exe = std::env::current_exe().ok()?;
    Command::new(&exe)
        .args(argument)
        .current_dir(exe.parent()?)
        .env_clear()
        .envs(environment::clean()?)
        .spawn()
        .ok()
        .map(drop)
}

/// Opens the window, or brings it to the front. For the tray icon.
fn open_window() {
    if !foreground::show_other_instance() {
        let _ = start(None);
    }
}

/// No window but the tray icon. Ends when Exit is chosen there, or with a window
/// that does not close to the tray.
fn background(at_sign_in: bool) {
    // The check needs the window, so nothing runs before that has been opened.
    if !options::compatible_for_this_bios() {
        // The check needs the window. Open it so a version or BIOS change is not silent.
        open_window();
        return;
    }
    let Some((_only, false)) = instance::Named::create(instance::BACKGROUND) else {
        return;
    };
    if at_sign_in && !options::read().start_minimised {
        open_window();
    }
    let (running, stopped) = channel::<()>();
    let switcher = std::thread::spawn(move || switch_profiles(stopped));
    let _ = tray::run();
    drop(running);
    let _ = switcher.join();
}

/// Switches profiles while no HorsePower window is open. Without an automatic
/// profile it only looks at the profile list now and then.
fn switch_profiles(stopped: Receiver<()>) {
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
                let mut errors = Vec::new();
                switcher.get_or_insert_with(Switcher::new).tick(
                    bios.as_ref(),
                    &saved,
                    &mut errors,
                );
                let _ = options::set_switch_error((!errors.is_empty()).then(|| errors.join("\n")).as_deref());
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
        if stopped.recv_timeout(pause) == Err(RecvTimeoutError::Disconnected) {
            break;
        }
    }
    if let Some(mut done) = switcher {
        leave(bios.as_ref(), &mut done.active);
    }
}

/// The settings now. If anything was changed since the last one, also what went wrong.
type Update = (State, Option<Vec<String>>);

/// Hardware calls take a moment, so they stay off the window's thread.
fn worker(commands: Receiver<Vec<Change>>, states: Sender<Update>, window: egui::Context) {
    let send = |state, errors| {
        let _ = states.send((state, errors));
        window.request_repaint();
    };
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() };
    let bios = com.ok().and_then(|()| bios::Bios::connect().ok());
    let bios = bios.as_ref();
    // Not ours until the background process has put its own changes back.
    let mut switching = instance::Switching::new();
    let mut settled = switching.as_mut().is_some_and(|s| s.acquire());
    let mut state = read(bios, Known::default());
    let known_from = |state: &State| Known {
        switches: Some(state.switches.clone()),
        sound: Some(state.sound.clone()),
    };
    let mut last = known_from(&state);
    send(state.clone(), None);
    let mut read_at = Instant::now();
    let mut switcher: Option<Switcher> = None;
    loop {
        let mut changes = match commands.recv_timeout(Duration::from_secs(1)) {
            Ok(changes) => changes,
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(switcher) = &mut switcher {
                    leave(bios, &mut switcher.active);
                }
                return;
            }
        };
        while let Ok(more) = commands.try_recv() {
            changes.extend(more);
        }
        changes = latest_live(changes);
        // Only a change made here is expected to move these.
        let mut known = last.clone();
        if changes.iter().any(Change::in_bios) || last.switches == Some(BiosSwitches::default()) {
            known.switches = None;
        }
        let in_sound =
            |change: &Change| matches!(change, Change::Preset(_) | Change::Equaliser { .. });
        if changes.iter().any(in_sound) {
            known.sound = None;
        }
        // Live slider writes must not wait for a full re-read of the PC.
        let live = !changes.is_empty() && changes.iter().all(live_change);
        if live {
            let mut errors = Vec::new();
            for change in &changes {
                let result = match change {
                    Change::Brightness(percent) => display::set_brightness_now(*percent)
                        .map_err(|err| format!("Could not change that setting: {err}")),
                    _ => apply(bios, change),
                };
                if let Err(err) = result {
                    errors.push(err);
                }
            }
            apply_live(&mut state, &changes);
            send(state.clone(), (!errors.is_empty()).then_some(errors));
            continue;
        }
        let current = if changes.len() > 1 {
            read(bios, known.clone()).snapshot()
        } else {
            Vec::new()
        };
        let (done, mut errors) = apply_all(bios, &changes, current);
        let mut switched = false;
        if switching.as_mut().is_some_and(|s| s.acquire()) {
            let switcher = switcher.get_or_insert_with(Switcher::new);
            switcher.keep(&done);
            let saved = profiles::list().unwrap_or_default();
            switched = switcher.tick(bios, &saved, &mut errors);
            // What was read before may still have been the background process's.
            switched |= !std::mem::replace(&mut settled, true);
        }
        // Re-read every few seconds so changes made elsewhere show up.
        if changes.is_empty() && !switched && read_at.elapsed() < Duration::from_secs(3) {
            continue;
        }
        if switched {
            known = Known::default();
        }
        state = read(bios, known);
        last = known_from(&state);
        read_at = Instant::now();
        send(
            state.clone(),
            (!errors.is_empty() || switched && changes.is_empty()).then_some(errors),
        );
    }
}

fn live_change(change: &Change) -> bool {
    matches!(change, Change::Brightness(_) | Change::Volume { .. })
}

/// Keep only the latest brightness and volume while a slider is dragged.
fn latest_live(changes: Vec<Change>) -> Vec<Change> {
    let mut kept = Vec::new();
    for change in changes {
        if let Some(index) = kept.iter().position(|old| match (&change, old) {
            (Change::Brightness(_), Change::Brightness(_)) => true,
            (Change::Volume { mic: a, .. }, Change::Volume { mic: b, .. }) => a == b,
            _ => false,
        }) {
            kept[index] = change;
        } else {
            kept.push(change);
        }
    }
    kept
}

fn apply_live(state: &mut State, changes: &[Change]) {
    for change in changes {
        match change {
            Change::Brightness(percent) => state.brightness = Some(*percent),
            Change::Volume { mic, percent } => {
                let endpoint = if *mic { &mut state.mic } else { &mut state.speaker };
                if let Some(endpoint) = endpoint {
                    endpoint.volume = *percent;
                }
            }
            _ => {}
        }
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
    HpSoftware,
    Settings,
}

impl Tab {
    const ALL: [Self; 9] = [
        Self::Performance,
        Self::Audio,
        Self::Display,
        Self::Battery,
        Self::Profiles,
        Self::Device,
        Self::Support,
        Self::HpSoftware,
        Self::Settings,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Performance => "Performance",
            Self::Audio => "Audio",
            Self::Display => "Display",
            Self::Battery => "Battery",
            Self::Profiles => "Profiles",
            Self::Device => "Device",
            Self::Support => "Support",
            Self::HpSoftware => "HP software",
            Self::Settings => "Settings",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Performance => icon::SPEED,
            Self::Audio => icon::SPEAKER,
            Self::Display => icon::SCREEN,
            Self::Battery => icon::BATTERY,
            Self::Profiles => icon::SLIDERS,
            Self::Device => icon::LAPTOP,
            Self::Support => icon::HELP,
            Self::HpSoftware => icon::POWER,
            Self::Settings => icon::GEAR,
        }
    }
}

struct App {
    commands: Sender<Vec<Change>>,
    states: Receiver<Update>,
    state: Option<State>,
    error: Option<String>,
    logo: Option<egui::TextureHandle>,
    notebook: Option<egui::TextureHandle>,
    tab: Option<Tab>,
    name: String,
    when: When,
    app: Option<String>,
    saved: Vec<Profile>,
    worker: Option<JoinHandle<()>>,
    /// Present while background windows are dimmed.
    dimmer: Option<dim::Dim>,
    external_displays: external_display::Controls,
    hp_software: hp_software::Controls,
    /// The microphone mode to go back to when noise reduction is turned on again.
    mic_mode: u8,
    device_reader: Receiver<Vec<device::Section>>,
    device: Vec<device::Section>,
    options: options::Options,
    /// `None` where HorsePower is not installed.
    starts_with_windows: Option<bool>,
    /// Closing now leaves HorsePower in the tray.
    to_tray: bool,
    updates: update::Updates,
    /// An update is in place; closing now starts it.
    restart: bool,
    /// The What's new popup is open.
    show_notes: bool,
    /// The dedicated update window is open.
    show_setup: bool,
}

/// Split GitHub notes into titled cards. A body with no headings stays one card.
fn notes_sections(body: &str) -> Vec<(String, String)> {
    let mut sections = Vec::new();
    let mut title = String::new();
    let mut lines = Vec::new();
    let flush = |title: &mut String, lines: &mut Vec<String>, sections: &mut Vec<(String, String)>| {
        let text = notes_text(&lines.join("\n"));
        if !title.is_empty() || !text.is_empty() {
            sections.push((title.clone(), text));
        }
        title.clear();
        lines.clear();
    };
    for line in body.lines() {
        if let Some(heading) = line.trim().strip_prefix('#') {
            flush(&mut title, &mut lines, &mut sections);
            title = heading.trim_start_matches('#').trim().to_owned();
        } else {
            lines.push(line.to_owned());
        }
    }
    flush(&mut title, &mut lines, &mut sections);
    sections
}

/// Release notes as plain text: drop the markup GitHub uses, keep the words.
fn notes_text(body: &str) -> String {
    body.lines()
        .map(|line| {
            let line = line.trim_end();
            let line = line.strip_prefix("> ").unwrap_or(line);
            let line = line.trim_start_matches('#').trim_start();
            line.replace("**", "").replace('`', "")
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// A row that opens a page or tool; hidden when this PC does not have it.
fn open_row(rows: &mut Rows, label: &str, target: Target, error: &mut Option<String>) {
    if links::available(target) && rows.link(label, icon::LINK) {
        *error = links::open(target).err();
    }
}

/// A card with one button that opens a tool, if this PC has it.
fn open_card(
    ui: &mut egui::Ui,
    [title, text, button]: [&str; 3],
    target: Target,
    error: &mut Option<String>,
) {
    if links::available(target) && card(ui, title, text, button) {
        *error = links::open(target).err();
    }
}

fn audio_rows(
    rows: &mut Rows,
    mic: bool,
    endpoint: &mut Option<audio::Endpoint>,
    out: &mut Vec<Change>,
) {
    let Some(e) = endpoint else { return };
    let (title, icons) = if mic {
        ("Input", (icon::MICROPHONE_OFF, icon::MICROPHONE))
    } else {
        ("Output", (icon::SPEAKER_LOW, icon::SPEAKER))
    };
    rows.section(title);
    let current = e.devices.iter().find(|(id, _)| *id == e.current);
    let current = current.map_or("", |(_, name)| name.as_str());
    rows.list("Source", "", 340.0, current, |ui| {
        for (id, name) in &e.devices {
            if ui.selectable_label(*id == e.current, name).clicked() && *id != e.current {
                let id = id.clone();
                out.push(Change::Device { mic, id });
            }
        }
    });
    let percent = rows.slider("Volume", icons, &mut e.volume);
    out.extend(percent.map(|percent| Change::Volume { mic, percent }));
    let muted = rows.switch("Mute", "", Some(e.muted));
    out.extend(muted.map(|muted| Change::Mute { mic, muted }));
}

/// myHP offers the last ones for headphones only.
fn presets(headphones: bool) -> &'static [&'static str] {
    if headphones {
        &dts::PRESETS
    } else {
        &dts::PRESETS[..dts::SPEAKER_PRESETS]
    }
}

/// The DTS presets and equaliser of the speakers; hidden where DTS is not used.
fn sound_rows(
    rows: &mut Rows,
    headphones: bool,
    sound: &mut Option<dts::Sound>,
    out: &mut Vec<Change>,
) {
    let Some(sound) = sound else { return };
    let names = (0..).zip(presets(headphones).iter().copied());
    let chosen = rows.choices("Sound preset (DTS)", names, sound.preset);
    out.extend(chosen.map(Change::Preset));
    let (Some(preset), Some(equaliser)) = (sound.preset, &mut sound.equaliser) else {
        return;
    };
    if !rows.expander("Equalizer") {
        return;
    }
    let hint = "Each sound preset has its own equalizer.";
    let on = rows.switch("Use the equalizer", hint, Some(equaliser.on));
    equaliser.on = on.unwrap_or(equaliser.on);
    let moved = rows.full(|ui| bands(ui, &mut equaliser.gains));
    // A band does nothing while the equaliser is off.
    equaliser.on |= moved;
    if moved || on.is_some() {
        out.push(Change::Equaliser {
            preset,
            on: equaliser.on,
            gains: equaliser.gains,
        });
    }
}

/// `true` when one was moved, including a throttled live drag.
fn bands(ui: &mut egui::Ui, gains: &mut [i8; dts::BANDS.len()]) -> bool {
    let mut moved = false;
    ui.columns(gains.len(), |columns| {
        for ((ui, gain), hertz) in columns.iter_mut().zip(gains).zip(dts::BANDS) {
            ui.vertical_centered(|ui| {
                ui.small(match *gain {
                    0 => "0".to_owned(),
                    gain => format!("{:+.1}", f32::from(gain) / 10.0),
                });
                let range = -dts::GAIN_LIMIT..=dts::GAIN_LIMIT;
                let slider = egui::Slider::new(gain, range).vertical().show_value(false);
                let response = ui.add(slider);
                moved |= preview_every(ui, &response, Duration::from_millis(120));
                ui.small(if hertz < 1000 {
                    hertz.to_string()
                } else {
                    format!("{}k", hertz / 1000)
                });
            });
        }
    });
    moved
}

impl App {
    /// Starts reading this PC and, from then on, switching profiles.
    fn new(
        context: &egui::Context,
        logo: Option<egui::TextureHandle>,
        starts_with_windows: Option<bool>,
    ) -> Self {
        let (commands, command_queue) = channel();
        let (state_sender, states) = channel();
        let window = context.clone();
        let worker = std::thread::spawn(move || worker(command_queue, state_sender, window));
        let options = options::read();
        let (device_sender, device_reader) = channel();
        let window = context.clone();
        std::thread::spawn(move || {
            let _ = device_sender.send(device::read());
            window.request_repaint();
        });
        Self {
            commands,
            states,
            state: None,
            error: options::switch_error(),
            logo,
            notebook: eframe::icon_data::from_png_bytes(include_bytes!(
                "../assets/notebook-hero.png"
            ))
            .ok()
            .map(|hero| {
                let pixels = egui::ColorImage::from_rgba_unmultiplied(
                    [hero.width as usize, hero.height as usize],
                    &hero.rgba,
                );
                context.load_texture("notebook-hero", pixels, egui::TextureOptions::LINEAR)
            }),
            tab: None,
            name: String::new(),
            when: When::Manual,
            app: None,
            saved: profiles::list().unwrap_or_default(),
            worker: Some(worker),
            dimmer: None,
            external_displays: external_display::Controls::new(context.clone()),
            hp_software: hp_software::Controls::new(context.clone()),
            mic_mode: noise::MODES[0].0,
            device_reader,
            device: Vec::new(),
            options,
            starts_with_windows,
            to_tray: false,
            updates: update::Updates::new(
                context.clone(),
                options.check_for_updates,
                options.update_channel,
                options::channel_chosen(),
            ),
            restart: false,
            show_notes: false,
            show_setup: false,
        }
    }

    /// The page to go to, if a button there was clicked.
    fn navigation(&self, ui: &mut egui::Ui) -> Option<Option<Tab>> {
        let mut go = None;
        egui::Panel::top("horsepower_navigation")
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(BACKGROUND).inner_margin(12.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if self.tab.is_some() {
                        let button = pill(icon::BACK).min_size(egui::vec2(34.0, 34.0));
                        if ui.add(button).on_hover_text("Back").clicked() {
                            go = Some(None);
                        }
                    }
                    if let Some(logo) = &self.logo {
                        ui.add(egui::Image::new((logo.id(), egui::vec2(28.0, 28.0))));
                    }
                    let name = egui::RichText::new("HorsePower").size(17.0).strong();
                    ui.label(name);
                    let right = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(right, |ui| {
                        if self.tab.is_some() {
                            self.power_status(ui);
                        } else if self.updates.available() {
                            // The tile with the badge can be below the edge of the window.
                            let text = egui::RichText::new("Update available");
                            let button = pill(text.color(egui::Color32::WHITE)).fill(BADGE);
                            if ui.add(button).clicked() {
                                go = Some(Some(Tab::Settings));
                            }
                        }
                    });
                });
            });
        go
    }

    fn power_status(&self, ui: &mut egui::Ui) {
        let text = match &self.state {
            None => "Reading this PC...".to_owned(),
            Some(state) => {
                let (sign, source) = if state.on_ac {
                    (icon::CHARGING, "plugged in")
                } else {
                    (icon::BATTERY, "on battery")
                };
                match state.battery {
                    Some(percent) => format!("{sign}  {percent}%, {source}"),
                    None => format!("{sign}  {source}"),
                }
            }
        };
        egui::Frame::new()
            .stroke(egui::Stroke::new(1.0, MUTED))
            .corner_radius(14.0)
            .inner_margin(egui::Margin::symmetric(12, 4))
            .show(ui, |ui| ui.label(egui::RichText::new(text).color(SAND)));
    }

    /// The small line on a tile.
    fn summary(&self, tab: Tab) -> String {
        let Some(state) = &self.state else {
            return String::new();
        };
        match tab {
            Tab::Performance => state.mode.map(modes::name).unwrap_or_default().to_owned(),
            Tab::Audio => match &state.speaker {
                Some(e) if e.muted => "Muted".to_owned(),
                Some(e) => format!("Volume {}%", e.volume),
                None => String::new(),
            },
            Tab::Display => state
                .brightness
                .map_or(String::new(), |percent| format!("Brightness {percent}%")),
            Tab::Battery => state
                .health
                .map_or(String::new(), |percent| format!("Health {percent}%")),
            Tab::Profiles => match self.saved.len() {
                0 => "None saved".to_owned(),
                count => format!("{count} saved"),
            },
            Tab::Device => "About this PC".to_owned(),
            Tab::Support => "Diagnostics and help".to_owned(),
            Tab::HpSoftware => "Stop it and free memory".to_owned(),
            Tab::Settings if self.updates.available() => "Update available".to_owned(),
            Tab::Settings => "Startup, tray and updates".to_owned(),
        }
    }

    fn dashboard(&mut self, ui: &mut egui::Ui) {
        let height = 210.0;
        ui.allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
            ui.columns_const(|[summary, visual]| {
                // Not in the column itself, which would stretch a wrapped line.
                summary.vertical(|ui| {
                    ui.add_space(36.0);
                    ui.label(egui::RichText::new("My Notebook").size(36.0).strong());
                    let mut facts = self.device.iter().flat_map(|section| &section.rows);
                    if let Some((_, model)) = facts.find(|(label, _)| label == "Model") {
                        ui.label(egui::RichText::new(model).size(16.0).color(ACCENT));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| self.power_status(ui));
                });
                if let Some(image) = &self.notebook {
                    visual.vertical_centered(|ui| {
                        let bounds = egui::vec2(ui.available_width(), height);
                        let size = image.resolution_vec2();
                        ui.add(egui::Image::new((image.id(), size)).max_size(bounds));
                    });
                }
            });
        });
        ui.add_space(8.0);
        for row in Tab::ALL.chunks(2) {
            ui.columns_const(|cells: &mut [egui::Ui; 2]| {
                for (cell, &tab) in cells.iter_mut().zip(row) {
                    let badge = tab == Tab::Settings && self.updates.available();
                    if tile(cell, tab.label(), &self.summary(tab), tab.icon(), badge) {
                        self.tab = Some(tab);
                        cell.ctx().request_repaint();
                    }
                }
            });
        }
    }

    fn performance_tab(&mut self, ui: &mut egui::Ui, out: &mut Vec<Change>) {
        let Some(state) = &self.state else { return };
        panel(ui, "Performance", |rows| {
            if state.energy_saver {
                rows.full(|ui| {
                    ui.label("Energy saver is on. Turn it off to use the settings below in full.");
                });
                open_row(rows, "Energy saver settings", ENERGY_SAVER, &mut self.error);
            }
            if !state.profiles.is_empty() {
                let names = state.profiles.iter().map(|&mode| (mode, modes::name(mode)));
                let chosen = rows.choices("HP thermal profile", names, state.mode);
                out.extend(chosen.map(Change::Mode));
            }
            let fan = rows.switch("Fan always on", "A BIOS setting.", state.switches.fan);
            out.extend(fan.map(Change::FanAlwaysOn));
            rows.section("Windows");
            let names = (0..).zip(POWER_MODES.iter().map(|overlay| overlay.name()));
            let chosen = rows.choices("Power mode", names, state.power_mode);
            out.extend(chosen.map(Change::PowerMode));
            let current = state
                .plans
                .iter()
                .find(|(plan, _)| state.plan == Some(*plan));
            let current = current.map_or("", |(_, name)| name.as_str());
            rows.list("Power plan", "", 240.0, current, |ui| {
                for (plan, name) in &state.plans {
                    let selected = state.plan == Some(*plan);
                    if ui.selectable_label(selected, name).clicked() && !selected {
                        out.push(Change::Plan(*plan));
                    }
                }
            });
        });
    }

    fn audio_tab(&mut self, ui: &mut egui::Ui, out: &mut Vec<Change>) {
        let Some(state) = &mut self.state else { return };
        let headphones = state.speaker.as_ref().is_some_and(|e| e.headphones);
        if let Some(mode) = state.noise.filter(|mode| *mode != noise::OFF) {
            self.mic_mode = mode;
        }
        panel(ui, "Audio", |rows| {
            audio_rows(rows, false, &mut state.speaker, out);
            sound_rows(rows, headphones, &mut state.sound.sound, out);
            audio_rows(rows, true, &mut state.mic, out);
            let on = state.noise.map(|mode| mode != noise::OFF);
            let hint = "Removes background noise coming from your microphone.";
            if let Some(on) = rows.switch("Noise reduction", hint, on) {
                out.push(Change::Noise(if on { self.mic_mode } else { noise::OFF }));
            }
            let mode = |wanted| move |(mode, ..): &&(u8, _, _)| Some(*mode) == wanted;
            if let Some((_, name, hint)) = noise::MODES.iter().find(mode(state.noise)) {
                rows.list("Mic mode", hint, 140.0, name, |ui| {
                    for (mode, name, hint) in noise::MODES {
                        let selected = state.noise == Some(mode);
                        let entry = ui.selectable_label(selected, name).on_hover_text(hint);
                        if entry.clicked() && !selected {
                            out.push(Change::Noise(mode));
                        }
                    }
                });
            }
            rows.end_section();
            let label = "Spatial audio in DTS Sound Unbound";
            open_row(rows, label, SPATIAL_AUDIO, &mut self.error);
            if state.speaker_swap.is_some() && rows.expander("Advanced audio settings") {
                let on = rows.switch("Speaker swap", "", state.speaker_swap);
                out.extend(on.map(Change::SpeakerSwap));
            }
        });
        let text = [
            "Check for audio issues",
            "Finds problems with the speakers and the microphone.",
            "Run audio check",
        ];
        open_card(ui, text, AUDIO_CHECK, &mut self.error);
        if restore_default(ui) {
            for (mic, endpoint, percent) in [(false, &state.speaker, 50), (true, &state.mic, 100)] {
                if endpoint.is_some() {
                    out.push(Change::Mute { mic, muted: false });
                    out.push(Change::Volume { mic, percent });
                }
            }
            out.extend(state.noise.map(|_| Change::Noise(noise::MODES[0].0)));
            if let Some(sound) = &state.sound.sound {
                // Like myHP: every equaliser flat, then the first preset.
                for (preset, _) in (0..).zip(presets(headphones)) {
                    out.push(Change::Preset(preset));
                    if sound.equaliser.is_some() {
                        out.push(Change::Equaliser {
                            preset,
                            on: false,
                            gains: [0; dts::BANDS.len()],
                        });
                    }
                }
                out.push(Change::Preset(0));
            }
        }
    }

    fn display_tab(&mut self, ui: &mut egui::Ui, out: &mut Vec<Change>) {
        self.external_displays.update(ui, &mut self.error);
        let Some(state) = &mut self.state else { return };
        panel(ui, "Display", |rows| {
            if let Some(brightness) = &mut state.brightness {
                let icons = external_display::BRIGHTNESS_ICONS;
                let percent = rows.slider("Brightness", icons, brightness);
                out.extend(percent.map(Change::Brightness));
            }
            out.extend(rows.switch("HDR", "", state.hdr).map(Change::Hdr));
            let hint = "While this window is open.";
            let dimmed = Some(self.dimmer.is_some());
            if let Some(dimmed) = rows.switch("Dim background windows", hint, dimmed) {
                self.dimmer = None;
                if dimmed {
                    match dim::start() {
                        Ok(dimmer) => self.dimmer = Some(dimmer),
                        Err(error) => self.error = Some(format!("Could not dim: {error}")),
                    }
                }
            }
            self.external_displays.show(rows);
        });
        panel(ui, "Touchpad", |rows| {
            let hint = "Swipe along the edges to change brightness and volume.";
            let on = rows.switch("Edge swipes", hint, state.gestures);
            out.extend(on.map(Change::Gestures));
            let label = "Touchpad feedback settings";
            open_row(rows, label, TOUCHPAD_SETTINGS, &mut self.error);
        });
        if restore_default(ui) {
            out.extend(state.brightness.map(|_| Change::Brightness(70)));
            out.extend(state.hdr.map(|_| Change::Hdr(false)));
            out.extend(state.gestures.map(|_| Change::Gestures(true)));
            self.dimmer = None;
        }
    }

    fn battery_tab(&mut self, ui: &mut egui::Ui, out: &mut Vec<Change>) {
        let Some(state) = &self.state else { return };
        panel(ui, "Battery", |rows| {
            if let Some(health) = state.health {
                rows.fact(
                    "Health",
                    &format!("Holds {health}% of its original capacity"),
                );
            }
            if let Some(battery) = &state.details {
                rows.fact("Temperature", &format!("{} °C", battery.celsius));
                rows.fact("Charge cycles", &battery.cycles.to_string());
            }
            let extender = state.switches.extender;
            let on = rows.switch("Adaptive Battery Extender", "A BIOS setting.", extender);
            out.extend(on.map(Change::BatteryExtender));
            if let Some(status) = &state.switches.extender_status {
                rows.fact("Extender status", status);
            }
            let Some(battery) = &state.details else {
                return;
            };
            rows.end_section();
            if !rows.expander("Advanced information") {
                return;
            }
            let charge = format!("{} mAh", battery.remaining_capacity);
            rows.fact("Charge", &charge);
            let full = format!(
                "{} mAh ({} mAh when new)",
                battery.full_capacity, battery.design_capacity
            );
            rows.fact("Full charge", &full);
            let volts = |millivolts| f32::from(millivolts) / 1000.0;
            let voltage = format!(
                "{:.2} V ({:.2} V by design)",
                volts(battery.millivolts),
                volts(battery.design_millivolts)
            );
            rows.fact("Voltage", &voltage);
            let amps = f32::from(battery.milliamps.unsigned_abs()) / 1000.0;
            let flow = match battery.milliamps {
                0 => "",
                1.. => " charging",
                _ => " discharging",
            };
            rows.fact("Current", &format!("{amps:.2} A{flow}"));
            for (label, value) in [
                ("Manufacturer", &battery.manufacturer),
                ("Serial number", &battery.serial),
                ("CT number", &battery.ct),
            ] {
                if !value.is_empty() {
                    rows.fact(label, value);
                }
            }
        });
        let text = [
            "Check your battery",
            "HP's own battery check, in myHP.",
            "Open battery check",
        ];
        open_card(ui, text, BATTERY_CHECK, &mut self.error);
    }

    fn settings_tab(&mut self, tab: Tab, ui: &mut egui::Ui, out: &mut Vec<Change>) {
        match tab {
            Tab::Performance => self.performance_tab(ui, out),
            Tab::Audio => self.audio_tab(ui, out),
            Tab::Display => self.display_tab(ui, out),
            Tab::Battery => self.battery_tab(ui, out),
            Tab::Profiles => self.profiles_tab(ui, out),
            Tab::Device => {
                if self.device.is_empty() {
                    ui.label("Reading this PC...");
                }
                for section in &self.device {
                    panel(ui, section.title, |rows| {
                        for (label, value) in &section.rows {
                            rows.fact(label, value);
                        }
                    });
                }
            }
            Tab::HpSoftware => self.hp_software.show(ui, &mut self.error),
            Tab::Settings => self.options_tab(ui),
            Tab::Support => {
                for (title, entries) in [
                    ("Diagnostics", DIAGNOSTICS),
                    ("HP support", SUPPORT),
                    ("Privacy", PRIVACY),
                ] {
                    panel(ui, title, |rows| {
                        for &(label, target) in entries {
                            open_row(rows, label, target, &mut self.error);
                        }
                    });
                }
            }
        }
    }

    fn options_tab(&mut self, ui: &mut egui::Ui) {
        let mut options = self.options;
        panel(ui, "Settings", |rows| {
            let hint = "Starts HorsePower when you sign in.";
            if let Some(on) = rows.switch("Start with Windows", hint, self.starts_with_windows) {
                match options::set_start_with_windows(on) {
                    Ok(()) => self.starts_with_windows = Some(on),
                    Err(err) => self.error = Some(format!("Could not change that: {err}")),
                }
            }
            let mut option = |label, hint, on: &mut bool| {
                *on = rows.switch(label, hint, Some(*on)).unwrap_or(*on);
            };
            if self.starts_with_windows == Some(true) {
                let hint = "Only the tray icon at sign-in, without this window.";
                option("Start minimized", hint, &mut options.start_minimised);
            }
            let hint = "Closing this window leaves HorsePower in the tray, where it takes little \
                        memory and automatic profiles still work. Otherwise closing ends it.";
            option("Close to tray", hint, &mut options.close_to_tray);
            let hint = "Minimizing this window closes it to the tray.";
            option("Minimize to tray", hint, &mut options.minimise_to_tray);
        });
        panel(ui, "Updates", |rows| {
            rows.fact("This version", update::VERSION);
            let hint = "Asks GitHub for a newer HorsePower each time this window opens. It is \
                        never installed without a click.";
            let on = rows.switch("Check for updates", hint, Some(options.check_for_updates));
            options.check_for_updates = on.unwrap_or(options.check_for_updates);
            let hint = "Stable offers full GitHub releases. Pre / nightly also offers alpha, beta, and other pre-releases.";
            rows.full(|ui| {
                ui.label("Update channel");
                ui.horizontal(|ui| {
                    for channel in [options::Channel::Stable, options::Channel::Nightly] {
                        if ui
                            .selectable_label(options.update_channel == channel, channel.label())
                            .on_hover_text(hint)
                            .clicked()
                        {
                            options.update_channel = channel;
                        }
                    }
                });
            });
            self.update_row(rows);
            let hint = "Runs the first-run feature check again the next time HorsePower opens.";
            if rows.full(|ui| ui.add(pill("Check this PC again")).on_hover_text(hint).clicked()) {
                let _ = options::clear_compatible();
                self.error = Some(
                    "Close this window and open HorsePower again to check this PC. Opening it from the tray is enough."
                        .to_owned(),
                );
            }
        });
        if options != self.options {
            let channel_changed = options.update_channel != self.options.update_channel;
            match options::write(options) {
                Ok(()) => {
                    if channel_changed {
                        let _ = options::set_update_channel(options.update_channel, true);
                        self.updates.set_channel(options.update_channel);
                    }
                    self.options = options;
                }
                Err(err) => self.error = Some(format!("Could not save that: {err}")),
            }
        }
    }

    fn update_row(&mut self, rows: &mut Rows) {
        use update::State;
        let (text, button) = match &self.updates.state {
            State::Unknown => ("Not checked yet".to_owned(), Some("Check now")),
            State::Checking => ("Checking...".to_owned(), None),
            State::Latest => ("This is the latest version".to_owned(), Some("Check now")),
            State::Available(release) => (
                format!("Version {} is available", release.name()),
                Some(if self.updates.can_install {
                    "Update now"
                } else {
                    "Open download page"
                }),
            ),
            State::Installing => ("Updating. HorsePower restarts by itself.".to_owned(), None),
            State::Installed => ("Restarting...".to_owned(), None),
            State::Failed(error) => (error.clone(), Some("Try again")),
        };
        let (clicked, news) = rows.full(|ui| {
            ui.add(egui::Label::new(text).wrap());
            ui.horizontal(|ui| {
                let clicked = match button {
                    Some(button) => ui.add(pill(button)).clicked(),
                    None => {
                        ui.spinner();
                        false
                    }
                };
                let hint = "Shows the notes of the latest version in this window.";
                let news = ui.add(pill("What's new")).on_hover_text(hint);
                (clicked, news.clicked())
            })
            .inner
        });
        if news {
            self.show_notes = true;
            if self.updates.notes.is_none() {
                self.updates.check();
            }
        }
        if !clicked {
            return;
        }
        if !self.updates.available() {
            self.updates.check();
        } else if self.updates.can_install {
            self.updates.install();
            self.show_setup = true;
        } else {
            self.error = links::open(RELEASES).err();
        }
    }

    fn setup_window(&mut self, ui: &mut egui::Ui) {
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Title("HorsePower Setup".to_owned()));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BACKGROUND).inner_margin(28.0))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(28.0);
                    if let Some(logo) = &self.logo {
                        ui.add(egui::Image::new((logo.id(), egui::vec2(72.0, 72.0))));
                    }
                    ui.add_space(18.0);
                    let heading = match &self.updates.state {
                        update::State::Installed => "Restarting HorsePower...",
                        update::State::Failed(_) => "HorsePower could not update",
                        _ => "Updating HorsePower...",
                    };
                    ui.label(egui::RichText::new(heading).size(26.0).strong());
                    ui.add_space(18.0);
                    let fraction = self.updates.step.fraction().unwrap_or(0.0);
                    ui.add(
                        egui::ProgressBar::new(fraction)
                            .desired_width(360.0)
                            .animate(self.updates.step.fraction().is_none()),
                    );
                    ui.add_space(12.0);
                    let status = match &self.updates.state {
                        update::State::Failed(error) => error.clone(),
                        update::State::Installed => "Restarting...".to_owned(),
                        _ => self.updates.step.label(),
                    };
                    ui.label(egui::RichText::new(status).color(MUTED));
                    if let update::State::Failed(_) = &self.updates.state {
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            if ui.add(pill("Try again")).clicked() {
                                if self.updates.can_install {
                                    self.updates.install();
                                } else {
                                    self.updates.check();
                                }
                            }
                            if ui.add(pill("Close")).clicked() {
                                self.show_setup = false;
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(
                                    "HorsePower".to_owned(),
                                ));
                            }
                        });
                    }
                });
            });
    }

    fn notes_popup(&mut self, ui: &mut egui::Ui) {
        let mut open = true;
        egui::Window::new("What's new")
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_size([640.0, 520.0])
            .open(&mut open)
            .frame(
                egui::Frame::window(ui.style())
                    .fill(SURFACE)
                    .corner_radius(16.0)
                    .inner_margin(20.0),
            )
            .show(ui.ctx(), |ui| {
                match &self.updates.notes {
                    Some(release) => {
                        ui.horizontal(|ui| {
                            if let Some(logo) = &self.logo {
                                ui.add(egui::Image::new((logo.id(), egui::vec2(28.0, 28.0))));
                            }
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "What's new in HorsePower {}",
                                        release.name()
                                    ))
                                    .size(20.0)
                                    .strong(),
                                );
                                if !release.published.is_empty() {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Released {}",
                                            release.published
                                        ))
                                        .color(MUTED),
                                    );
                                }
                            });
                        });
                        ui.add_space(10.0);
                        egui::ScrollArea::vertical()
                            .max_height(360.0)
                            .show(ui, |ui| {
                                let sections = notes_sections(&release.body);
                                if sections.is_empty() {
                                    ui.label(
                                        egui::RichText::new("This version has no notes.")
                                            .color(MUTED),
                                    );
                                } else {
                                    for (title, body) in sections {
                                        egui::Frame::new()
                                            .fill(RAISED)
                                            .corner_radius(12.0)
                                            .inner_margin(12.0)
                                            .show(ui, |ui| {
                                                if !title.is_empty() {
                                                    ui.label(
                                                        egui::RichText::new(title).strong(),
                                                    );
                                                }
                                                ui.add(egui::Label::new(body).wrap());
                                            });
                                        ui.add_space(8.0);
                                    }
                                }
                            });
                    }
                    None if matches!(self.updates.state, update::State::Checking) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Loading the notes...");
                        });
                    }
                    None => {
                        ui.label(
                            egui::RichText::new("The notes could not be loaded.").color(MUTED),
                        );
                    }
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add(pill("View on GitHub")).clicked() {
                        self.error = links::open(RELEASES).err();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(pill("Close")).clicked() {
                            self.show_notes = false;
                        }
                    });
                });
            });
        if !open {
            self.show_notes = false;
        }
    }

    fn profiles_tab(&mut self, ui: &mut egui::Ui, out: &mut Vec<Change>) {
        const APP: &str = "Applies while that app has the focus, then the previous settings \
                           return. Also works while HorsePower is in the tray.";
        const WHEN: &str = "One profile can be set for battery and one for plugged in.";
        let mut save = None;
        let mut new = false;
        panel(ui, "New profile", |rows| {
            let hint = "Keeps the current settings under this name.";
            rows.row("Name", hint, |ui| {
                let name = egui::TextEdit::singleline(&mut self.name)
                    .hint_text("Profile name")
                    .align(egui::Align2::LEFT_CENTER)
                    .char_limit(40);
                ui.add_sized([240.0, 30.0], name);
            });
            rows.row("While using", APP, |ui| {
                app_picker(ui, "new", &mut self.app)
            });
            rows.row("Use it", WHEN, |ui| when_picker(ui, "new", &mut self.when));
            rows.row("", "", |ui| {
                let name = self.name.trim();
                let button = ui.add_enabled(!name.is_empty(), pill("Save profile"));
                if let (true, Some(state)) = (button.clicked(), &self.state) {
                    save = Some(Profile {
                        name: name.to_owned(),
                        when: self.when,
                        app: self.app.clone(),
                        changes: state.snapshot(),
                    });
                    new = true;
                }
            });
        });
        let mut remove = None;
        for profile in &self.saved {
            panel(ui, &profile.name, |rows| {
                let mut edited = profile.clone();
                rows.fact(
                    "Includes",
                    "The settings saved with this profile. Battery extender, Speaker Swap, and the equalizer are not included.",
                );
                rows.row("While using", APP, |ui| {
                    app_picker(ui, &profile.name, &mut edited.app);
                });
                rows.row("Use it", WHEN, |ui| {
                    when_picker(ui, &profile.name, &mut edited.when);
                });
                if (&edited.app, edited.when) != (&profile.app, profile.when) {
                    save = Some(edited);
                }
                rows.row("", "", |ui| {
                    if ui.add(pill("Apply")).clicked() {
                        out.extend(profile.changes.iter().cloned());
                    }
                    if ui.add(pill("Delete")).clicked() {
                        remove = Some(profile.name.clone());
                    }
                });
            });
        }
        let result = match (save, remove) {
            (Some(profile), _) => profiles::save(&profile),
            (None, Some(name)) => profiles::delete(&name),
            (None, None) => return,
        };
        if new && result.is_ok() {
            self.name.clear();
            self.app = None;
            self.when = When::Manual;
        }
        self.error = result
            .err()
            .map(|err| format!("Could not update profiles: {err}"));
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
    /// Closing waits for the worker to put back what an app profile changed.
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.commands = channel().0;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if self.restart {
            tray::replace();
            if start(None).is_none() {
                update::undo();
            }
        } else if !self.to_tray {
            tray::close();
        } else if !instance::exists(instance::BACKGROUND) {
            let _ = start(Some("--tray"));
        }
    }

    // Also called while minimised.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let (closing, minimised) = ctx.input(|i| {
            let window = i.viewport();
            (window.close_requested(), window.minimized == Some(true))
        });
        if closing
            && matches!(
                self.updates.state,
                update::State::Installing | update::State::Installed
            )
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            return;
        }
        if closing {
            self.to_tray |= self.options.close_to_tray;
            // Putting settings back takes a moment; a new start must not find this window.
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        } else if minimised && self.options.minimise_to_tray && !self.to_tray {
            self.to_tray = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        // Do not overwrite a slider while it is being dragged or let go.
        if !ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
            while let Ok((state, errors)) = self.states.try_recv() {
                self.state = Some(state);
                if let Some(errors) = errors {
                    self.error = (!errors.is_empty()).then(|| errors.join("\n"));
                }
            }
        }
        if let Ok(device) = self.device_reader.try_recv() {
            self.device = device;
        }
        let mut changes = Vec::new();
        if self.updates.receive() {
            self.restart = true;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.options.update_channel != self.updates.channel() {
            self.options.update_channel = self.updates.channel();
            let _ = options::set_update_channel(self.options.update_channel, false);
        }
        if self.show_setup {
            return self.setup_window(ui);
        }
        let go = self.navigation(ui);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BACKGROUND)
                    .inner_margin(egui::Margin::symmetric(24, 6)),
            )
            .show(ui, |ui| {
                // Keep hardware errors visible while the controls scroll.
                if let Some(err) = self.error.clone() {
                    ui.horizontal(|ui| {
                        ui.colored_label(ui.visuals().error_fg_color, err);
                        if ui.small_button("Dismiss").clicked() {
                            let _ = options::set_switch_error(None);
                            self.error = None;
                        }
                    });
                }
                // Each page keeps its own place.
                let page = self.tab.map_or("dashboard", Tab::label);
                egui::ScrollArea::vertical()
                    .id_salt(page)
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tab {
                        Some(tab) => self.settings_tab(tab, ui, &mut changes),
                        None => self.dashboard(ui),
                    });
            });
        if self.show_notes {
            self.notes_popup(ui);
        }
        // Only now, so that a number typed just before the click still counts.
        if let Some(tab) = go {
            self.tab = tab;
            ui.ctx().request_repaint();
        }
        if !changes.is_empty() {
            self.error = None;
            if self.commands.send(changes).is_err() {
                self.error = Some("Lost the hardware connection. Restart HorsePower.".to_owned());
            }
        }
    }
}

/// What the window shows. HorsePower itself does not run, and changes nothing, until
/// this PC has passed the compatibility check once, or its warnings were accepted.
enum Stage {
    Checking(Receiver<Vec<Problem>>),
    Failed(Vec<Problem>),
    Open(Box<App>),
}

struct Gate {
    stage: Stage,
    logo: Option<egui::TextureHandle>,
    starts_with_windows: Option<bool>,
}

impl Gate {
    fn new(
        context: &egui::Context,
        logo: Option<egui::TextureHandle>,
        starts_with_windows: Option<bool>,
    ) -> Self {
        let stage = if options::compatible_for_this_bios() {
            let app = App::new(context, logo.clone(), starts_with_windows);
            Stage::Open(Box::new(app))
        } else {
            let (sender, result) = channel();
            let window = context.clone();
            std::thread::spawn(move || {
                let _ = sender.send(compatibility::check());
                window.request_repaint();
            });
            Stage::Checking(result)
        };
        Self {
            stage,
            logo,
            starts_with_windows,
        }
    }

    fn update(&mut self, context: &egui::Context) {
        let Stage::Checking(result) = &self.stage else {
            return;
        };
        let problems = match result.try_recv() {
            Ok(problems) => problems,
            Err(TryRecvError::Empty) => {
                // Also notices a check that ended without a result.
                context.request_repaint_after(Duration::from_secs(1));
                return;
            }
            Err(TryRecvError::Disconnected) => vec![Problem::unfinished()],
        };
        if problems.is_empty() {
            self.open(context);
        } else {
            self.stage = Stage::Failed(problems);
        }
    }

    fn open(&mut self, context: &egui::Context) {
        // If this cannot be saved, the check runs again next time.
        let _ = options::set_compatible();
        let app = App::new(context, self.logo.clone(), self.starts_with_windows);
        self.stage = Stage::Open(Box::new(app));
    }
}

/// Instead of the app. `true` if Continue was clicked, which is only offered while
/// nothing essential failed.
fn failed(ui: &mut egui::Ui, problems: &[Problem]) -> bool {
    let blocked = problems.iter().any(Problem::essential);
    let (title, text) = if blocked {
        (
            "This PC is not compatible",
            "HorsePower cannot be used here, because something it needs failed the check. No \
             settings were changed. The check runs again the next time you open HorsePower.",
        )
    } else {
        (
            "Some features do not work on this PC",
            "You can use HorsePower without the features below. If you continue, this is not \
             checked again.",
        )
    };
    let mut go_on = false;
    panel(ui, title, |rows| {
        rows.full(|ui| {
            ui.horizontal(|ui| {
                let colour = ui.visuals().error_fg_color;
                ui.label(egui::RichText::new(icon::WARNING).size(32.0).color(colour));
                ui.add(egui::Label::new(text).wrap());
            });
        });
        for (heading, essential) in [("Needed", true), ("Not available", false)] {
            let mut listed = problems
                .iter()
                .filter(|problem| problem.essential() == essential)
                .peekable();
            if listed.peek().is_some() {
                rows.section(heading);
                for problem in listed {
                    rows.fact(problem.feature, &problem.error);
                }
            }
        }
        rows.end_section();
        rows.full(|ui| {
            ui.horizontal(|ui| {
                go_on = !blocked && ui.add(pill("Continue")).clicked();
                if ui.add(pill("Close HorsePower")).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    });
    go_on
}

impl eframe::App for Gate {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        BACKGROUND.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, context: Option<&eframe::glow::Context>) {
        if let Stage::Open(app) = &mut self.stage {
            app.on_exit(context);
        }
    }

    fn logic(&mut self, context: &egui::Context, frame: &mut eframe::Frame) {
        self.update(context);
        if let Stage::Open(app) = &mut self.stage {
            app.logic(context, frame);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let problems = match &mut self.stage {
            Stage::Open(app) => return app.ui(ui, frame),
            Stage::Checking(_) => None,
            Stage::Failed(problems) => Some(problems),
        };
        let mut go_on = false;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BACKGROUND).inner_margin(24.0))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match problems {
                        Some(problems) => go_on = failed(ui, problems),
                        None => panel(ui, "Checking this PC", |rows| {
                            rows.full(|ui| {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label("Testing whether every feature works here. This is done once.");
                                });
                            });
                        }),
                    });
            });
        if go_on {
            self.open(ui.ctx());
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
    // From the sign-in task, from a window that closes, and from uninstall.
    for (argument, at_sign_in) in [("--background", true), ("--tray", false)] {
        if std::env::args_os().skip(1).eq([OsString::from(argument)]) {
            background(at_sign_in);
            return Ok(());
        }
    }
    if std::env::args_os().skip(1).eq([OsString::from("--restore")]) {
        if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok() {
            for error in hp_software::restore_all() {
                eprintln!("{error}");
            }
        }
        return Ok(());
    }
    // Held until exit, after the worker has put everything back.
    let start = Instant::now();
    let _open = loop {
        let open = instance::Named::create(instance::WINDOW);
        let taken = open.as_ref().is_some_and(|(_, existed)| *existed);
        if !taken || start.elapsed() > Duration::from_secs(10) {
            break open;
        }
        if foreground::show_other_instance() {
            return Ok(());
        }
        // Still opening, or closing. Let go of the name, to see when it is free.
        drop(open);
        std::thread::sleep(Duration::from_millis(100));
    };
    let icon = eframe::icon_data::from_png_bytes(LOGO).unwrap_or_default();
    let header = egui::ColorImage::from_rgba_unmultiplied(
        [icon.width as usize, icon.height as usize],
        &icon.rgba,
    );
    // wgpu presents through DXGI instead of WGL. Under GPU load the OpenGL
    // swap path can stop reaching the screen while the app keeps rendering;
    // DXGI flip-model presents do not stall that way. LowPower picks the
    // integrated GPU rather than the discrete one.
    let wgpu_setup = eframe::egui_wgpu::WgpuSetupCreateNew {
        power_preference: eframe::wgpu::PowerPreference::LowPower,
        ..eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle()
    };
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(wgpu_setup),
            ..Default::default()
        },
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon)
            .with_inner_size([780.0, 640.0])
            .with_min_inner_size([610.0, 420.0]),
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
            widgets::theme(&context.egui_ctx);
            let starts_with_windows = options::starts_with_windows();
            if let (Some(_), Ok(handle)) = (starts_with_windows, context.window_handle()) {
                if let RawWindowHandle::Win32(window) = handle.as_raw() {
                    let _ = taskbar::identify(HWND(window.hwnd.get() as *mut _));
                }
            }
            let gate = Gate::new(&context.egui_ctx, logo, starts_with_windows);
            Ok(Box::new(gate))
        }),
    )
}


