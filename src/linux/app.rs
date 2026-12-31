//! Linux HorsePower window. Controls appear only when the kernel or desktop exposes them.

use std::sync::mpsc::{Receiver, Sender, TryRecvError};

use eframe::egui;

use crate::gui_worker::{self, Command, Event, Snapshot};
use crate::linux::saved_profiles::{Catalog, SavedProfile, Settings, Source};
use crate::linux::{device, profile, saved_profiles, update};
use crate::widgets::{self, panel, pill, tile, Rows};
use crate::widgets::{ACCENT, BACKGROUND, BADGE, MUTED, SAND};

const LOGO: &[u8] = include_bytes!("../../assets/horsepower.png");
const NOTEBOOK: &[u8] = include_bytes!("../../assets/notebook-hero.png");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Performance,
    Audio,
    Display,
    Battery,
    Profiles,
    Device,
    Support,
    Settings,
}

impl Tab {
    const ALL: [Self; 8] = [
        Self::Performance,
        Self::Audio,
        Self::Display,
        Self::Battery,
        Self::Profiles,
        Self::Device,
        Self::Support,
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
            Self::Settings => "Settings",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Performance => "↗",
            Self::Audio => "♪",
            Self::Display => "▣",
            Self::Battery => "▰",
            Self::Profiles => "≡",
            Self::Device => "▱",
            Self::Support => "?",
            Self::Settings => "⊙",
        }
    }
}

struct App {
    tab: Option<Tab>,
    logo: Option<egui::TextureHandle>,
    notebook: Option<egui::TextureHandle>,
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
            tab: None,
            logo: load_texture(ctx, "logo", LOGO),
            notebook: load_texture(ctx, "notebook-hero", NOTEBOOK),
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
        let mut go = self.navigation(ui);
        let mut command = None;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BACKGROUND)
                    .inner_margin(egui::Margin::symmetric(24, 6)),
            )
            .show(ui, |ui| {
                if let Some(err) = &self.error {
                    let dismissed = ui
                        .with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            let dismissed = ui.small_button("Dismiss").clicked();
                            let text = egui::RichText::new(err).color(ui.visuals().error_fg_color);
                            ui.add(egui::Label::new(text).wrap());
                            dismissed
                        })
                        .inner;
                    if dismissed {
                        self.error = None;
                    }
                }
                if self.pending {
                    ui.label("Working…");
                }
                egui::ScrollArea::vertical()
                    .id_salt(self.tab.map_or("dashboard", Tab::label))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Some(tab) = self.tab {
                            command = ui
                                .add_enabled_ui(!self.pending && !self.stopped, |ui| {
                                    self.page(ui, tab)
                                })
                                .inner;
                        } else if let Some(tab) = self.dashboard(ui) {
                            go = Some(Some(tab));
                        }
                    });
            });
        if let Some(tab) = go {
            self.tab = tab;
            ui.ctx().request_repaint();
        }
        if let Some(command) = command {
            self.submit(command);
        }
    }
}

impl App {
    fn navigation(&self, ui: &mut egui::Ui) -> Option<Option<Tab>> {
        let mut go = None;
        egui::Panel::top("horsepower_navigation")
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(BACKGROUND).inner_margin(12.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if self.tab.is_some()
                        && ui
                            .add(pill("←").min_size(egui::vec2(34.0, 34.0)))
                            .on_hover_text("Back")
                            .clicked()
                    {
                        go = Some(None);
                    }
                    if let Some(logo) = &self.logo {
                        ui.add(egui::Image::new((logo.id(), egui::vec2(28.0, 28.0))));
                    }
                    ui.label(egui::RichText::new("HorsePower").size(17.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.tab.is_some() {
                            self.power_status(ui);
                        } else if self.update.is_some() {
                            let text =
                                egui::RichText::new("Update available").color(egui::Color32::WHITE);
                            if ui.add(pill(text).fill(BADGE)).clicked() {
                                go = Some(Some(Tab::Settings));
                            }
                        }
                    });
                });
            });
        go
    }

    fn power_status(&self, ui: &mut egui::Ui) {
        let text = match &self.snapshot {
            None => "Reading this PC…".to_owned(),
            Some(snapshot) => match snapshot
                .battery
                .as_ref()
                .and_then(|battery| battery.percent)
            {
                Some(percent) => format!("{percent}%, {}", power_source(snapshot.source)),
                None => power_source(snapshot.source).to_owned(),
            },
        };
        egui::Frame::new()
            .stroke(egui::Stroke::new(1.0, MUTED))
            .corner_radius(14.0)
            .inner_margin(egui::Margin::symmetric(12, 4))
            .show(ui, |ui| ui.label(egui::RichText::new(text).color(SAND)));
    }

    fn summary(&self, tab: Tab) -> String {
        let snapshot = self.snapshot.as_deref();
        match tab {
            Tab::Performance => snapshot
                .and_then(|state| state.thermal.as_ref().ok())
                .map_or_else(
                    || "Thermal profiles and BIOS".to_owned(),
                    |state| profile::label(&state.current),
                ),
            Tab::Audio => match snapshot.and_then(|state| state.speaker.as_ref()) {
                Some(speaker) if speaker.muted => "Muted".to_owned(),
                Some(speaker) => format!("Volume {}%", speaker.percent),
                None => "Speakers and microphone".to_owned(),
            },
            Tab::Display => snapshot.and_then(|state| state.brightness).map_or_else(
                || "Screen brightness".to_owned(),
                |percent| format!("Brightness {percent}%"),
            ),
            Tab::Battery => snapshot
                .and_then(|state| state.battery.as_ref()?.health_percent)
                .map_or_else(
                    || "Charge and power source".to_owned(),
                    |percent| format!("Health {percent}%"),
                ),
            Tab::Profiles => match self.catalog.as_ref().map(|catalog| catalog.entries.len()) {
                Some(0) => "None saved".to_owned(),
                Some(count) => format!("{count} saved"),
                None => "Saved settings".to_owned(),
            },
            Tab::Device => "About this PC".to_owned(),
            Tab::Support => "Diagnostics and services".to_owned(),
            Tab::Settings if self.update.is_some() => "Update available".to_owned(),
            Tab::Settings => "Version and updates".to_owned(),
        }
    }

    fn dashboard(&self, ui: &mut egui::Ui) -> Option<Tab> {
        let height = 210.0;
        ui.allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
            ui.columns_const(|[summary, visual]| {
                summary.vertical(|ui| {
                    ui.add_space(36.0);
                    ui.label(egui::RichText::new("My Notebook").size(36.0).strong());
                    if let Some(model) = self
                        .snapshot
                        .as_ref()
                        .and_then(|state| state.device.product.as_ref())
                    {
                        ui.label(egui::RichText::new(model).size(16.0).color(ACCENT));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| self.power_status(ui));
                });
                if let Some(image) = &self.notebook {
                    visual.vertical_centered(|ui| {
                        let bounds = egui::vec2(ui.available_width(), height);
                        ui.add(
                            egui::Image::new((image.id(), image.resolution_vec2()))
                                .max_size(bounds),
                        );
                    });
                }
            });
        });
        ui.add_space(8.0);
        let mut go = None;
        for row in Tab::ALL.chunks(2) {
            ui.columns_const(|cells: &mut [egui::Ui; 2]| {
                for (cell, &tab) in cells.iter_mut().zip(row) {
                    let badge = tab == Tab::Settings && self.update.is_some();
                    if tile(cell, tab.label(), &self.summary(tab), tab.icon(), badge) {
                        go = Some(tab);
                    }
                }
            });
        }
        go
    }

    fn page(&mut self, ui: &mut egui::Ui, tab: Tab) -> Option<Command> {
        match (tab, self.snapshot.as_deref()) {
            (Tab::Profiles, _) => self.saved_profiles(ui),
            (Tab::Settings, _) => self.settings(ui),
            (Tab::Performance, Some(snapshot)) => Self::performance(ui, snapshot),
            (Tab::Audio, Some(snapshot)) => Self::audio(ui, snapshot),
            (Tab::Display, Some(snapshot)) => Self::display(ui, snapshot),
            (Tab::Battery, Some(snapshot)) => Self::battery(ui, snapshot),
            (Tab::Device, Some(snapshot)) => {
                Self::device(ui, snapshot);
                None
            }
            (Tab::Support, Some(snapshot)) => {
                Self::service_status(ui, snapshot);
                None
            }
            (_, None) => {
                panel(ui, tab.label(), |rows| {
                    rows.fact("Status", "Reading this PC…")
                });
                None
            }
        }
    }

    fn settings(&self, ui: &mut egui::Ui) -> Option<Command> {
        let mut command = None;
        panel(ui, "Settings", |rows| {
            rows.section("Updates");
            rows.fact("This version", update::VERSION);
            if let Some(tag) = &self.update {
                rows.fact("Update", &format!("{tag} is available"));
                if rows.full(|ui| ui.add(pill("Open releases")).clicked()) {
                    command = Some(Command::OpenReleases);
                }
            }
        });
        command
    }

    fn service_status(ui: &mut egui::Ui, snapshot: &Snapshot) {
        panel(ui, "Diagnostics", |rows| {
            rows.section("Linux services and drivers");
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
                    let labels: Vec<_> = profiles
                        .choices
                        .iter()
                        .map(|choice| profile::label(choice))
                        .collect();
                    let options = profiles
                        .choices
                        .iter()
                        .zip(labels.iter().map(String::as_str));
                    command = rows
                        .choices("Thermal profile", options, Some(&profiles.current))
                        .cloned()
                        .map(Command::Thermal);
                }
                Err(err) => rows.fact("Thermal profiles unavailable", err),
            }
            if let Some(bios) = bios_controls(rows, snapshot, false) {
                command = Some(bios);
            }
        });
        command
    }

    fn audio(ui: &mut egui::Ui, snapshot: &Snapshot) -> Option<Command> {
        let mut command = None;
        panel(ui, "Audio", |rows| {
            rows.section("Speakers");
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
            } else {
                rows.fact("Output", "Unavailable");
            }
            rows.section("Microphone");
            if let Some(mic) = &snapshot.microphone {
                rows.fact("Input", mic.backend);
                if let Some(next) = percent_slider(rows, "Microphone volume", mic.percent) {
                    command = Some(Command::MicVolume(next));
                }
                if rows.switch("Mute microphone", "Default microphone.", Some(mic.muted))
                    == Some(!mic.muted)
                {
                    command = Some(Command::MicMute(!mic.muted));
                }
            } else {
                rows.fact("Input", "Unavailable");
            }
        });
        command
    }

    fn display(ui: &mut egui::Ui, snapshot: &Snapshot) -> Option<Command> {
        let mut command = None;
        panel(ui, "Display", |rows| {
            if let Some(percent) = snapshot.brightness {
                command = percent_slider(rows, "Brightness", percent).map(Command::Brightness);
            } else {
                rows.fact("Brightness", "Unavailable");
            }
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

    fn battery(ui: &mut egui::Ui, snapshot: &Snapshot) -> Option<Command> {
        let mut command = None;
        panel(ui, "Battery", |rows| {
            rows.fact("Power source", power_source(snapshot.source));
            command = bios_controls(rows, snapshot, true);
            let Some(battery) = &snapshot.battery else {
                rows.fact("Battery details", "Unavailable");
                return;
            };
            if let Some(percent) = battery.percent {
                rows.fact("Charge", &format!("{percent}%"));
            }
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
        command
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

fn power_source(on_ac: Option<bool>) -> &'static str {
    match on_ac {
        Some(true) => "Plugged in",
        Some(false) => "On battery",
        None => "Power source unavailable",
    }
}

fn bios_controls(rows: &mut Rows<'_>, snapshot: &Snapshot, battery_page: bool) -> Option<Command> {
    let mut command = None;
    for switch in &snapshot.switches {
        if (switch.label == "Adaptive Battery Extender") != battery_page {
            continue;
        }
        if let Some(on) = rows.switch(&switch.label, "Read from hp-bioscfg.", Some(switch.on)) {
            command = Some(Command::Bios(switch.clone(), on));
        }
    }
    command
}

fn load_texture(ctx: &egui::Context, label: &str, png: &[u8]) -> Option<egui::TextureHandle> {
    let image = eframe::icon_data::from_png_bytes(png).ok()?;
    let pixels = egui::ColorImage::from_rgba_unmultiplied(
        [image.width as usize, image.height as usize],
        &image.rgba,
    );
    Some(ctx.load_texture(label, pixels, egui::TextureOptions::LINEAR))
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
            let mut fonts = egui::FontDefinitions::default();
            if fonts.font_data.contains_key("Hack") {
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .push("Hack".to_owned());
            }
            context.egui_ctx.set_fonts(fonts);
            Ok(Box::new(App::new(&context.egui_ctx)))
        }),
    )
}
