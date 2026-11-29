use crate::logic::app;
use crate::logic::backups::{ConfigBackup, list_config_backups, restore_config_backup};
use crate::logic::error::Result;
use crate::logic::file_tasks::{FileTaskCompletion, file_tasks_busy, file_tasks_start};
use crate::logic::localization::{tr, tr_value};
use crate::logic::updates::{UpdatePhase, updates_phase};
use crate::platform;
use crate::ui::theme::ThemeColors;
use crate::ui::{list_visuals, show_modal, wide_button};
use eframe::egui::{self, Frame, Rect, RichText, ScrollArea, Stroke, Vec2};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Default)]
pub struct BackupsState {
    pub open: bool,
    pub confirming: bool,
    pub account: String,
    pub destination: PathBuf,
    pub destination_label: String,
    pub backups: Vec<ConfigBackup>,
    pub selected: Option<usize>,
    pub message: String,
}

#[derive(Clone, Default)]
pub struct BackupsPopup {
    pub state: Arc<Mutex<BackupsState>>,
}

enum Action {
    Restore(ConfigBackup),
    Close,
}

pub fn backup_label(backup: &ConfigBackup, destination: &Path) -> String {
    if backup.destination == destination {
        return backup.date.clone();
    }
    let origin = backup
        .destination
        .parent()
        .and_then(Path::parent)
        .unwrap_or(Path::new(""));
    format!("{}  |  {}", backup.date, origin.to_string_lossy())
}

pub fn backups_popup_width(display_width: f32) -> f32 {
    500.0f32.min(display_width - 32.0)
}

fn backups_root() -> PathBuf {
    platform::config_dir().join("backups")
}

fn find_backups(folder: &Path, id: &str) -> Result<(Vec<ConfigBackup>, String)> {
    let mut invalid = Vec::new();
    let result = list_config_backups(folder, id, Some(&mut invalid))?;
    let warning = if invalid.is_empty() {
        String::new()
    } else {
        tr_value("backup_entries_invalid", &invalid.len().to_string())
    };
    Ok((result, warning))
}

fn failed(state: Arc<Mutex<BackupsState>>, key: String, detail: String) -> FileTaskCompletion {
    Some(Box::new(move || {
        let mut state = state.lock().unwrap();
        state.message = tr_value(&key, &detail);
        state.confirming = false;
    }))
}

impl BackupsPopup {
    pub fn open(&self) {
        if app::SCANNING.load(Ordering::SeqCst)
            || file_tasks_busy()
            || updates_phase() == UpdatePhase::Installing
        {
            return;
        }
        let (account, destination) = {
            let data = app::DATA.lock().unwrap();
            let index = usize::try_from(app::SELECTED_DST.load(Ordering::SeqCst)).ok();
            let Some(account) = index.and_then(|index| data.dst_list.get(index)) else {
                return;
            };
            (
                account.clone(),
                Path::new(&data.dst_path).join(account).join(app::DOTA_ID),
            )
        };
        *self.state.lock().unwrap() = BackupsState {
            open: true,
            destination_label: destination.to_string_lossy().into_owned(),
            account: account.clone(),
            destination,
            ..Default::default()
        };
        let state = self.state.clone();
        let folder = backups_root();
        file_tasks_start(move || match find_backups(&folder, &account) {
            Ok((result, warning)) => Some(Box::new(move || {
                let mut state = state.lock().unwrap();
                state.backups = result;
                state.message = warning;
            })),
            Err(error) => failed(state, "error".to_string(), error.to_string()),
        });
    }

    fn restore(&self, backup: ConfigBackup) {
        let state = self.state.clone();
        let (target, id) = {
            let state = state.lock().unwrap();
            (state.destination.clone(), state.account.clone())
        };
        let folder = backups_root();
        file_tasks_start(move || {
            let result = match restore_config_backup(&backup, &target, &folder, &id) {
                Ok(result) => result,
                Err(error) => return failed(state, error.key, error.detail),
            };
            let (refreshed, warning) = find_backups(&folder, &id)
                .unwrap_or_else(|error| (Vec::new(), tr_value("backup_refresh_failed", &error.to_string())));
            Some(Box::new(move || {
                let mut message = tr_value("backup_restored", &id);
                if !warning.is_empty() {
                    message.push('\n');
                    message.push_str(&warning);
                }
                if !result.cleanup_error.is_empty() {
                    message.push('\n');
                    message.push_str(&tr_value("backup_cleanup_failed", &result.cleanup_error));
                }
                if !result.retained_backup.as_os_str().is_empty() {
                    message.push('\n');
                    message.push_str(&tr_value(
                        "backup_retained",
                        &result.retained_backup.to_string_lossy(),
                    ));
                }
                {
                    let mut data = app::DATA.lock().unwrap();
                    data.status_msg = "backup_restored".to_string();
                    data.status_detail = id;
                }
                app::app_status_changed();
                let mut state = state.lock().unwrap();
                state.message = message;
                state.backups = refreshed;
                state.selected = None;
                state.confirming = false;
            }))
        });
    }

    pub fn render(&self, ctx: &egui::Context, colors: &ThemeColors) -> Option<Rect> {
        let mut guard = self.state.lock().unwrap();
        if !guard.open {
            return None;
        }
        let state = &mut *guard;
        let width = backups_popup_width(ctx.content_rect().width());
        let mut action = None;
        let output = show_modal(
            ctx,
            colors,
            "backups_popup",
            tr("backups"),
            width,
            (20, 18),
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);
                ui.label(tr_value("backup_account", &state.account));
                ui.label(RichText::new(&state.destination_label).weak())
                    .on_hover_text(&state.destination_label);
                ui.separator();
                let busy = file_tasks_busy() || updates_phase() == UpdatePhase::Installing;
                if busy {
                    ui.label(tr("working"));
                }
                let chosen = state.selected.filter(|index| *index < state.backups.len());
                ui.add_enabled_ui(!busy, |ui| match chosen.filter(|_| state.confirming) {
                    Some(index) => {
                        ui.label(tr_value("backup_restore_warning", &state.backups[index].date));
                        if wide_button(ui, tr("cancel"), 34.0).clicked() {
                            state.confirming = false;
                        }
                        if wide_button(ui, tr("backup_restore"), 34.0).clicked() {
                            action = Some(Action::Restore(state.backups[index].clone()));
                        }
                    }
                    None => {
                        ui.label(tr("backup_retention"));
                        Frame::new()
                            .fill(colors.child_bg)
                            .stroke(Stroke::new(1.0, colors.border))
                            .corner_radius(colors.child_rounding)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.set_height(130.0);
                                ui.spacing_mut().item_spacing.y = 4.0;
                                list_visuals(ui, colors);
                                ScrollArea::vertical()
                                    .id_salt("backup_list")
                                    .auto_shrink(false)
                                    .show(ui, |ui| {
                                        if state.backups.is_empty() {
                                            ui.label(tr("backup_empty"));
                                        }
                                        let mut picked = None;
                                        for (index, backup) in state.backups.iter().enumerate() {
                                            let label = backup_label(backup, &state.destination);
                                            if ui
                                                .selectable_label(state.selected == Some(index), label)
                                                .clicked()
                                            {
                                                picked = Some(index);
                                            }
                                        }
                                        if picked.is_some() {
                                            state.selected = picked;
                                        }
                                    });
                            });
                        ui.add_enabled_ui(chosen.is_some(), |ui| {
                            if wide_button(ui, tr("backup_restore"), 34.0).clicked() {
                                state.confirming = true;
                            }
                        });
                    }
                });
                if !state.message.is_empty() {
                    ui.label(&state.message);
                }
                if wide_button(ui, tr("update_close"), 34.0).clicked() {
                    action = Some(Action::Close);
                }
            },
        );
        if output.close {
            action = Some(Action::Close);
        }
        drop(guard);
        match action {
            Some(Action::Restore(backup)) => self.restore(backup),
            Some(Action::Close) => self.state.lock().unwrap().open = false,
            None => {}
        }
        Some(output.rect)
    }
}
