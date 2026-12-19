//! The panels' own controls.
//!
//! Each reports itself to egui like the standard ones, so the keyboard and screen readers work.

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Pos2, Rect, Response, Role, Sense, Shape, Stroke,
    StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use game_toolkit::prelude::egui;

use crate::theme;
use fauna::math;

/// Corners of labels and buttons.
const ROUND: CornerRadius = CornerRadius::same(2);

/// The background of a panel: a sheet with a soft shadow.
pub fn sheet(ui: &Ui, rect: Rect) {
    let painter = ui.painter();
    for i in 1..=5_u8 {
        let shadow = rect.expand(f32::from(i) * 1.6).translate(vec2(0.0, 2.0));
        painter.rect_filled(
            shadow,
            CornerRadius::same(4 + i),
            Color32::from_black_alpha(9),
        );
    }
    painter.rect_filled(rect, CornerRadius::same(3), theme::PAPER);
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.0, theme::EDGE),
        StrokeKind::Inside,
    );
}

/// A heading with a thin line up to the edge.
pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    let size = vec2(ui.available_width(), 22.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    let drawn = painter.text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        text,
        theme::italic(19.0),
        theme::WAX,
    );
    let from = pos2(drawn.right() + 10.0, rect.center().y + 2.0);
    painter.line_segment(
        [from, pos2(rect.right(), from.y)],
        Stroke::new(1.0, theme::EDGE),
    );
}

/// Outline a control that has the keyboard focus.
pub fn focus_ring(ui: &Ui, response: &Response, rect: Rect) {
    if response.has_focus() {
        let stroke = Stroke::new(2.0, theme::WAX);
        ui.painter()
            .rect_stroke(rect.expand(1.0), ROUND, stroke, StrokeKind::Outside);
    }
}

/// A button. `main` ones are red like sealing wax.
pub fn button(ui: &mut Ui, text: &str, main: bool) -> Response {
    let font = theme::bold(15.0);
    let width = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), theme::INK)
        .size()
        .x;
    let (rect, response) = ui.allocate_exact_size(vec2(width + 24.0, 28.0), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    let (fill, hovered, ink) = if main {
        (theme::WAX, theme::WAX_LIGHT, theme::LABEL)
    } else {
        (theme::PAPER_DEEP, theme::LABEL, theme::INK)
    };
    let fill = if response.hovered() { hovered } else { fill };
    let painter = ui.painter();
    painter.rect_filled(rect, ROUND, fill);
    if !main {
        painter.rect_stroke(
            rect,
            ROUND,
            Stroke::new(1.0, theme::EDGE),
            StrokeKind::Inside,
        );
    }
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, ink);
    focus_ring(ui, &response, rect);

    response
}

/// One of several options side by side. Returns the chosen one.
pub fn choice(ui: &mut Ui, options: &[&str], chosen: usize) -> usize {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    let id = ui.scope_id().with(("choice", options));
    ui.painter().rect_filled(rect, ROUND, theme::PAPER_DEEP);
    let width = rect.width() / units(options.len());
    let slide = ui.ctx().animate_value_with_time(id, units(chosen), 0.12);
    let part =
        |i: f32| Rect::from_min_size(rect.min + vec2(width * i, 0.0), vec2(width, rect.height()));
    ui.painter()
        .rect_filled(part(slide).shrink(2.0), ROUND, theme::MOSS);

    let mut result = chosen;
    for (i, option) in options.iter().enumerate() {
        let part = part(units(i));
        let response = ui
            .interact(part, id.with(i), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, i == chosen, option));
        if response.clicked() {
            result = i;
        }
        let ink = if i == chosen {
            theme::LABEL
        } else {
            theme::INK
        };
        ui.painter().text(
            part.center(),
            Align2::CENTER_CENTER,
            option,
            theme::bold(15.0),
            ink,
        );
        focus_ring(ui, &response, part);
    }

    result
}

/// A small count for layout.
pub fn units(n: usize) -> f32 {
    u16::try_from(n).map_or(0.0, f32::from)
}

/// How a slider shows its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Metres or, for small values, centimetres.
    Length,
    /// Degrees.
    Angle,
    /// A share, as percent.
    Share,
    /// A plain number.
    Number,
    /// A whole number.
    Count,
    /// A time of day, in hours.
    Time,
}

impl Unit {
    /// `value` as text.
    fn show(self, value: f32) -> String {
        match self {
            Self::Length if value < 0.1 => format!("{:.1} cm", value * 100.0),
            Self::Length if value < 1.0 => format!("{:.0} cm", value * 100.0),
            Self::Length => format!("{value:.1} m"),
            Self::Angle => format!("{value:.0}°"),
            Self::Share => format!("{:.0} %", value * 100.0),
            Self::Number => format!("{value:.2}"),
            Self::Count => format!("{value:.0}"),
            Self::Time => {
                let minutes = math::round(value * 60.0, 24 * 60 - 1);
                format!("{:02}:{:02}", minutes / 60, minutes % 60)
            }
        }
    }
}

/// A slider like a stem with a leaf on it. The value is written as text at its right. Returns
/// whether it changed.
pub fn slider(ui: &mut Ui, name: &str, value: &mut f32, [low, high]: [f32; 2], unit: Unit) -> bool {
    let size = vec2(ui.available_width(), 34.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let response = response.on_hover_cursor(CursorIcon::ResizeHorizontal);
    let track = [rect.left() + 8.0, rect.right() - 8.0];
    let before = *value;
    let mut t = ((*value - low) / (high - low)).clamp(0.0, 1.0);
    if let Some(pointer) = response.interact_pointer_pos() {
        t = ((pointer.x - track[0]) / (track[1] - track[0])).clamp(0.0, 1.0);
        *value = low + (high - low) * t;
    }
    if response.has_focus() {
        let step = ui.input(|i| {
            let pressed = |key| f32::from(i.key_pressed(key));
            pressed(egui::Key::ArrowRight) - pressed(egui::Key::ArrowLeft)
        });
        let smallest = if unit == Unit::Count {
            1.0
        } else {
            (high - low) * 0.02
        };
        if step.abs() > 0.0 {
            *value = (*value + step * smallest).clamp(low, high);
        }
    }
    if unit == Unit::Count {
        *value = value.round();
    }
    response.widget_info(|| WidgetInfo::slider(true, f64::from(*value), name));

    stem(ui, &response, t);
    let top = rect.top() + 9.0;
    ui.painter().text(
        pos2(rect.left(), top),
        Align2::LEFT_CENTER,
        name,
        theme::plain(15.0),
        theme::INK,
    );
    ui.painter().text(
        pos2(rect.right(), top),
        Align2::RIGHT_CENTER,
        unit.show(*value),
        theme::bold(14.0),
        theme::INK_SOFT,
    );
    focus_ring(ui, &response, rect);

    (*value - before).abs() > 0.0
}

/// The stem of a slider with its leaf at the share `t`.
fn stem(ui: &Ui, response: &Response, t: f32) {
    let rect = response.rect;
    let y = rect.bottom() - 9.0;
    let at = |t: f32| pos2(egui::lerp(rect.left() + 8.0..=rect.right() - 8.0, t), y);
    let painter = ui.painter();
    painter.line_segment([at(0.0), at(1.0)], Stroke::new(2.0, theme::EDGE));
    painter.line_segment([at(0.0), at(t)], Stroke::new(2.5, theme::MOSS));
    let active = response.hovered() || response.dragged();
    leaf(
        ui,
        at(t),
        if active {
            theme::MOSS_LIGHT
        } else {
            theme::MOSS
        },
    );
}

/// A small upright leaf around `at`.
fn leaf(ui: &Ui, at: Pos2, color: Color32) {
    /// Points along one side.
    const SIDE: [[f32; 2]; 5] = [
        [0.0, -9.0],
        [3.2, -5.0],
        [4.6, -0.5],
        [3.6, 3.6],
        [0.0, 7.0],
    ];
    let right = SIDE.iter().map(|&[x, y]| at + vec2(x, y));
    let left = SIDE[1..4].iter().rev().map(|&[x, y]| at + vec2(-x, y));
    let outline = right.chain(left).collect();
    ui.painter().add(Shape::convex_polygon(
        outline,
        color,
        Stroke::new(1.0, theme::PAPER),
    ));
    ui.painter().line_segment(
        [at + vec2(0.0, -5.0), at + vec2(0.0, 5.0)],
        Stroke::new(1.0, theme::PAPER.gamma_multiply(0.7)),
    );
}

/// A slider for a whole number.
pub fn count(ui: &mut Ui, name: &str, value: &mut u32, [low, high]: [u32; 2]) -> bool {
    let mut number = math::float(*value);
    let range = [low, high].map(math::float);
    let changed = slider(ui, name, &mut number, range, Unit::Count);
    *value = math::round(number, high).max(low);

    changed
}

/// A switch with a name. Returns whether it changed.
pub fn toggle(ui: &mut Ui, name: &str, value: &mut bool) -> bool {
    let font = theme::plain(15.0);
    let width = ui
        .painter()
        .layout_no_wrap(name.to_owned(), font.clone(), theme::INK)
        .size()
        .x;
    let (rect, response) = ui.allocate_exact_size(vec2(width + 40.0, 24.0), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if response.clicked() {
        *value = !*value;
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *value, name));
    let on = ui.ctx().animate_bool(response.id, *value);
    let track = Rect::from_center_size(pos2(rect.left() + 15.0, rect.center().y), vec2(30.0, 16.0));
    let painter = ui.painter();
    painter.rect_filled(
        track,
        CornerRadius::same(8),
        theme::EDGE.lerp_to_gamma(theme::MOSS, on),
    );
    let knob = pos2(track.left() + 8.0 + 14.0 * on, track.center().y);
    painter.circle_filled(knob, 6.0, theme::LABEL);
    painter.text(
        pos2(track.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        font,
        theme::INK,
    );
    focus_ring(ui, &response, rect);

    response.clicked()
}

/// A colour with a name; a click opens a picker. Returns whether it changed.
pub fn color(ui: &mut Ui, name: &str, color: &mut [f32; 3]) -> bool {
    ui.horizontal(|ui| {
        ui.label(name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut bytes = color.map(math::unorm8);
            let changed = ui.color_edit_button_srgb(&mut bytes).changed();
            if changed {
                *color = bytes.map(|b| f32::from(b) / 255.0);
            }
            changed
        })
        .inner
    })
    .inner
}
