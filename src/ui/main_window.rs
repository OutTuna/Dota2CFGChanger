use crate::logic::app::{self, AccountView, PathTarget};
use crate::logic::file_tasks::{file_tasks_busy, file_tasks_start};
use crate::logic::localization::{language_index, set_language, tr, tr_value};
use crate::logic::release_info::REPOSITORY_URL;
use crate::logic::updates::{self, UpdatePhase, updates_phase};
use crate::platform::{self, FolderChoice};
use crate::ui::avatar::Avatars;
use crate::ui::backups_popup::BackupsPopup;
use crate::ui::panels::{self, ConfirmCopy};
use crate::ui::theme::{AppTheme, THEME_COUNT, Themes};
use crate::ui::{list_visuals, show_modal, wide_button};
use eframe::egui::{
    self, Align, Button, Color32, ComboBox, CornerRadius, CursorIcon, FontId, Frame, Label, Layout, Margin,
    Mesh, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, UiBuilder, Vec2,
};
use std::path::Path;
use std::sync::atomic::{AtomicI32, Ordering};

const AVATAR_SIZE: f32 = 24.0;
const ROW_HEIGHT: f32 = AVATAR_SIZE + 6.0;
const LANGUAGE_LABELS: [&str; 3] = ["RU", "UA", "EN"];
const LANGUAGE_CODES: [&str; 3] = ["ru", "uk", "en"];
const SOURCE_LINK: &str = "{source}";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyAction {
    Direct,
    Confirm,
    Ignore,
}

pub fn language_slot(index: usize) -> usize {
    match index {
        1 => 0,
        2 => 1,
        _ => 2,
    }
}

pub fn copy_action(
    source: i32,
    destination: i32,
    source_count: usize,
    destination_count: usize,
) -> CopyAction {
    match (usize::try_from(source), usize::try_from(destination)) {
        (Ok(source), Ok(destination)) if source < source_count && destination < destination_count => {
            CopyAction::Confirm
        }
        (Ok(_), Ok(_)) => CopyAction::Ignore,
        _ => CopyAction::Direct,
    }
}

pub fn filter_passes(query: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    let mut includes = 0;
    for term in query.split(',').map(str::trim).filter(|term| !term.is_empty()) {
        let term = term.to_lowercase();
        match term.strip_prefix('-') {
            Some(excluded) => {
                if !excluded.is_empty() && text.contains(excluded) {
                    return false;
                }
            }
            None => {
                if text.contains(&term) {
                    return true;
                }
                includes += 1;
            }
        }
    }
    includes == 0
}

pub fn filter_accounts(query: &str, accounts: &[AccountView]) -> Vec<usize> {
    accounts
        .iter()
        .enumerate()
        .filter(|(_, account)| filter_passes(query, &account.label))
        .map(|(index, _)| index)
        .collect()
}

pub fn status_line(status: &str, detail: &str) -> String {
    tr_value("status", &tr_value(status, detail))
}

#[derive(Debug, Clone, Default)]
pub struct AccountFilter {
    pub query: String,
    pub indices: Vec<usize>,
    generation: u64,
}

impl AccountFilter {
    pub fn refresh(&mut self, changed: bool, generation: u64, accounts: &[AccountView]) {
        if changed || self.generation != generation {
            self.indices = filter_accounts(&self.query, accounts);
            self.generation = generation;
        }
    }
}

#[derive(Default)]
pub struct MainWindow {
    pub source_filter: AccountFilter,
    pub destination_filter: AccountFilter,
    pub palette_open: bool,
    pub info_open: bool,
    pub confirm: ConfirmCopy,
    status_generation: u64,
    status_language: Option<usize>,
    status_text: String,
}

fn pick_folder(target: PathTarget, title: &'static str) {
    let apply = move |choice: FolderChoice| match choice {
        FolderChoice::Picked(path) if !path.is_empty() => {
            app::set_config_path(target, &path);
            app::save_settings();
        }
        FolderChoice::Unavailable => {
            {
                let mut data = app::DATA.lock().unwrap();
                data.status_msg = "folder_picker_missing".to_string();
                data.status_detail.clear();
            }
            app::app_status_changed();
        }
        _ => {}
    };
    if cfg!(target_os = "linux") {
        file_tasks_start(move || {
            let choice = platform::browse_for_folder(title);
            Some(Box::new(move || apply(choice)))
        });
    } else {
        apply(platform::browse_for_folder(title));
    }
}

fn paint_title(ui: &egui::Ui, position: Pos2, font: &FontId) {
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(
        "DOTA 2 CFG".to_string(),
        font.clone(),
        Color32::from_rgb(220, 40, 40),
    );
    let size = galley.size();
    painter.galley(position, galley, Color32::from_rgb(220, 40, 40));
    let line = Rect::from_min_size(
        Pos2::new(position.x, position.y + size.y + 2.0),
        Vec2::new(size.x, 2.0),
    );
    let solid = Color32::from_rgba_unmultiplied(220, 40, 40, 220);
    let clear = Color32::from_rgba_unmultiplied(180, 20, 20, 0);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(line.left_top(), solid);
    mesh.colored_vertex(line.right_top(), clear);
    mesh.colored_vertex(line.right_bottom(), clear);
    mesh.colored_vertex(line.left_bottom(), solid);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

fn path_field(ui: &mut egui::Ui, label: &str, path: &str) -> bool {
    ui.label(RichText::new(label).weak());
    let mut text = path;
    ui.add(TextEdit::singleline(&mut text).desired_width(f32::INFINITY))
        .clicked()
}

struct ListContext<'a> {
    themes: &'a Themes,
    avatars: &'a Avatars,
    generation: u64,
    height: f32,
}

fn account_list(
    ui: &mut egui::Ui,
    context: &ListContext,
    accounts: &[AccountView],
    target: PathTarget,
    filter: &mut AccountFilter,
) {
    let selected_slot: &AtomicI32 = match target {
        PathTarget::Source => &app::SELECTED_SRC,
        PathTarget::Destination => &app::SELECTED_DST,
    };
    let selected = usize::try_from(selected_slot.load(Ordering::SeqCst)).ok();
    let colors = &context.themes.colors;
    let palette = context
        .themes
        .has_palette_editor()
        .then_some(context.themes.palette);
    let search = TextEdit::singleline(&mut filter.query)
        .hint_text(tr("account_search"))
        .desired_width(f32::INFINITY);
    let changed = ui.add(search).changed();
    filter.refresh(changed, context.generation, accounts);
    Frame::new()
        .fill(colors.child_bg)
        .stroke(Stroke::new(1.0, colors.border))
        .corner_radius(colors.child_rounding)
        .inner_margin(8)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height((context.height - 18.0).max(ROW_HEIGHT));
            let scroll = ScrollArea::vertical().id_salt(("accounts", target == PathTarget::Source));
            scroll
                .auto_shrink(false)
                .show_rows(ui, ROW_HEIGHT, filter.indices.len(), |ui, rows| {
                    for &index in &filter.indices[rows] {
                        let Some(account) = accounts.get(index) else {
                            continue;
                        };
                        let chosen = selected == Some(index);
                        let (rect, response) = ui
                            .allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::click());
                        if response.clicked() {
                            selected_slot.store(index as i32, Ordering::SeqCst);
                        }
                        response.context_menu(|ui| {
                            if ui.button(tr("account_open_folder")).clicked() {
                                let base = {
                                    let data = app::DATA.lock().unwrap();
                                    match target {
                                        PathTarget::Source => data.src_path.clone(),
                                        PathTarget::Destination => data.dst_path.clone(),
                                    }
                                };
                                platform::open_external(
                                    &Path::new(&base).join(&account.id).to_string_lossy(),
                                );
                                ui.close();
                            }
                        });
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                        let pressed = response.is_pointer_button_down_on();
                        let fill = match palette {
                            Some(palette) if chosen || pressed => palette.selected_bg,
                            Some(palette) if response.hovered() => palette.hovered_bg,
                            Some(palette) => palette.child_bg,
                            None if pressed => colors.header_active,
                            None if response.hovered() => colors.header_hovered,
                            None if chosen => colors.header,
                            None => Color32::TRANSPARENT,
                        };
                        painter.rect_filled(rect, 0.0, fill);
                        let avatar = Rect::from_center_size(
                            Pos2::new(rect.left() + 5.0 + AVATAR_SIZE * 0.5, rect.center().y),
                            Vec2::splat(AVATAR_SIZE),
                        );
                        match context.avatars.get(&account.id) {
                            Some(texture) => {
                                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                                painter.image(texture.id(), avatar, uv, Color32::WHITE);
                            }
                            None => {
                                painter.rect_filled(
                                    avatar,
                                    3.0,
                                    Color32::from_rgba_unmultiplied(50, 50, 55, 220),
                                );
                                painter.rect_stroke(
                                    avatar,
                                    3.0,
                                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(80, 80, 90, 180)),
                                    StrokeKind::Inside,
                                );
                            }
                        }
                        let text_color = match palette {
                            Some(palette) => palette.text,
                            None if chosen => Color32::WHITE,
                            None => Color32::from_rgb(180, 180, 185),
                        };
                        let font = egui::TextStyle::Body.resolve(ui.style());
                        let galley = painter.layout_no_wrap(account.label.clone(), font, text_color);
                        let position = Pos2::new(
                            rect.left() + 5.0 + AVATAR_SIZE + 8.0,
                            rect.top() + (ROW_HEIGHT - galley.size().y) * 0.5,
                        );
                        painter.galley(position, galley, text_color);
                    }
                });
        });
}

impl MainWindow {
    fn header(&mut self, ui: &mut egui::Ui, themes: &mut Themes, big_font: &FontId) {
        let header = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 38.0));
        ui.allocate_rect(header, Sense::hover());
        paint_title(ui, header.min, big_font);
        let controls = Rect::from_min_max(Pos2::new(header.left(), header.top() + 6.0), header.max);
        let colors = themes.colors;
        let mut chosen_theme = None;
        let builder = UiBuilder::new()
            .max_rect(controls)
            .layout(Layout::right_to_left(Align::Center));
        ui.scope_builder(builder, |ui| {
            let current = themes.current.index();
            ComboBox::from_id_salt("theme")
                .width(174.0)
                .selected_text(themes.label(current).to_string())
                .show_ui(ui, |ui| {
                    list_visuals(ui, &colors);
                    for index in 0..THEME_COUNT {
                        if ui
                            .selectable_label(index == current, themes.label(index))
                            .clicked()
                        {
                            chosen_theme = Some(index);
                        }
                    }
                })
                .response
                .on_hover_text(tr("theme"));
            let language = language_slot(language_index());
            ComboBox::from_id_salt("language")
                .width(68.0)
                .selected_text(LANGUAGE_LABELS[language])
                .show_ui(ui, |ui| {
                    list_visuals(ui, &colors);
                    for (index, label) in LANGUAGE_LABELS.iter().enumerate() {
                        if ui.selectable_label(index == language, *label).clicked() && index != language {
                            set_language(LANGUAGE_CODES[index]);
                            app::save_settings();
                        }
                    }
                })
                .response
                .on_hover_text(tr("language"));
            if themes.has_palette_editor() {
                let button = Button::new("...").min_size(Vec2::new(38.0, 0.0));
                let response = ui.add(button).on_hover_text(tr("palette"));
                if response.clicked() {
                    self.palette_open = !self.palette_open;
                }
            }
        });
        if let Some(index) = chosen_theme {
            themes.apply(ui.ctx(), AppTheme::from_index(index as i32));
            app::save_settings();
        }
    }

    fn info_popup(&mut self, ctx: &egui::Context, themes: &Themes) {
        if !self.info_open {
            return;
        }
        let colors = &themes.colors;
        let output = show_modal(ctx, colors, "info", "Info", 280.0, (20, 18), |ui| {
            ui.label("OutTuna");
            ui.label(RichText::new(format!("Release v{}", updates::app_build_version_label())).weak());
            ui.add_space(4.0);
            if wide_button(ui, "GitHub", 32.0).clicked() {
                platform::open_external(REPOSITORY_URL);
            }
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                for word in tr("info_download_warning").split_whitespace() {
                    if word != SOURCE_LINK {
                        ui.label(word);
                        continue;
                    }
                    let text = RichText::new(tr("info_download_source"))
                        .color(colors.button_hovered)
                        .underline();
                    let link = ui
                        .add(Label::new(text).sense(Sense::click()))
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(REPOSITORY_URL);
                    if link.clicked() {
                        platform::open_external(REPOSITORY_URL);
                    }
                }
            });
        });
        if output.close {
            self.info_open = false;
        }
    }

    pub fn render(
        &mut self,
        ui: &mut egui::Ui,
        themes: &mut Themes,
        avatars: &mut Avatars,
        backups: &BackupsPopup,
        big_font: &FontId,
    ) {
        let ctx = ui.ctx().clone();
        avatars.flush_pending(&ctx);
        let full = ui.max_rect();
        match themes.background() {
            Some(texture) => {
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                ui.painter().image(texture.id(), full, uv, Color32::WHITE);
                ui.painter()
                    .rect_filled(full, 0.0, Color32::from_rgba_unmultiplied(12, 14, 18, 205));
            }
            None => {
                ui.painter().rect_filled(full, 0.0, themes.colors.window_bg);
            }
        }
        let content = full.shrink2(Vec2::new(16.0, 14.0));
        let footer = Rect::from_min_max(Pos2::new(content.left(), content.bottom() - 32.0), content.max);
        let status = Rect::from_min_max(
            Pos2::new(content.left(), footer.top() - 6.0 - 32.0),
            Pos2::new(content.right(), footer.top() - 6.0),
        );
        let scanning = app::SCANNING.load(Ordering::SeqCst)
            || file_tasks_busy()
            || updates_phase() == UpdatePhase::Installing;
        let profiles_loading = app::PROFILES_LOADING.load(Ordering::SeqCst);
        let snapshot = app::app_ui_snapshot();
        let language = language_index();
        if self.status_generation != snapshot.generation || self.status_language != Some(language) {
            self.status_generation = snapshot.generation;
            self.status_language = Some(language);
            self.status_text = status_line(&snapshot.status, &snapshot.detail);
        }

        Frame::new()
            .inner_margin(Margin::symmetric(16, 14))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                ui.spacing_mut().button_padding = Vec2::new(8.0, 6.0);
                self.header(ui, themes, big_font);
                ui.separator();

                let (source_path, destination_path) = {
                    let data = app::DATA.lock().unwrap();
                    (data.src_path.clone(), data.dst_path.clone())
                };
                ui.add_enabled_ui(!(scanning || profiles_loading), |ui| {
                    if path_field(ui, tr("source"), &source_path) {
                        pick_folder(PathTarget::Source, tr("source"));
                    }
                    ui.add_space(4.0);
                    if path_field(ui, tr("destination"), &destination_path) {
                        pick_folder(PathTarget::Destination, tr("destination"));
                    }
                    ui.add_space(4.0);
                });
                let scan_active = app::SCANNING.load(Ordering::SeqCst) || profiles_loading;
                ui.add_enabled_ui(!(scanning || scan_active), |ui| {
                    let label = if scan_active { tr("scanning") } else { tr("scan") };
                    if wide_button(ui, label, 32.0).clicked() {
                        app::start_scan();
                    }
                });

                let line = ui.text_style_height(&egui::TextStyle::Body);
                let fixed = line + (line + 12.0) + 6.0 + 38.0 + 6.0 * 5.0;
                let context = ListContext {
                    themes,
                    avatars,
                    generation: snapshot.account_generation,
                    height: status.top() - ui.cursor().top() - fixed,
                };
                let top = ui.cursor().top();
                ui.columns(2, |columns| {
                    columns[0].label(tr("from_account"));
                    account_list(
                        &mut columns[0],
                        &context,
                        &snapshot.source,
                        PathTarget::Source,
                        &mut self.source_filter,
                    );
                    columns[1].label(tr("to_account"));
                    account_list(
                        &mut columns[1],
                        &context,
                        &snapshot.destination,
                        PathTarget::Destination,
                        &mut self.destination_filter,
                    );
                });
                let divider = ui.visuals().widgets.noninteractive.bg_stroke;
                ui.painter()
                    .vline(content.center().x, top..=ui.cursor().top() - 6.0, divider);
                ui.separator();

                ui.add_enabled_ui(!scanning, |ui| {
                    if wide_button(ui, tr("copy"), 38.0).clicked() {
                        let source = app::SELECTED_SRC.load(Ordering::SeqCst);
                        let destination = app::SELECTED_DST.load(Ordering::SeqCst);
                        match copy_action(
                            source,
                            destination,
                            snapshot.source.len(),
                            snapshot.destination.len(),
                        ) {
                            CopyAction::Direct => app::copy_config(None),
                            CopyAction::Confirm => {
                                self.confirm.src_label = snapshot.source[source as usize].label.clone();
                                self.confirm.dst_label =
                                    snapshot.destination[destination as usize].label.clone();
                                app::prepare_copy_preview();
                                self.confirm.open = true;
                            }
                            CopyAction::Ignore => {}
                        }
                    }
                });

                ui.scope_builder(UiBuilder::new().max_rect(status), |ui| {
                    Frame::new()
                        .fill(themes.colors.child_bg)
                        .stroke(Stroke::new(1.0, themes.colors.border))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.set_height(18.0);
                            ui.add(Label::new(&self.status_text).truncate());
                        })
                        .response
                        .on_hover_text(&self.status_text);
                });
                let builder = UiBuilder::new()
                    .max_rect(footer)
                    .layout(Layout::left_to_right(Align::Center));
                ui.scope_builder(builder, |ui| {
                    if ui
                        .add(Button::new("Info").min_size(Vec2::new(64.0, 32.0)))
                        .clicked()
                    {
                        self.info_open = true;
                    }
                    if ui
                        .add(Button::new(tr("update_check")).min_size(Vec2::new(0.0, 32.0)))
                        .clicked()
                    {
                        updates::updates_check(true);
                    }
                    let enabled = !scanning && app::SELECTED_DST.load(Ordering::SeqCst) >= 0;
                    let button = Button::new(tr("backups")).min_size(Vec2::new(0.0, 32.0));
                    if ui.add_enabled(enabled, button).clicked() {
                        backups.open();
                    }
                });
            });

        self.info_popup(&ctx, themes);
        if self.palette_open && themes.has_palette_editor() {
            panels::render_palette_panel(&ctx, themes, &mut self.palette_open);
        }
        panels::render_confirm_copy_popup(&ctx, themes, &mut self.confirm);
    }
}
