pub mod avatar;
pub mod backups_popup;
pub mod main_window;
pub mod panels;
pub mod success_popup;
pub mod theme;
pub mod update_popup;

use crate::logic::file_tasks::{file_tasks_busy, file_tasks_poll};
use crate::logic::updates::{self, UpdatePhase};
use crate::logic::{app, ui_events, update_install};
use crate::platform;
use avatar::Avatars;
use backups_popup::BackupsPopup;
use eframe::egui::{
    self, Align, Button, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Id, Layout,
    Margin, Modal, Rect, Response, TextStyle, ViewportBuilder, ViewportCommand,
};
use main_window::MainWindow;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use theme::{AppTheme, ThemeColors, Themes};

pub const WINDOW_SIZE: [f32; 2] = [720.0, 600.0];
const APP_ID: &str = "DotaManager";
const BOLD_FAMILY: &str = "bold";
const WINDOW_ERROR: &str =
    "Cannot open the application window. A working OpenGL driver and display are required.";

pub struct ModalOutput<R> {
    pub close: bool,
    pub rect: Rect,
    pub inner: R,
}

pub fn window_title() -> String {
    format!("Dota 2 CFG Changer (v{})", updates::app_build_version_label())
}

pub fn window_error_message(detail: &str) -> String {
    if detail.is_empty() {
        WINDOW_ERROR.to_string()
    } else {
        format!("{WINDOW_ERROR}\n{detail}")
    }
}

pub fn wide_button(ui: &mut egui::Ui, text: &str, height: f32) -> Response {
    ui.add_sized([ui.available_width(), height], Button::new(text))
}

pub fn list_visuals(ui: &mut egui::Ui, colors: &ThemeColors) {
    let visuals = ui.visuals_mut();
    visuals.selection.bg_fill = colors.header;
    visuals.widgets.hovered.weak_bg_fill = colors.header_hovered;
    visuals.widgets.active.weak_bg_fill = colors.header_active;
}

pub fn show_modal<R>(
    ctx: &egui::Context,
    colors: &ThemeColors,
    id: &str,
    title: &str,
    width: f32,
    padding: (i8, i8),
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> ModalOutput<R> {
    let style = ctx.global_style();
    let corner = style.visuals.window_corner_radius;
    let frame = Frame::new()
        .fill(colors.popup_bg)
        .stroke(style.visuals.window_stroke)
        .corner_radius(corner);
    let mut close = false;
    let response = Modal::new(Id::unique(id)).frame(frame).show(ctx, |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 0.0;
        Frame::new()
            .fill(colors.title_bg)
            .corner_radius(CornerRadius {
                nw: corner.nw,
                ne: corner.ne,
                sw: 0,
                se: 0,
            })
            .inner_margin(Margin::symmetric(10, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(title);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui.add(Button::new("x").frame(false)).clicked();
                    });
                });
            });
        Frame::new()
            .inner_margin(Margin::symmetric(padding.0, padding.1))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = style.spacing.item_spacing;
                content(ui)
            })
            .inner
    });
    ModalOutput {
        close,
        rect: response.response.rect,
        inner: response.inner,
    }
}

pub fn install_fonts(ctx: &egui::Context, fonts: &platform::FontPaths) -> FontId {
    let mut definitions = FontDefinitions::default();
    let mut load = |name: &str, path: &str| {
        let bytes = (!path.is_empty()).then(|| std::fs::read(path).ok()).flatten()?;
        definitions
            .font_data
            .insert(name.to_string(), Arc::new(FontData::from_owned(bytes)));
        Some(name.to_string())
    };
    let regular = load("regular", &fonts.regular);
    let bold = load(BOLD_FAMILY, &fonts.bold);
    if let Some(name) = regular {
        definitions
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, name);
    }
    let fallback = definitions
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let big = match bold {
        Some(name) => {
            let family = FontFamily::Name(BOLD_FAMILY.into());
            definitions
                .families
                .insert(family.clone(), std::iter::once(name).chain(fallback).collect());
            FontId::new(28.0, family)
        }
        None => FontId::proportional(16.0),
    };
    ctx.set_fonts(definitions);
    let heading = big.clone();
    ctx.all_styles_mut(move |style| {
        for text_style in [TextStyle::Small, TextStyle::Body, TextStyle::Button] {
            style.text_styles.insert(text_style, FontId::proportional(16.0));
        }
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(16.0));
        style.text_styles.insert(TextStyle::Heading, heading.clone());
    });
    big
}

pub struct UiState {
    pub themes: Themes,
    pub avatars: Avatars,
    pub main: MainWindow,
    pub backups: BackupsPopup,
    pub big_font: FontId,
}

impl UiState {
    pub fn new(ctx: &egui::Context, fonts: &platform::FontPaths, themes_folder: Option<PathBuf>) -> Self {
        let big_font = install_fonts(ctx, fonts);
        let mut themes = Themes::new(themes_folder);
        themes.apply(ctx, AppTheme::from_index(app::THEME.load(Ordering::SeqCst)));
        Self {
            themes,
            avatars: Avatars::default(),
            main: MainWindow::default(),
            backups: BackupsPopup::default(),
            big_font,
        }
    }

    pub fn render(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.main.render(
            ui,
            &mut self.themes,
            &mut self.avatars,
            &self.backups,
            &self.big_font,
        );
        success_popup::render(&ctx, &self.big_font);
        update_popup::render(&ctx, &self.themes.colors);
        self.backups.render(&ctx, &self.themes.colors);
    }
}

struct DotaApp {
    state: UiState,
    arguments: Vec<String>,
    presented: bool,
    confirmed: bool,
}

impl DotaApp {
    fn new(creation: &eframe::CreationContext<'_>, arguments: Vec<String>) -> Self {
        let ctx = creation.egui_ctx.clone();
        ui_events::set_wake(Some(Box::new(move || ctx.request_repaint())));
        let state = UiState::new(&creation.egui_ctx, &platform::find_font_paths(), None);
        let install_error = update_install::update_install_startup_error(&arguments);
        if install_error.is_empty() {
            updates::updates_check(false);
        } else {
            updates::updates_install_error(&install_error);
        }
        Self {
            state,
            arguments,
            presented: false,
            confirmed: false,
        }
    }
}

impl eframe::App for DotaApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ui_events::DIRTY.store(false, Ordering::SeqCst);
        if self.presented && !self.confirmed {
            update_install::update_install_confirm_started(&self.arguments);
            self.confirmed = true;
        }
        file_tasks_poll();
        if !file_tasks_busy()
            && !app::SCANNING.load(Ordering::SeqCst)
            && updates::updates_phase() == UpdatePhase::Downloaded
        {
            updates::updates_install();
        }
        if updates::updates_should_exit() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.state.render(ui);
        if !self.presented {
            self.presented = true;
            ui.ctx().request_repaint();
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        app::app_request_stop();
        self.state.avatars.request_stop();
        updates::updates_request_stop();
        updates::updates_shutdown();
        self.state.avatars.shutdown();
        app::app_shutdown();
        ui_events::set_wake(None);
        self.state.themes.shutdown();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.09, 0.09, 0.10, 1.0]
    }
}

fn window_icon() -> Option<egui::IconData> {
    let decoded = image::load_from_memory(include_bytes!("../../resources/icons/dotamanager.png")).ok()?;
    let pixels = decoded.to_rgba8();
    Some(egui::IconData {
        width: pixels.width(),
        height: pixels.height(),
        rgba: pixels.into_raw(),
    })
}

pub fn run(arguments: Vec<String>) -> i32 {
    if let Some(code) = update_install::update_helper_dispatch(&arguments) {
        return code;
    }
    update_install::cleanup_update_installers();
    update_install::cleanup_update_downloads(updates::app_version());
    app::load_settings();

    let mut viewport = ViewportBuilder::default()
        .with_title(window_title())
        .with_inner_size(WINDOW_SIZE)
        .with_resizable(false)
        .with_maximize_button(false)
        .with_app_id(APP_ID);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let result = eframe::run_native(
        APP_ID,
        options,
        Box::new(move |creation| Ok(Box::new(DotaApp::new(creation, arguments)))),
    );
    match result {
        Ok(()) => 0,
        Err(error) => {
            ui_events::set_wake(None);
            platform::show_fatal_error(&window_error_message(&error.to_string()));
            1
        }
    }
}
