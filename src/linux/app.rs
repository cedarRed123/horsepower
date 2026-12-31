//! Linux HorsePower window. Controls appear only when the kernel or desktop exposes them.

use std::sync::mpsc::{Receiver, Sender, TryRecvError};

use eframe::egui;

use crate::gui_worker::{self, Command, Event, Snapshot};
use crate::linux::saved_profiles::{Catalog, SavedProfile, Settings, Source};
use crate::linux::{device, profile, saved_profiles, update};
use crate::widgets::{self, panel, pill, Rows};
use crate::widgets::{BACKGROUND, MUTED, SAND};

const LOGO: &[u8] = include_bytes!("../../assets/horsepower.png");

struct App {
    commands: Sender<Command>,
    events: Receiver<Event>,
    snapshot: Option<Box<Snapshot>>,
    update: Option<String>,
    catalog: Option<Catalog>,
    catalog_error: Option<String>,
    error: Option<String>,
    pending: bool,
    stopped: bool,
    profile_name: String,
    profile_trigger: Option<Source>,
    capture: Capture,
}

#[derive(Default)]
struct Capture {
    thermal: bool,
    brightness: bool,
    speaker_volume: bool,
    speaker_mute: bool,
    mic_volume: bool,
    mic_mute: bool,
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        let (commands, events) = gui_worker::start(ctx);
        Self {
            commands,
            events,
            snapshot: None,
            update: None,
            catalog: None,
            catalog_error: None,
            error: None,
            pending: false,
            stopped: false,
            profile_name: String::new(),
            profile_trigger: None,
            capture: Capture::default(),
        }
    }

    fn submit(&mut self, command: Command) {
        match self.commands.send(command) {
            Ok(()) => self.pending = true,
            Err(_) => self.worker_stopped(),
        }
    }

    fn worker_stopped(&mut self) {
        self.stopped = true;
        self.pending = false;
        self.error = Some("The Linux background worker stopped.".to_owned());
    }

    fn receive(&mut self) {
        loop {
            match self.events.try_recv() {
                Ok(Event::Snapshot(snapshot)) => self.snapshot = Some(snapshot),
                Ok(Event::Update(update)) => self.update = update,
                Ok(Event::Catalog(Ok(catalog))) => self.catalog = Some(catalog),
                Ok(Event::Catalog(Err(err))) => self.catalog_error = Some(err),
                Ok(Event::CommandDone(result)) => {
                    self.pending = false;
                    match result {
                        Ok(catalog) => {
                            self.error = None;
                            if let Some(catalog) = catalog {
                                self.catalog = Some(catalog);
                            }
                        }
                        Err(err) => self.error = Some(err),
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.worker_stopped();
                    break;
                }
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.receive();
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BACKGROUND)
                    .inner_margin(egui::Margin::symmetric(24, 12)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("HorsePower")
                            .size(20.0)
                            .strong()
                            .color(SAND),
                    );
                    ui.label(egui::RichText::new("Linux").color(MUTED));
                });
                if let Some(err) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, err);
                }
                if self.pending {
                    ui.label("Working…");
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let command = ui
                        .add_enabled_ui(!self.pending && !self.stopped, |ui| {
                            let mut command = self.home(ui);
                            if let Some(snapshot) = &self.snapshot {
                                Self::service_status(ui, snapshot);
                                command = command.or(Self::performance(ui, snapshot));
                                command = command.or(Self::audio(ui, snapshot));
                                command = command.or(Self::display(ui, snapshot));
                                Self::battery(ui, snapshot);
                                Self::device(ui, snapshot);
                            }
                            command.or(self.saved_profiles(ui))
                        })
                        .inner;
                    if let Some(command) = command {
                        self.submit(command);
                    }
                });
            });
    }
}

impl App {
    fn home(&self, ui: &mut egui::Ui) -> Option<Command> {
        let mut command = None;
        panel(ui, "This PC", |rows| {
            if let Some(snapshot) = &self.snapshot {
                let power = match snapshot.source {
                    Some(true) => "Plugged in",
                    Some(false) => "On battery",
                    None => "Power source unavailable",
                };
                rows.fact("Power", power);
                if let Some(percent) = snapshot
                    .battery
                    .as_ref()
                    .and_then(|battery| battery.percent)
                {
                    rows.fact("Battery", &format!("{percent}%"));
                }
                match &snapshot.thermal {
                    Ok(profiles) => rows.fact("Profile", &profile::label(&profiles.current)),
                    Err(err) => rows.fact("Profile", err),
                }
                for (label, available) in [
                    ("Profiles", snapshot.thermal.is_ok()),
                    ("BIOS switches", !snapshot.switches.is_empty()),
                    ("Brightness", snapshot.brightness.is_some()),
                    (
                        "Audio",
                        snapshot.speaker.is_some() || snapshot.microphone.is_some(),
                    ),
                ] {
                    rows.fact(label, if available { "available" } else { "missing" });
                }
            } else {
                rows.fact("Hardware", "Checking…");
            }
            if let Some(tag) = &self.update {
                rows.fact("Update", &format!("{tag} is available"));
                if rows.full(|ui| ui.add(pill("Open releases")).clicked()) {
                    command = Some(Command::OpenReleases);
                }
            } else {
                rows.fact("This version", update::VERSION);
            }
        });
        command
    }

    fn service_status(ui: &mut egui::Ui, snapshot: &Snapshot) {
        panel(ui, "Linux services and drivers", |rows| {
            for (name, state) in snapshot.diagnostics.rows() {
                rows.fact(name, state);
            }
        });
    }

    fn performance(ui: &mut egui::Ui, snapshot: &Snapshot) -> Option<Command> {
        let mut command = None;
        panel(ui, "Performance", |rows| {
            match &snapshot.thermal {
                Ok(profiles) => {
                    rows.full(|ui| {
                        ui.label("These are the profiles this kernel and firmware actually offer.");
                    });
                    for choice in &profiles.choices {
                        let selected = choice == &profiles.current;
                        let label = profile::label(choice);
                        let clicked = rows.full(|ui| {
                            ui.add(pill(if selected {
                                format!("{label}  ·  current")
                            } else {
                                label
                            }))
                            .clicked()
                        });
                        if clicked && !selected {
                            command = Some(Command::Thermal(choice.clone()));
                        }
                    }
                }
                Err(err) => rows.fact("Thermal profiles unavailable", err),
            }
            for switch in &snapshot.switches {
                let on = switch.on;
                if rows.switch(&switch.label, "Read from hp-bioscfg.", Some(on)) == Some(!on) {
                    command = Some(Command::Bios(switch.clone(), !on));
                }
            }
        });
        command
    }

    fn audio(ui: &mut egui::Ui, snapshot: &Snapshot) -> Option<Command> {
        if snapshot.speaker.is_none() && snapshot.microphone.is_none() {
            return None;
        }
        let mut command = None;
        panel(ui, "Audio", |rows| {
            if let Some(volume) = &snapshot.speaker {
                rows.fact("Output", volume.backend);
                if let Some(next) = percent_slider(rows, "Volume", volume.percent) {
                    command = Some(Command::SpeakerVolume(next));
                }
                if rows.switch("Mute", "Default speakers.", Some(volume.muted))
                    == Some(!volume.muted)
                {
                    command = Some(Command::SpeakerMute(!volume.muted));
                }
            }
            if let Some(mic) = &snapshot.microphone {
                rows.fact("Input", mic.backend);
                if let Some(next) = percent_slider(rows, "Microphone", mic.percent) {
                    command = Some(Command::MicVolume(next));
                }
                if rows.switch("Mute microphone", "Default microphone.", Some(mic.muted))
                    == Some(!mic.muted)
                {
                    command = Some(Command::MicMute(!mic.muted));
                }
            }
        });
        command
    }

    fn display(ui: &mut egui::Ui, snapshot: &Snapshot) -> Option<Command> {
        let percent = snapshot.brightness?;
        let mut command = None;
        panel(ui, "Display", |rows| {
            command = percent_slider(rows, "Brightness", percent).map(Command::Brightness);
        });
        command
    }

    fn saved_profiles(&mut self, ui: &mut egui::Ui) -> Option<Command> {
        let mut command = None;
        panel(ui, "Saved profiles", |rows| {
            if let Some(error) = &self.catalog_error {
                rows.fact("Cannot load profiles", error);
                return;
            }
            let Some(catalog) = &self.catalog else {
                rows.fact("Status", "Loading…");
                return;
            };
            if !catalog.rejected_lines.is_empty() {
                rows.fact(
                    "Ignored invalid lines",
                    &format!("{:?}", catalog.rejected_lines),
                );
            }
            if catalog.entries.is_empty() {
                rows.fact("Profiles", "None saved");
            }
            for entry in &catalog.entries {
                let label = match entry.trigger {
                    Some(source) => format!("{} · {}", entry.name, source.label()),
                    None => entry.name.clone(),
                };
                rows.row(&label, "", |ui| {
                    if ui.add(pill("Delete")).clicked() {
                        command = Some(Command::Delete(entry.name.clone()));
                    }
                    if ui
                        .add_enabled(!entry.settings.is_empty(), pill("Apply"))
                        .clicked()
                    {
                        command = Some(Command::Apply(entry.settings.clone()));
                    }
                });
            }

            let Some(snapshot) = &self.snapshot else {
                return;
            };
            rows.section("Save current settings");
            rows.row(
                "Profile name",
                "Saving the same name replaces that profile.",
                |ui| {
                    ui.text_edit_singleline(&mut self.profile_name);
                },
            );
            rows.list(
                "Automatic trigger",
                "Used by horsepower --background. Assigning a trigger moves it from any previous profile.",
                135.0,
                self.profile_trigger.map_or("None", Source::label),
                |ui| {
                    ui.selectable_value(&mut self.profile_trigger, None, "None");
                    for source in [Source::Ac, Source::Battery] {
                        ui.selectable_value(&mut self.profile_trigger, Some(source), source.label());
                    }
                },
            );
            let thermal = snapshot.thermal.as_ref().ok().filter(|profiles| {
                saved_profiles::valid_thermal(&profiles.current)
                    && profiles.choices.contains(&profiles.current)
            });
            let speaker = snapshot.speaker.as_ref();
            let mic = snapshot.microphone.as_ref();
            let settings = Settings {
                thermal: capture(
                    rows,
                    "Thermal preset",
                    &mut self.capture.thermal,
                    thermal.map(|p| (profile::label(&p.current), p.current.clone())),
                ),
                brightness: capture(
                    rows,
                    "Brightness",
                    &mut self.capture.brightness,
                    snapshot.brightness.map(percent_value),
                ),
                speaker_volume: capture(
                    rows,
                    "Speaker volume",
                    &mut self.capture.speaker_volume,
                    speaker
                        .filter(|audio| audio.percent <= 100)
                        .map(|audio| percent_value(audio.percent)),
                ),
                speaker_mute: capture(
                    rows,
                    "Speaker mute",
                    &mut self.capture.speaker_mute,
                    speaker.map(|audio| mute_value(audio.muted)),
                ),
                mic_volume: capture(
                    rows,
                    "Microphone volume",
                    &mut self.capture.mic_volume,
                    mic.filter(|audio| audio.percent <= 100)
                        .map(|audio| percent_value(audio.percent)),
                ),
                mic_mute: capture(
                    rows,
                    "Microphone mute",
                    &mut self.capture.mic_mute,
                    mic.map(|audio| mute_value(audio.muted)),
                ),
            };
            let valid = saved_profiles::valid_name(&self.profile_name) && !settings.is_empty();
            let existing = catalog
                .entries
                .iter()
                .any(|entry| entry.name == self.profile_name);
            if rows.full(|ui| {
                ui.add_enabled(
                    valid,
                    pill(if existing {
                        "Replace profile"
                    } else {
                        "Save profile"
                    }),
                )
                .on_disabled_hover_text(
                    "Enter a valid name and select at least one available setting.",
                )
                .clicked()
            }) {
                command = Some(Command::Save(SavedProfile {
                    name: self.profile_name.clone(),
                    settings,
                    trigger: self.profile_trigger,
                }));
            }
        });
        command
    }

    fn battery(ui: &mut egui::Ui, snapshot: &Snapshot) {
        let Some(battery) = &snapshot.battery else {
            return;
        };
        panel(ui, "Battery", |rows| {
            if let Some(status) = &battery.status {
                rows.fact("Status", status);
            }
            if let Some(health) = battery.health_percent {
                rows.fact("Health", &format!("{health}%"));
            }
            if let Some(cycles) = battery.cycles {
                rows.fact("Cycles", &cycles.to_string());
            }
            if let Some(celsius) = battery.celsius {
                rows.fact("Temperature", &format!("{celsius:.1} °C"));
            }
            if let Some(manufacturer) = &battery.manufacturer {
                rows.fact("Manufacturer", manufacturer);
            }
            if let Some(model) = &battery.model {
                rows.fact("Model", model);
            }
            if let Some(serial) = &battery.serial {
                rows.fact("Serial", serial);
            }
        });
    }

    fn device(ui: &mut egui::Ui, snapshot: &Snapshot) {
        let device = &snapshot.device;
        panel(ui, "Device", |rows: &mut Rows| {
            if let Some(vendor) = &device.vendor {
                rows.fact("Vendor", vendor);
            }
            if let Some(product) = &device.product {
                rows.fact("Product", product);
            }
            if let Some(board) = &device.board {
                rows.fact("Board", board);
            }
            if let Some(bios) = &device.bios {
                rows.fact("BIOS", bios);
            }
            if !device::is_hp(device) {
                rows.fact("Note", "This does not look like an HP PC. Profile writes stay closed unless the kernel exposes them.");
            }
        });
    }
}

fn capture<T>(
    rows: &mut Rows<'_>,
    label: &str,
    selected: &mut bool,
    value: Option<(String, T)>,
) -> Option<T> {
    let Some((description, value)) = value else {
        rows.fact(label, "Unavailable");
        return None;
    };
    rows.row(label, "", |ui| ui.checkbox(selected, description));
    selected.then_some(value)
}

fn percent_value(value: u8) -> (String, u8) {
    (format!("{value}%"), value)
}

fn mute_value(value: bool) -> (String, bool) {
    (if value { "Muted" } else { "Unmuted" }.to_owned(), value)
}

fn percent_slider(rows: &mut Rows<'_>, label: &str, current: u8) -> Option<u8> {
    rows.row(label, "", |ui| {
        let id = ui.scope_id().with(("percent-drag", label));
        let mut value = ui
            .data(|data| data.get_temp::<u8>(id))
            .unwrap_or(current.min(100));
        let number = egui::DragValue::new(&mut value)
            .range(0..=100)
            .suffix("%")
            .update_while_editing(false);
        let number = ui.add_sized([52.0, 26.0], number);
        let slider = ui.add(egui::Slider::new(&mut value, 0..=100).show_value(false));
        if number.dragged() || slider.dragged() {
            ui.data_mut(|data| data.insert_temp(id, value));
            return None;
        }
        ui.data_mut(|data| data.remove::<u8>(id));
        (value != current && (widgets::settled(&number) || widgets::settled(&slider)))
            .then_some(value)
    })
}

pub fn run() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(LOGO).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon)
            .with_inner_size([780.0, 640.0])
            .with_min_inner_size([610.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native(
        "HorsePower",
        options,
        Box::new(|context| {
            widgets::theme(&context.egui_ctx);
            Ok(Box::new(App::new(&context.egui_ctx)))
        }),
    )
}
