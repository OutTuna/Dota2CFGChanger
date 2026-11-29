use crate::logic::app::{self, SuccessPopupState};
use crate::logic::localization::tr;
use eframe::egui::{
    self, Area, Button, Color32, CornerRadius, FontId, Frame, Id, Label, Margin, Order, Pos2, Rect, RichText,
    Stroke, StrokeKind, Vec2,
};

pub const OPEN_DURATION: f32 = 0.30;
pub const CLOSE_DURATION: f32 = 0.25;
const POPUP_SIZE: Vec2 = Vec2::new(460.0, 300.0);
const ROUNDING: f32 = 14.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SuccessPose {
    pub scale: f32,
    pub alpha: f32,
    pub fly_y: f32,
}

pub fn advance_success_popup(state: &mut SuccessPopupState, delta_time: f32) -> bool {
    if !state.show {
        return false;
    }
    if state.closing {
        state.close_t += delta_time;
        if state.close_t >= CLOSE_DURATION {
            state.show = false;
            return false;
        }
    } else {
        state.anim_t = OPEN_DURATION.min(state.anim_t + delta_time);
    }
    true
}

pub fn success_pose(state: &SuccessPopupState) -> SuccessPose {
    let open = (state.anim_t / OPEN_DURATION).min(1.0);
    let ease_open = open * open * (3.0 - 2.0 * open);
    let close = if state.closing {
        (state.close_t / CLOSE_DURATION).min(1.0)
    } else {
        0.0
    };
    let ease_close = close * close;
    SuccessPose {
        scale: (0.82 + 0.18 * ease_open) * (1.0 - 0.15 * ease_close),
        alpha: ease_open * (1.0 - ease_close),
        fly_y: (1.0 - ease_open) * 30.0 - ease_close * 20.0,
    }
}

pub fn success_popup_rect(display: Vec2, pose: SuccessPose) -> Rect {
    let center = Pos2::new(display.x * 0.5, display.y * 0.5 + pose.fly_y);
    Rect::from_center_size(center, POPUP_SIZE * pose.scale)
}

fn rgba(red: u8, green: u8, blue: u8, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(red, green, blue, alpha.clamp(0.0, 255.0) as u8)
}

fn tint(red: f32, green: f32, blue: f32, alpha: f32) -> Color32 {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(channel(red), channel(green), channel(blue), channel(alpha))
}

fn separator(ui: &mut egui::Ui, color: Color32) {
    ui.add_space(4.0);
    ui.scope(|ui| {
        ui.visuals_mut().widgets.noninteractive.bg_stroke = Stroke::new(1.0, color);
        ui.separator();
    });
    ui.add_space(4.0);
}

pub fn render(ctx: &egui::Context, big_font: &FontId) {
    let delta_time = ctx.input(|input| input.stable_dt).min(0.1);
    let state = {
        let mut guard = app::SUCCESS.lock().unwrap();
        let Some(state) = guard.as_mut() else {
            return;
        };
        if !advance_success_popup(state, delta_time) {
            return;
        }
        state.clone()
    };
    let pose = success_pose(&state);
    let display = ctx.content_rect();
    let popup = success_popup_rect(display.size(), pose).translate(display.min.to_vec2());
    let alpha = pose.alpha;
    let time = state.anim_t;
    let pulse = 0.5 + 0.5 * (time * 2.8).sin();

    Area::new(Id::unique("success_dim"))
        .order(Order::Foreground)
        .fixed_pos(display.min)
        .interactable(false)
        .show(ctx, |ui| {
            let painter = ui.painter().with_clip_rect(display);
            painter.rect_filled(display, 0.0, rgba(0, 0, 0, 150.0 * alpha));
            for (padding, strength) in [
                (10.0, 60.0),
                (22.0, 40.0),
                (38.0, 24.0),
                (58.0, 12.0),
                (82.0, 6.0),
            ] {
                painter.rect_filled(
                    popup.expand(padding),
                    ROUNDING + padding * 0.55,
                    rgba(30, 200, 80, strength * alpha),
                );
            }
            painter.rect_filled(popup, ROUNDING, rgba(16, 17, 20, 255.0 * alpha));
            let bar_pulse = 0.75 + 0.25 * (time * 2.0).sin();
            let corner = ROUNDING as u8;
            painter.rect_filled(
                Rect::from_min_max(popup.min, Pos2::new(popup.max.x, popup.min.y + 3.5)),
                CornerRadius {
                    nw: corner,
                    ne: corner,
                    sw: 0,
                    se: 0,
                },
                rgba(35, 185, 80, 255.0 * bar_pulse * alpha),
            );
            painter.rect_stroke(
                popup,
                ROUNDING,
                Stroke::new(1.0, rgba(35, 185, 80, (100.0 + 60.0 * pulse) * alpha)),
                StrokeKind::Inside,
            );
        });

    let mut close = false;
    Area::new(Id::unique("success_popup"))
        .order(Order::Foreground)
        .fixed_pos(popup.min)
        .show(ctx, |ui| {
            ui.set_opacity(alpha);
            let padding = Margin::symmetric((20.0 * pose.scale) as i8, (14.0 * pose.scale) as i8);
            Frame::new().inner_margin(padding).show(ui, |ui| {
                let inner = popup.size() - Vec2::new(40.0, 28.0) * pose.scale;
                ui.set_min_size(inner);
                ui.set_max_size(inner);
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                let label_color = tint(0.55, 0.55, 0.60, 1.0);
                let value_color = tint(0.92, 0.92, 0.94, 1.0);
                let green = 0.72 + 0.28 * (time * 2.2).sin();
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(tr("success"))
                            .font(big_font.clone())
                            .color(tint(0.10, green, 0.35, 1.0)),
                    );
                });
                separator(ui, tint(0.15, 0.70, 0.30, 0.25));
                let row = |ui: &mut egui::Ui, label: &str, value: &str, color: Color32, hint: bool| {
                    ui.horizontal(|ui| {
                        ui.colored_label(label_color, label);
                        let response = ui.add(Label::new(RichText::new(value).color(color)).truncate());
                        if hint {
                            response.on_hover_text(value);
                        }
                    });
                };
                row(ui, tr("from"), &state.src_label, value_color, false);
                row(ui, tr("to"), &state.dst_label, value_color, false);
                separator(ui, tint(0.55, 0.55, 0.60, 0.20));
                row(ui, tr("source_path"), &state.src_folder, label_color, true);
                row(ui, tr("destination_path"), &state.dst_folder, label_color, true);
                ui.add_space(12.0);
                let size = Vec2::new(120.0, 32.0) * pose.scale;
                ui.vertical_centered(|ui| {
                    let visuals = ui.visuals_mut();
                    visuals.widgets.hovered.weak_bg_fill = tint(0.14, 0.78, 0.28, 1.0);
                    visuals.widgets.active.weak_bg_fill = tint(0.07, 0.42, 0.15, 1.0);
                    let button = Button::new(tr("ok"))
                        .fill(tint(0.10, 0.55 + 0.12 * pulse, 0.20, 1.0))
                        .corner_radius(8.0)
                        .min_size(size);
                    close = ui.add_sized(size, button).clicked();
                });
            });
        });
    if close && let Some(state) = app::SUCCESS.lock().unwrap().as_mut() {
        state.closing = true;
        state.close_t = 0.0;
    }
    if app::success_popup_animating() {
        ctx.request_repaint();
    }
}
