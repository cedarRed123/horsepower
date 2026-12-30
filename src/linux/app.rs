//! Linux HorsePower window. Controls appear only when the kernel or desktop exposes them.

use eframe::egui;

use crate::linux::{audio, backlight, bioscfg, conflict, device, power, profile};
use crate::widgets::{self, panel, pill, Rows};
use crate::widgets::{BACKGROUND, MUTED, SAND};

const LOGO: &[u8] = include_bytes!("../../assets/horsepower.png");

struct App {
    error: Option<String>,
    brightness: u8,
}

impl App {
    fn new() -> Self {
        Self {
            error: None,
            brightness: backlight::percent().unwrap_or(70),
        }
    }

    fn apply<T>(&mut self, result: Result<T, String>) {
        self.error = result.err();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BACKGROUND)
                    .inner_margin(egui::Margin::symmetric(24, 12)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("HorsePower").size(20.0).strong().color(SAND));
                    ui.label(egui::RichText::new("Linux").color(MUTED));
                });
                if let Some(err) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, err);
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.home(ui);
                    self.performance(ui);
                    self.audio(ui);
                    self.display(ui);
                    self.battery(ui);
                    self.device(ui);
                });
            });
    }
}

impl App {
    fn home(&mut self, ui: &mut egui::Ui) {
        panel(ui, "This PC", |rows| {
            let power = match power::on_ac() {
                Some(true) => "Plugged in",
                Some(false) => "On battery",
                None => "Power source unavailable",
            };
            rows.fact("Power", power);
            if let Some(battery) = power::battery() {
                if let Some(percent) = battery.percent {
                    rows.fact("Battery", &format!("{percent}%"));
                }
            }
            match profile::read() {
                Ok(profiles) => rows.fact("Profile", &profile::label(&profiles.current)),
                Err(err) => rows.fact("Profile", &err),
            }
            let others = conflict::active();
            if !others.is_empty() {
                rows.fact("Also running", &others.join(", "));
            }
        });
    }

    fn performance(&mut self, ui: &mut egui::Ui) {
        panel(ui, "Performance", |rows| match profile::read() {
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
                        self.apply(profile::set(choice).map(|_| ()));
                    }
                }
                for switch in bioscfg::switches() {
                    let mut on = switch.on;
                    if rows.switch(&switch.label, "Read from hp-bioscfg.", Some(on)) == Some(!on) {
                        on = !on;
                        self.apply(bioscfg::set(&switch.label, on).map(|_| ()));
                    }
                }
            }
            Err(err) => {
                rows.fact("Unavailable", &err);
            }
        });
    }

    fn audio(&mut self, ui: &mut egui::Ui) {
        let Some(volume) = audio::volume() else {
            return;
        };
        panel(ui, "Audio", |rows| {
            rows.fact("Output", volume.backend);
            let mut percent = volume.percent;
            if let Some(next) = rows.slider("Volume", ("", ""), &mut percent) {
                self.apply(audio::set_volume(next).map(|_| ()));
            }
            if rows.switch("Mute", "Default speakers.", Some(volume.muted)) == Some(!volume.muted) {
                self.apply(audio::set_mute(!volume.muted).map(|_| ()));
            }
        });
    }

    fn display(&mut self, ui: &mut egui::Ui) {
        if backlight::percent().is_none() {
            return;
        }
        panel(ui, "Display", |rows| {
            if let Some(next) = rows.slider("Brightness", ("", ""), &mut self.brightness) {
                match backlight::set(next) {
                    Ok(actual) => {
                        self.brightness = actual;
                        self.error = None;
                    }
                    Err(err) => self.error = Some(err),
                }
            }
        });
    }

    fn battery(&mut self, ui: &mut egui::Ui) {
        let Some(battery) = power::battery() else {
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
                rows.fact("Temperature", &format!("{celsius} °C"));
            }
            if let Some(manufacturer) = &battery.manufacturer {
                rows.fact("Manufacturer", manufacturer);
            }
        });
    }

    fn device(&mut self, ui: &mut egui::Ui) {
        let device = device::read();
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
            if !device::is_hp(&device) {
                rows.fact("Note", "This does not look like an HP PC. Profile writes stay closed unless the kernel exposes them.");
            }
        });
    }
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
            Ok(Box::new(App::new()))
        }),
    )
}
