use crate::logic::app;
use crate::logic::file_tasks::file_tasks_busy;
use crate::logic::localization::{tr, tr_value};
use crate::logic::release_info::RELEASE_URL;
use crate::logic::updates::{self, UpdatePhase, UpdateSnapshot};
use crate::platform;
use crate::ui::show_modal;
use crate::ui::theme::ThemeColors;
use eframe::egui::{self, Button, ProgressBar, Rect, Vec2};
use std::path::Path;
use std::sync::atomic::Ordering;

const BUTTON_KEYS: [&str; 6] = [
    "update_release",
    "update_retry",
    "update_close",
    "update_download",
    "update_open_folder",
    "update_install",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UpdateActions {
    pub install: bool,
    pub download: bool,
    pub release_and_retry: bool,
}

pub fn self_install_enabled() -> bool {
    true
}

pub fn update_actions(snapshot: &UpdateSnapshot, self_install: bool) -> UpdateActions {
    let phase = snapshot.phase;
    if matches!(
        phase,
        UpdatePhase::Checking | UpdatePhase::Downloading | UpdatePhase::Installing
    ) {
        return UpdateActions::default();
    }
    UpdateActions {
        install: self_install && phase == UpdatePhase::Failed && !snapshot.downloaded_path.is_empty(),
        download: self_install
            && !snapshot.release.download_url.is_empty()
            && phase != UpdatePhase::Current
            && phase != UpdatePhase::Downloaded,
        release_and_retry: true,
    }
}

pub fn update_popup_width(display_width: f32) -> f32 {
    360.0f32.min(display_width - 32.0)
}

pub fn downloaded_folder(path: &str) -> String {
    Path::new(path)
        .parent()
        .map(|folder| folder.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn text_width(ui: &egui::Ui, text: &str) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    ui.painter()
        .layout_no_wrap(text.to_string(), font, egui::Color32::WHITE)
        .size()
        .x
}

pub fn render_snapshot(
    ctx: &egui::Context,
    colors: &ThemeColors,
    update: &UpdateSnapshot,
    self_install: bool,
) -> Option<Rect> {
    if !update.popup {
        return None;
    }
    let width = update_popup_width(ctx.content_rect().width());
    let mut close = false;
    let output = show_modal(
        ctx,
        colors,
        "update_popup",
        tr("updates"),
        width,
        (20, 18),
        |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);
            let widest = BUTTON_KEYS
                .iter()
                .map(|key| text_width(ui, tr(key)) + 24.0)
                .fold(170.0f32, f32::max)
                .min(ui.available_width());
            let button = |ui: &mut egui::Ui, key: &str, enabled: bool| {
                ui.vertical_centered(|ui| {
                    ui.add_enabled(enabled, Button::new(tr(key)).min_size(Vec2::new(widest, 34.0)))
                        .clicked()
                })
                .inner
            };
            ui.label(format!("{}: v{}", tr("current_version"), updates::app_version()));
            ui.add_space(4.0);
            match update.phase {
                UpdatePhase::Checking => {
                    ui.label(tr("update_checking"));
                }
                UpdatePhase::Current => {
                    ui.label(tr("update_current"));
                }
                UpdatePhase::Available | UpdatePhase::Downloading => {
                    ui.label(tr_value("update_available", &update.release.version));
                }
                UpdatePhase::Installing => {
                    ui.label(tr("update_installing"));
                }
                UpdatePhase::Downloaded => {
                    ui.label(tr("update_downloaded"));
                    ui.label(&update.downloaded_path);
                    if button(ui, "update_open_folder", true) {
                        platform::open_external(&downloaded_folder(&update.downloaded_path));
                    }
                }
                UpdatePhase::Failed => {
                    ui.label(tr_value(&update.error_key, &update.detail));
                }
                UpdatePhase::Idle => {}
            }
            if update.phase == UpdatePhase::Downloading {
                ui.add(ProgressBar::new(update.progress.clamp(0.0, 1.0)).show_percentage());
                ui.label(tr("update_downloading"));
            }
            ui.add_space(4.0);
            if !self_install {
                ui.label(tr("update_package_managed"));
            }
            let actions = update_actions(update, self_install);
            if actions.install {
                let enabled = !file_tasks_busy() && !app::SCANNING.load(Ordering::SeqCst);
                if button(ui, "update_install", enabled) {
                    updates::updates_install();
                }
            }
            if actions.download && button(ui, "update_download", true) {
                updates::updates_download();
            }
            if actions.release_and_retry {
                if button(ui, "update_release", true) {
                    platform::open_external(RELEASE_URL);
                }
                if button(ui, "update_retry", true) {
                    updates::updates_check(true);
                }
            }
            ui.add_space(4.0);
            close = button(ui, "update_close", true);
        },
    );
    if close || output.close {
        updates::updates_dismiss();
    }
    Some(output.rect)
}

pub fn render(ctx: &egui::Context, colors: &ThemeColors) {
    render_snapshot(ctx, colors, &updates::updates_snapshot(), self_install_enabled());
}
