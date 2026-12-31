use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::linux::{
    audio, backlight, bioscfg, conflict, device, power, profile, saved_profiles, update,
};

const REFRESH: Duration = Duration::from_secs(3);

pub struct Snapshot {
    pub source: Option<bool>,
    pub battery: Option<power::Battery>,
    pub thermal: Result<profile::Profiles, String>,
    pub switches: Vec<bioscfg::Switch>,
    pub brightness: Option<u8>,
    pub speaker: Option<audio::Volume>,
    pub microphone: Option<audio::Volume>,
    pub diagnostics: conflict::Diagnostics,
    pub device: device::Device,
}

impl Snapshot {
    fn read() -> Self {
        Self {
            source: power::on_ac(),
            battery: power::battery(),
            thermal: profile::read(),
            switches: bioscfg::switches(),
            brightness: backlight::percent(),
            speaker: audio::volume(),
            microphone: audio::mic_volume(),
            diagnostics: conflict::inspect(),
            device: device::read(),
        }
    }
}

pub enum Command {
    Thermal(String),
    Bios(bioscfg::Switch, bool),
    Brightness(u8),
    SpeakerVolume(u8),
    SpeakerMute(bool),
    MicVolume(u8),
    MicMute(bool),
    OpenReleases,
    Save(saved_profiles::SavedProfile),
    Apply(saved_profiles::Settings),
    Delete(String),
}

impl Command {
    fn run(
        self,
        store: Result<&saved_profiles::Store, &String>,
    ) -> Result<Option<saved_profiles::Catalog>, String> {
        match self {
            Self::Thermal(name) => profile::set(&name).map(|_| None),
            Self::Bios(switch, on) => switch.set(on).map(|_| None),
            Self::Brightness(percent) => backlight::set(percent).map(|_| None),
            Self::SpeakerVolume(percent) => audio::set_volume(percent).map(|_| None),
            Self::SpeakerMute(muted) => audio::set_mute(muted).map(|_| None),
            Self::MicVolume(percent) => audio::set_mic_volume(percent).map(|_| None),
            Self::MicMute(muted) => audio::set_mic_mute(muted).map(|_| None),
            Self::OpenReleases => update::open_page().map(|()| None),
            Self::Save(profile) => store.map_err(Clone::clone)?.save(profile).map(Some),
            Self::Apply(settings) => settings.apply(true).map(|()| None),
            Self::Delete(name) => store.map_err(Clone::clone)?.delete(&name).map(Some),
        }
    }
}

pub enum Event {
    Snapshot(Box<Snapshot>),
    Catalog(Result<saved_profiles::Catalog, String>),
    CommandDone(Result<Option<saved_profiles::Catalog>, String>),
    Update(Option<String>),
}

fn send(events: &Sender<Event>, ctx: &egui::Context, event: Event) -> bool {
    if events.send(event).is_err() {
        return false;
    }
    ctx.request_repaint();
    true
}

fn run(commands: Receiver<Command>, events: Sender<Event>, ctx: egui::Context) {
    let store = saved_profiles::Store::open();
    let catalog = store
        .as_ref()
        .map_err(Clone::clone)
        .and_then(saved_profiles::Store::load);
    if !send(&events, &ctx, Event::Catalog(catalog)) {
        return;
    }
    let mut due = Instant::now();
    loop {
        if Instant::now() >= due {
            due = Instant::now() + REFRESH;
            if !send(&events, &ctx, Event::Snapshot(Box::new(Snapshot::read()))) {
                return;
            }
        }
        match commands.recv_timeout(due.saturating_duration_since(Instant::now())) {
            Ok(command) => {
                let refresh = !matches!(
                    &command,
                    Command::OpenReleases | Command::Save(_) | Command::Delete(_)
                );
                let result = command.run(store.as_ref());
                if refresh {
                    due = Instant::now() + REFRESH;
                    if !send(&events, &ctx, Event::Snapshot(Box::new(Snapshot::read()))) {
                        return;
                    }
                }
                if !send(&events, &ctx, Event::CommandDone(result)) {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

pub fn start(ctx: &egui::Context) -> (Sender<Command>, Receiver<Event>) {
    let (send_command, commands) = mpsc::channel();
    let (events, receive) = mpsc::channel();
    let update_ctx = ctx.clone();
    let update_events = events.clone();
    std::thread::spawn(move || {
        send(
            &update_events,
            &update_ctx,
            Event::Update(update::available()),
        );
    });
    let ctx = ctx.clone();
    std::thread::spawn(move || run(commands, events, ctx));
    (send_command, receive)
}
