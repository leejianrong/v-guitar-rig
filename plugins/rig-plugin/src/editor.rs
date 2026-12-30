//! The plugin window (ADR-0011): the preset list, one knob per host parameter and level meters, drawn
//! with egui in the rig's palette (dark panel, amber signal). Every control sets the same parameters
//! the host automates, so the window and the host's generic UI always agree.

use crate::engine::Preset;
use crate::{Meters, RigParams};
use nih_plug::prelude::*;
use nih_plug_egui::create_egui_editor;
use nih_plug_egui::egui::{self, Align2, Color32, FontId, Pos2, Sense, Stroke, Vec2};
use std::f32::consts::PI;
use std::sync::Arc;

pub const WIDTH: u32 = 720;
pub const HEIGHT: u32 = 360;

const FLOOR: Color32 = Color32::from_rgb(0x0f, 0x11, 0x13);
const PANEL: Color32 = Color32::from_rgb(0x1b, 0x1f, 0x23);
const LINE: Color32 = Color32::from_rgb(0x2b, 0x31, 0x37);
const TEXT: Color32 = Color32::from_rgb(0xe8, 0xe4, 0xdc);
const MUTED: Color32 = Color32::from_rgb(0x8d, 0x94, 0x9b);
const SIGNAL: Color32 = Color32::from_rgb(0xff, 0xb3, 0x47);

pub fn create(
    params: Arc<RigParams>,
    meters: Arc<Meters>,
    bank: Arc<Vec<Preset>>,
) -> Option<Box<dyn Editor>> {
    let state = params.editor_state.clone();
    create_egui_editor(
        state,
        (),
        |ctx, _| style(ctx),
        move |ctx, setter, _| {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
            draw(ctx, setter, &params, &meters, &bank);
        },
    )
}

fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = FLOOR;
    v.window_fill = PANEL;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = SIGNAL.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0_f32, SIGNAL);
    ctx.set_visuals(v);
}

fn draw(
    ctx: &egui::Context,
    setter: &ParamSetter,
    p: &RigParams,
    meters: &Meters,
    bank: &[Preset],
) {
    egui::SidePanel::left("presets")
        .exact_width(200.0)
        .frame(
            egui::Frame::NONE
                .fill(PANEL)
                .inner_margin(12.0)
                .stroke(Stroke::new(1.0_f32, LINE)),
        )
        .show(ctx, |ui| {
            ui.label(egui::RichText::new("PRESET").color(MUTED).size(11.0));
            ui.add_space(6.0);
            let current = p.preset.value() as usize;
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (i, preset) in bank.iter().enumerate() {
                    let text = egui::RichText::new(&preset.name).color(if i == current {
                        SIGNAL
                    } else {
                        TEXT
                    });
                    if ui.selectable_label(i == current, text).clicked() && i != current {
                        setter.begin_set_parameter(&p.preset);
                        setter.set_parameter(&p.preset, i as i32);
                        setter.end_set_parameter(&p.preset);
                    }
                }
            });
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(FLOOR).inner_margin(16.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("VIRTUAL GUITAR RIG")
                        .color(SIGNAL)
                        .size(15.0)
                        .strong(),
                );
                let name = bank
                    .get(p.preset.value() as usize)
                    .map_or("", |b| b.name.as_str());
                ui.label(egui::RichText::new(name).color(MUTED));
            });
            ui.add_space(14.0);
            label_row(ui, "LEVELS");
            ui.horizontal(|ui| {
                knob(ui, setter, &p.input, "INPUT");
                meter(ui, meters.peaks().0, "IN");
                ui.add_space(24.0);
                meter(ui, meters.peaks().1, "OUT");
                knob(ui, setter, &p.output, "OUTPUT");
            });
            ui.add_space(14.0);
            label_row(ui, "TRIMS (0 = PRESET AS SHIPPED)");
            ui.horizontal(|ui| {
                knob(ui, setter, &p.gain, "GAIN");
                knob(ui, setter, &p.bass, "BASS");
                knob(ui, setter, &p.mid, "MID");
                knob(ui, setter, &p.treble, "TREBLE");
                knob(ui, setter, &p.master, "MASTER");
            });
        });
}

fn label_row(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).color(MUTED).size(10.0));
    ui.add_space(4.0);
}

const KNOB_SWEEP: f32 = 1.5 * PI; // from 7:30 round to 4:30

/// A rotary knob: drag up or down, scroll, or double-click to reset.
fn knob<P: Param>(ui: &mut egui::Ui, setter: &ParamSetter, param: &P, label: &str) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(78.0, 96.0), Sense::click_and_drag());
    let norm = param.unmodulated_normalized_value();
    if response.drag_started() {
        setter.begin_set_parameter(param);
    }
    if response.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let delta = -response.drag_delta().y / if fine { 1200.0 } else { 160.0 };
        setter.set_parameter_normalized(param, (norm + delta).clamp(0.0, 1.0));
    }
    if response.drag_stopped() {
        setter.end_set_parameter(param);
    }
    if response.double_clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter_normalized(param, param.default_normalized_value());
        setter.end_set_parameter(param);
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, (norm + scroll / 2000.0).clamp(0.0, 1.0));
            setter.end_set_parameter(param);
        }
    }
    let norm = param.unmodulated_normalized_value();
    let painter = ui.painter_at(rect);
    let centre = Pos2::new(rect.center().x, rect.top() + 36.0);
    let radius = 26.0;
    let start = PI * 0.75; // 7:30 in screen angles (y down)
    let point = |t: f32, r: f32| {
        let a = start + KNOB_SWEEP * t;
        Pos2::new(centre.x + r * a.cos(), centre.y + r * a.sin())
    };
    let arc = |from: f32, to: f32, colour: Color32, width: f32| {
        let n = 48;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| point(from + (to - from) * i as f32 / n as f32, radius + 5.0))
            .collect();
        painter.add(egui::Shape::line(pts, Stroke::new(width, colour)));
    };
    arc(0.0, 1.0, LINE, 3.0);
    let origin = param.default_normalized_value();
    arc(origin.min(norm), origin.max(norm), SIGNAL, 3.0);
    painter.circle_filled(centre, radius, PANEL);
    painter.circle_stroke(
        centre,
        radius,
        Stroke::new(
            1.5_f32,
            if response.hovered() || response.dragged() {
                SIGNAL
            } else {
                LINE
            },
        ),
    );
    painter.line_segment(
        [point(norm, 8.0), point(norm, radius - 3.0)],
        Stroke::new(2.5_f32, TEXT),
    );
    painter.text(
        Pos2::new(rect.center().x, rect.top() + 76.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.0),
        MUTED,
    );
    painter.text(
        Pos2::new(rect.center().x, rect.top() + 89.0),
        Align2::CENTER_CENTER,
        param.normalized_value_to_string(norm, true),
        FontId::monospace(10.5),
        TEXT,
    );
}

/// A vertical peak meter, linear in dB from -60 to 0, amber with a red top.
fn meter(ui: &mut egui::Ui, peak: f32, label: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(22.0, 96.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let bar = egui::Rect::from_min_max(
        rect.min + Vec2::new(5.0, 0.0),
        Pos2::new(rect.max.x - 5.0, rect.max.y - 16.0),
    );
    painter.rect_filled(bar, 2.0, PANEL);
    let db = 20.0 * peak.max(1e-6).log10();
    let t = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    let top = bar.bottom() - bar.height() * t;
    let colour = if db > -1.0 {
        Color32::from_rgb(0xff, 0x3b, 0x2f)
    } else {
        SIGNAL
    };
    painter.rect_filled(
        egui::Rect::from_min_max(Pos2::new(bar.left(), top), bar.right_bottom()),
        2.0,
        colour,
    );
    painter.text(
        Pos2::new(rect.center().x, rect.bottom() - 6.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(9.0),
        MUTED,
    );
}
