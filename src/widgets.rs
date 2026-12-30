//! The look of the window: rounded panels of rows, each with its label on the
//! left and its control on the right, like in myHP.

use std::ops::RangeInclusive;
#[cfg(windows)]
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Align, Color32, FontId, Layout, RichText, Sense, Stroke};
#[cfg(windows)]
use egui::{FontData, FontFamily};
use egui::{FontDefinitions, Role, WidgetInfo};

#[cfg(windows)]
use crate::environment::windows_folder;

// The icon's rust-and-sand palette, adjusted for a dark window.
pub const ACCENT: Color32 = Color32::from_rgb(0xff, 0x7a, 0x26);
pub const RUST: Color32 = Color32::from_rgb(0xc8, 0x42, 0x0a);
pub const BACKGROUND: Color32 = Color32::from_rgb(0x11, 0x0d, 0x0c);
pub const SURFACE: Color32 = Color32::from_rgb(0x21, 0x16, 0x14);
pub const RAISED: Color32 = Color32::from_rgb(0x3b, 0x23, 0x1d);
pub const SAND: Color32 = Color32::from_rgb(0xff, 0xee, 0xda);
pub const MUTED: Color32 = Color32::from_rgb(0xd7, 0xb6, 0xa1);
pub const BADGE: Color32 = Color32::from_rgb(0xd9, 0x1e, 0x2b);
/// The track of a switch that is off, and outlines.
const TRACK: Color32 = Color32::from_rgb(0x78, 0x5c, 0x50);

/// From Windows' own icon font.
pub mod icon {
    pub const BACK: &str = "\u{e72b}";
    pub const UP: &str = "\u{e70e}";
    pub const DOWN: &str = "\u{e70d}";
    pub const LINK: &str = "\u{e71b}";
    pub const INFORMATION: &str = "\u{e946}";
    pub const SPEED: &str = "\u{ec4a}";
    pub const SPEAKER_LOW: &str = "\u{e993}";
    pub const SPEAKER: &str = "\u{e767}";
    pub const MICROPHONE_OFF: &str = "\u{ec54}";
    pub const MICROPHONE: &str = "\u{e720}";
    pub const SCREEN: &str = "\u{e7f4}";
    pub const DIM: &str = "\u{ec8a}";
    pub const BRIGHT: &str = "\u{e706}";
    pub const CONTRAST: &str = "\u{e7a1}";
    pub const BATTERY: &str = "\u{e83f}";
    pub const CHARGING: &str = "\u{e83e}";
    pub const SLIDERS: &str = "\u{e9e9}";
    pub const LAPTOP: &str = "\u{e7f8}";
    pub const HELP: &str = "\u{e897}";
    pub const GEAR: &str = "\u{e713}";
    pub const WARNING: &str = "\u{e7ba}";
    pub const POWER: &str = "\u{e7e8}";
}

const PANEL_WIDTH: f32 = 680.0;
const ROW_HEIGHT: f32 = 48.0;
const SIDE: i8 = 24;
const TEXT: f32 = 15.0;

/// Windows' own fonts. A missing one leaves egui's in place.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    #[cfg(not(windows))]
    let _ = &mut fonts;
    #[cfg(windows)]
    {
        let folder = windows_folder().map(|windows| windows.join("Fonts"));
        let mut place = 0;
        for name in ["segoeui.ttf", "segmdl2.ttf"] {
            let file = folder
                .as_ref()
                .and_then(|f| std::fs::read(f.join(name)).ok());
            let Some(file) = file else { continue };
            let data = Arc::new(FontData::from_owned(file));
            fonts.font_data.insert(name.to_owned(), data);
            let family = fonts.families.entry(FontFamily::Proportional).or_default();
            family.insert(place, name.to_owned());
            place += 1;
        }
    }
    fonts
}

pub fn theme(context: &egui::Context) {
    context.set_fonts(fonts());
    context.set_theme(egui::Theme::Dark);
    context.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.button_padding = egui::vec2(12.0, 5.0);
        style.spacing.slider_width = 180.0;
        let visuals = &mut style.visuals;
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = SURFACE;
        visuals.extreme_bg_color = BACKGROUND;
        visuals.selection.bg_fill = RUST;
        visuals.selection.stroke.color = SAND;
        visuals.slider_trailing_fill = true;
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
            widget.bg_stroke = Stroke::new(1.0, TRACK);
            widget.fg_stroke.color = SAND;
            widget.corner_radius = 8.into();
        }
        // Slider rails need to stand out from the panel.
        widgets.inactive.bg_fill = TRACK;
    });
}

/// `true` when a drag or typing ends, not on every pixel or digit.
pub fn settled(response: &egui::Response) -> bool {
    response.drag_stopped() || (response.changed() && !response.dragged())
}

/// How often a dragged slider may write to hardware.
const LIVE: Duration = Duration::from_millis(50);

/// Whether enough time has passed for another live write.
pub fn due(now: f64, last: Option<f64>, interval: f64) -> bool {
    last.is_none_or(|last| now - last >= interval)
}

/// Live preview while dragging, throttled, and always when the drag or typing ends.
pub fn preview(ui: &egui::Ui, response: &egui::Response) -> bool {
    preview_every(ui, response, LIVE)
}

/// The same, with a caller-chosen interval for slower hardware.
pub fn preview_every(ui: &egui::Ui, response: &egui::Response, interval: Duration) -> bool {
    if settled(response) {
        ui.data_mut(|data| data.insert_temp(response.id.with("live"), ui.input(|i| i.time)));
        return true;
    }
    if !(response.dragged() && response.changed()) {
        return false;
    }
    let now = ui.input(|i| i.time);
    let id = response.id.with("live");
    let last = ui.data(|data| data.get_temp::<f64>(id));
    if due(now, last, interval.as_secs_f64()) {
        ui.data_mut(|data| data.insert_temp(id, now));
        true
    } else {
        ui.ctx().request_repaint_after(interval);
        false
    }
}

/// Lets `add` fill a column of at most the panels' width, in the middle.
fn centred(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let free = ui.available_rect_before_wrap();
    let width = free.width().min(PANEL_WIDTH);
    let left = free.center().x - width / 2.0;
    let column = egui::Rect::from_min_size(
        egui::pos2(left, free.top()),
        egui::vec2(width, free.height()),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(column), add);
}

pub fn panel(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut Rows)) {
    centred(ui, |ui| {
        egui::Frame::new()
            .fill(SURFACE)
            .corner_radius(18.0)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                padded(ui, 14, |ui| {
                    ui.label(RichText::new(title).size(24.0).strong());
                });
                add(&mut Rows {
                    ui,
                    line: Line::Section,
                    group: title.to_owned(),
                });
                ui.add_space(10.0);
            });
    });
    ui.add_space(12.0);
}

/// A panel with a title, a sentence and one button. `true` if it was clicked.
pub fn card(ui: &mut egui::Ui, title: &str, text: &str, button: &str) -> bool {
    let mut clicked = false;
    centred(ui, |ui| {
        egui::Frame::new()
            .fill(RAISED)
            .corner_radius(18.0)
            .inner_margin(egui::Margin::symmetric(SIDE, 18))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new(title).size(20.0).strong());
                ui.label(RichText::new(text).color(MUTED));
                clicked = ui.add(pill(button)).clicked();
            });
    });
    ui.add_space(12.0);
    clicked
}

/// The "Restore default" button under a panel. `true` if it was clicked.
pub fn restore_default(ui: &mut egui::Ui) -> bool {
    ui.vertical_centered(|ui| ui.add(pill("Restore default")).clicked())
        .inner
}

pub fn pill<'a>(text: impl Into<egui::WidgetText>) -> egui::Button<'a> {
    egui::Button::new(text.into())
        .corner_radius(16.0)
        .min_size(egui::vec2(0.0, 32.0))
        .stroke(Stroke::new(1.0, MUTED))
}

/// A tile of the start page, with a notification badge if there is news. `true` if it
/// was clicked.
pub fn tile(ui: &mut egui::Ui, title: &str, status: &str, icon: &str, badge: bool) -> bool {
    let size = egui::vec2(ui.available_width(), 72.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), title));
    let painter = ui.painter_at(rect);
    let lit = response.hovered() || response.has_focus();
    painter.rect_filled(rect, 16.0, if lit { RAISED } else { SURFACE });
    let (left, right) = (rect.left() + 18.0, rect.right() - 18.0);
    let text = |x, y, align, text: &str, size, colour| {
        let at = egui::pos2(x, rect.top() + y);
        painter.text(at, align, text, FontId::proportional(size), colour);
    };
    let height = if status.is_empty() { 36.0 } else { 27.0 };
    text(left, height, egui::Align2::LEFT_CENTER, title, 18.0, SAND);
    text(left, 50.0, egui::Align2::LEFT_CENTER, status, 13.0, MUTED);
    text(right, 36.0, egui::Align2::RIGHT_CENTER, icon, 26.0, ACCENT);
    if badge {
        let centre = egui::pos2(right, rect.top() + 22.0);
        painter.circle_filled(centre, 9.0, BADGE);
        let font = FontId::proportional(12.0);
        painter.text(
            centre,
            egui::Align2::CENTER_CENTER,
            "1",
            font,
            Color32::WHITE,
        );
    }
    response.clicked()
}

fn padded<R>(ui: &mut egui::Ui, height: i8, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(SIDE, height))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// The line due before the next row.
#[derive(Clone, Copy)]
enum Line {
    None,
    Row,
    Section,
}

/// Adds rows to a panel, with lines between them.
pub struct Rows<'a> {
    ui: &'a mut egui::Ui,
    line: Line,
    /// The heading above, as a label can come up again under another one.
    group: String,
}

impl Rows<'_> {
    fn next(&mut self) {
        let (inset, stroke) = match std::mem::replace(&mut self.line, Line::Row) {
            Line::None => return,
            Line::Row => (f32::from(SIDE), Stroke::new(1.0, RAISED)),
            Line::Section => (0.0, Stroke::new(1.5, TRACK)),
        };
        let across = self.ui.max_rect().x_range().shrink(inset);
        let y = self.ui.cursor().top();
        self.ui.painter().hline(across, y, stroke);
    }

    /// Starts a group of rows under a heading.
    pub fn section(&mut self, title: &str) {
        self.line = Line::Section;
        self.next();
        self.ui.add_space(4.0);
        padded(self.ui, 8, |ui| {
            ui.label(RichText::new(title).size(18.0).strong());
        });
        self.line = Line::None;
        title.clone_into(&mut self.group);
    }

    /// The next row belongs to no section.
    pub fn end_section(&mut self) {
        self.line = Line::Section;
    }

    /// A row as wide as the panel, for anything.
    pub fn full<R>(&mut self, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
        self.next();
        padded(self.ui, 10, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            add(ui)
        })
    }

    /// `hint` is shown by an information sign, if there is one. Controls are added
    /// from the right.
    pub fn row<R>(
        &mut self,
        label: &str,
        hint: &str,
        control: impl FnOnce(&mut egui::Ui) -> R,
    ) -> R {
        self.next();
        padded(self.ui, 0, |ui| {
            let size = egui::vec2(ui.available_width(), ROW_HEIGHT);
            ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_height(ROW_HEIGHT);
                ui.label(RichText::new(label).size(TEXT));
                if !hint.is_empty() {
                    ui.label(RichText::new(icon::INFORMATION).color(MUTED))
                        .on_hover_text(hint);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), control)
                    .inner
            })
            .inner
        })
    }

    /// A label and what it says; long text goes below the label.
    pub fn fact(&mut self, label: &str, value: &str) {
        if value.chars().count() <= 48 {
            self.row(label, "", |ui| {
                ui.label(RichText::new(value).color(MUTED));
            });
        } else {
            self.full(|ui| {
                ui.label(RichText::new(label).size(TEXT));
                ui.add(egui::Label::new(RichText::new(value).color(MUTED)).wrap());
            });
        }
    }

    /// The new value if it was switched. A setting that could not be read is `None`
    /// and has no row.
    pub fn switch(&mut self, label: &str, hint: &str, value: Option<bool>) -> Option<bool> {
        let mut on = value?;
        self.row(label, hint, |ui| switch(ui, label, &mut on))
            .then_some(on)
    }

    /// The new percentage while dragging (throttled) and when the drag or typing ends.
    /// `icons` go at its two ends.
    pub fn slider(&mut self, label: &str, icons: (&str, &str), value: &mut u8) -> Option<u8> {
        const RANGE: RangeInclusive<u8> = 0..=100;
        let done = self.row(label, "", |ui| {
            let number = egui::DragValue::new(value)
                .range(RANGE)
                .suffix("%")
                .update_while_editing(false);
            let typed = settled(&ui.add_sized([52.0, 26.0], number));
            ui.label(RichText::new(icons.1).size(TEXT));
            let slider = egui::Slider::new(value, RANGE).show_value(false);
            let response = ui.add(slider);
            let dragged = preview(ui, &response);
            ui.label(RichText::new(icons.0).size(TEXT));
            typed || dragged
        });
        done.then_some(*value)
    }

    /// A list that opens downwards, `selected` being its text while closed.
    pub fn list<R>(
        &mut self,
        label: &str,
        hint: &str,
        width: f32,
        selected: &str,
        entries: impl FnOnce(&mut egui::Ui) -> R,
    ) {
        let id = ("list", self.group.clone(), label);
        self.row(label, hint, |ui| {
            egui::ComboBox::from_id_salt(id)
                .width(width)
                .truncate()
                .selected_text(selected)
                .show_ui(ui, entries);
        });
    }

    /// Buttons of which one is chosen. The new choice, if another was clicked.
    pub fn choices<'t, T: Copy + PartialEq>(
        &mut self,
        label: &str,
        options: impl IntoIterator<Item = (T, &'t str)>,
        current: Option<T>,
    ) -> Option<T> {
        self.full(|ui| {
            if !label.is_empty() {
                ui.label(RichText::new(label).size(TEXT));
            }
            let mut chosen = None;
            ui.horizontal_wrapped(|ui| {
                for (option, name) in options {
                    let selected = current == Some(option);
                    let outline = if selected { ACCENT } else { TRACK };
                    let button = egui::Button::selectable(selected, name)
                        .frame_when_inactive(true)
                        .min_size(egui::vec2(104.0, 36.0))
                        .corner_radius(10.0)
                        .stroke(Stroke::new(1.0, outline));
                    if ui.add(button).clicked() && !selected {
                        chosen = Some(option);
                    }
                }
            });
            chosen
        })
    }

    /// A row that is one button. `true` if it was clicked.
    pub fn link(&mut self, label: &str, icon: &str) -> bool {
        self.next();
        let size = egui::vec2(self.ui.available_width(), ROW_HEIGHT);
        let (rect, response) = self.ui.allocate_exact_size(size, Sense::click());
        let enabled = self.ui.is_enabled();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
        let painter = self.ui.painter_at(rect);
        if response.hovered() || response.has_focus() {
            painter.rect_filled(rect.shrink2(egui::vec2(10.0, 4.0)), 10.0, RAISED);
        }
        let inside = rect.shrink2(egui::vec2(f32::from(SIDE), 0.0));
        let font = FontId::proportional(TEXT);
        painter.text(
            inside.left_center(),
            egui::Align2::LEFT_CENTER,
            label,
            font.clone(),
            SAND,
        );
        painter.text(
            inside.right_center(),
            egui::Align2::RIGHT_CENTER,
            icon,
            font,
            MUTED,
        );
        response.clicked()
    }

    /// A row that shows or hides the ones after it. Whether they are shown.
    pub fn expander(&mut self, label: &str) -> bool {
        let id = egui::Id::unique(("expander", label));
        let mut open = self.ui.data(|data| data.get_temp(id)).unwrap_or(false);
        if self.link(label, if open { icon::UP } else { icon::DOWN }) {
            open = !open;
            self.ui.data_mut(|data| data.insert_temp(id, open));
        }
        open
    }
}

/// `true` if it was switched. `label` is for screen readers.
pub fn switch(ui: &mut egui::Ui, label: &str, on: &mut bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(44.0, 24.0), Sense::click());
    let clicked = response.clicked();
    *on ^= clicked;
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, *on, label));
    let place = ui.ctx().animate_bool_responsive(response.id, *on);
    let painter = ui.painter();
    painter.rect_filled(rect, 12.0, TRACK.lerp_to_gamma(ACCENT, place));
    if response.has_focus() {
        let outline = Stroke::new(1.5, SAND);
        painter.rect_stroke(rect.expand(3.0), 15.0, outline, egui::StrokeKind::Inside);
    }
    let knob = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, place);
    painter.circle_filled(egui::pos2(knob, rect.center().y), 8.5, SAND);
    clicked
}

#[cfg(test)]
mod tests {
    use super::due;

    #[test]
    fn live_writes_wait_for_the_interval() {
        assert!(due(1.0, None, 0.05));
        assert!(!due(1.02, Some(1.0), 0.05));
        assert!(due(1.05, Some(1.0), 0.05));
    }
}
