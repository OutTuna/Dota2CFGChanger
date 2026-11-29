use crate::logic::app;
use crate::logic::config_preview::{ConfigChange, ConfigChangeEntry, ConfigPreview};
use crate::logic::file_tasks::file_tasks_busy;
use crate::logic::localization::tr;
use crate::logic::updates::{UpdatePhase, updates_phase};
use crate::ui::theme::{Themes, color};
use crate::ui::{show_modal, wide_button};
use eframe::egui::{
    self, Area, Button, Color32, Frame, Id, Key, Label, Margin, Order, Pos2, Rect, RichText, ScrollArea,
    Stroke, Vec2,
};
use std::sync::atomic::Ordering;

#[derive(Debug, Clone, Default)]
pub struct ConfirmCopy {
    pub open: bool,
    pub src_label: String,
    pub dst_label: String,
}

pub fn preview_change_key(change: ConfigChange) -> &'static str {
    match change {
        ConfigChange::Add => "preview_add",
        ConfigChange::Replace => "preview_replace",
        ConfigChange::Remove => "preview_remove",
        ConfigChange::Unchanged => "preview_unchanged",
    }
}

pub fn preview_path(entry: &ConfigChangeEntry) -> String {
    let text = entry.relative.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.into_owned()
    }
}

pub fn preview_entry_label(change: &str, entry: &ConfigChangeEntry) -> String {
    format!(
        "{change} | {}{}",
        preview_path(entry),
        if entry.directory { "/" } else { "" }
    )
}

pub fn preview_transfer_bytes(preview: &ConfigPreview) -> u64 {
    if preview.changes { preview.copy_bytes } else { 0 }
}

pub fn confirm_button_key(preview: Option<&ConfigPreview>) -> &'static str {
    if preview.is_some_and(|preview| !preview.changes) {
        "ok"
    } else {
        "replace"
    }
}

pub fn render_palette_panel(ctx: &egui::Context, themes: &mut Themes, open: &mut bool) {
    let display = ctx.content_rect();
    let position = Pos2::new(display.max.x - 250.0, display.min.y + 34.0);
    let name = themes.data[themes.current.index()].name.clone();
    let defaults = themes.default_palette();
    let palette = &mut themes.palette;
    let response = Area::new(Id::unique("palette_panel"))
        .order(Order::Foreground)
        .fixed_pos(position)
        .show(ctx, |ui| {
            Frame::new()
                .fill(color([0.05, 0.05, 0.05, 1.0]))
                .stroke(Stroke::new(1.0, color([0.30, 0.08, 0.08, 1.0])))
                .corner_radius(8.0)
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(238.0 - 24.0);
                    ui.label(RichText::new(format!("{} ({name})", tr("palette"))).weak());
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);
                    for (key, value) in [
                        ("row_background", &mut palette.child_bg),
                        ("selection", &mut palette.selected_bg),
                        ("hover", &mut palette.hovered_bg),
                        ("text", &mut palette.text),
                    ] {
                        ui.label(tr(key));
                        ui.color_edit_button_srgba(value);
                        ui.add_space(4.0);
                    }
                    ui.separator();
                    ui.add_space(4.0);
                    if wide_button(ui, tr("reset"), 0.0).clicked() {
                        *palette = defaults;
                    }
                });
        })
        .response;
    let pressed_outside = ctx.input(|input| {
        input.pointer.any_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|position| !response.rect.contains(position))
    });
    if pressed_outside && !egui::Popup::is_any_open(ctx) {
        *open = false;
    }
}

pub fn render_confirm_copy_popup(
    ctx: &egui::Context,
    themes: &Themes,
    confirm: &mut ConfirmCopy,
) -> Option<Rect> {
    if !confirm.open {
        return None;
    }
    let colors = &themes.colors;
    let mut accepted = false;
    let output = show_modal(
        ctx,
        colors,
        "confirm_copy",
        tr("confirmation"),
        540.0,
        (16, 14),
        |ui| {
            ui.colored_label(color([0.90, 0.75, 0.25, 1.0]), tr("confirmation"));
            ui.add_space(4.0);
            ui.label(tr("copy_warning"));
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);
            ui.label(RichText::new(tr("from")).weak());
            ui.label(&confirm.src_label);
            ui.label(RichText::new(tr("to")).weak());
            ui.label(&confirm.dst_label);
            ui.add_space(4.0);
            ui.separator();
            let busy = file_tasks_busy();
            let guard = app::COPY_PREVIEW.lock().unwrap();
            let preview = guard.as_ref();
            match preview {
                _ if busy => {
                    ui.label(tr("working"));
                }
                None => {
                    ui.label(tr("preview_failed"));
                }
                Some(preview) => {
                    ui.label(tr("transfer_preview"));
                    ui.label(format!(
                        "{}: {} | {}: {}",
                        tr("affected_files"),
                        preview.affected_files,
                        tr("transfer_bytes"),
                        preview_transfer_bytes(preview)
                    ));
                    if !preview.changes {
                        ui.label(tr("config_identical"));
                    }
                    Frame::new()
                        .fill(colors.child_bg)
                        .stroke(Stroke::new(1.0, colors.border))
                        .corner_radius(colors.child_rounding)
                        .inner_margin(8)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.set_height(154.0);
                            let row_height = ui.text_style_height(&egui::TextStyle::Body);
                            ScrollArea::vertical()
                                .id_salt("preview_files")
                                .auto_shrink(false)
                                .show_rows(ui, row_height, preview.entries.len(), |ui, rows| {
                                    for entry in &preview.entries[rows] {
                                        let label =
                                            preview_entry_label(tr(preview_change_key(entry.change)), entry);
                                        ui.add(Label::new(label).truncate())
                                            .on_hover_text(preview_path(entry));
                                    }
                                });
                        });
                }
            }
            let ready = preview.is_some();
            let button_key = confirm_button_key(preview);
            drop(guard);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let cancel = ui
                    .add(Button::new(tr("cancel")).min_size(Vec2::new(120.0, 0.0)))
                    .clicked();
                if cancel || ui.input(|input| input.key_pressed(Key::Escape)) {
                    confirm.open = false;
                }
                let enabled = ready
                    && !app::SCANNING.load(Ordering::SeqCst)
                    && !busy
                    && updates_phase() != UpdatePhase::Installing;
                ui.add_enabled_ui(enabled, |ui| {
                    let visuals = ui.visuals_mut();
                    visuals.widgets.hovered.weak_bg_fill = color([0.85, 0.25, 0.25, 1.0]);
                    visuals.widgets.active.weak_bg_fill = color([0.60, 0.14, 0.14, 1.0]);
                    let button = Button::new(tr(button_key)).fill(color([0.75, 0.20, 0.20, 1.0]));
                    let button = if enabled {
                        button
                    } else {
                        button.fill(Color32::from_gray(60))
                    };
                    accepted = ui.add_sized([ui.available_width(), 0.0], button).clicked();
                });
            });
        },
    );
    if accepted {
        let preview = app::COPY_PREVIEW.lock().unwrap().clone();
        app::copy_config(preview.as_ref());
        confirm.open = false;
    }
    if output.close {
        confirm.open = false;
    }
    if !confirm.open {
        app::cancel_copy_preview();
    }
    Some(output.rect)
}
