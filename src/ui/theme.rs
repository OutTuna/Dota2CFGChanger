use crate::logic::app;
use crate::platform;
use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke, TextureHandle, TextureOptions, Vec2};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

pub const THEME_COUNT: usize = 5;
const MAX_BACKGROUND_BYTES: usize = 32 << 20;

const EMBEDDED_JSON: [&str; THEME_COUNT] = [
    include_str!("../../resources/themes/theme_dark.json"),
    include_str!("../../resources/themes/theme_indigo.json"),
    include_str!("../../resources/themes/theme_vermillion.json"),
    include_str!("../../resources/themes/theme_classic_steam.json"),
    include_str!("../../resources/themes/theme_crimson.json"),
];
const EMBEDDED_BACKGROUND: &[u8] = include_bytes!("../../resources/themes/bg_crimson.png");
const FILE_NAMES: [&str; THEME_COUNT] = [
    "theme_dark.json",
    "theme_indigo.json",
    "theme_vermillion.json",
    "theme_classic_steam.json",
    "theme_crimson.json",
];
const DEFAULT_NAMES: [&str; THEME_COUNT] = [
    "Dark (default)",
    "Indigo",
    "Vermillion",
    "Classic Steam",
    "Artem(Only)",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppTheme {
    #[default]
    Dark,
    Indigo,
    Vermillion,
    ClassicSteam,
    Crimson,
}

impl AppTheme {
    pub const ALL: [AppTheme; THEME_COUNT] = [
        AppTheme::Dark,
        AppTheme::Indigo,
        AppTheme::Vermillion,
        AppTheme::ClassicSteam,
        AppTheme::Crimson,
    ];

    pub fn from_index(index: i32) -> Self {
        usize::try_from(index)
            .ok()
            .and_then(|index| Self::ALL.get(index).copied())
            .unwrap_or_default()
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub child_bg: Color32,
    pub selected_bg: Color32,
    pub hovered_bg: Color32,
    pub text: Color32,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            child_bg: color([0.12, 0.05, 0.05, 1.0]),
            selected_bg: color([0.55, 0.08, 0.08, 1.0]),
            hovered_bg: color([0.30, 0.06, 0.06, 1.0]),
            text: color([0.95, 0.88, 0.88, 1.0]),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeData {
    pub name: String,
    pub has_palette_editor: bool,
    pub background_image: String,
    pub palette: Palette,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeColors {
    pub window_bg: Color32,
    pub child_bg: Color32,
    pub popup_bg: Color32,
    pub border: Color32,
    pub frame_bg: Color32,
    pub title_bg: Color32,
    pub button_hovered: Color32,
    pub header: Color32,
    pub header_hovered: Color32,
    pub header_active: Color32,
    pub text_disabled: Color32,
    pub child_rounding: f32,
}

pub fn color(value: [f32; 4]) -> Color32 {
    let channel = |component: f32| (component.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(
        channel(value[0]),
        channel(value[1]),
        channel(value[2]),
        channel(value[3]),
    )
}

fn json_color(value: Option<&Value>, fallback: Color32) -> Color32 {
    let Some(items) = value.and_then(Value::as_array) else {
        return fallback;
    };
    let mut parts = [0.0f32; 4];
    for (part, item) in parts.iter_mut().zip(items) {
        match item.as_f64() {
            Some(number) => *part = number as f32,
            None => return fallback,
        }
    }
    if items.len() < 4 { fallback } else { color(parts) }
}

fn json_vec2(value: Option<&Value>, fallback: Vec2) -> Vec2 {
    match value.and_then(Value::as_array).map(Vec::as_slice) {
        Some([x, y, ..]) => match (x.as_f64(), y.as_f64()) {
            (Some(x), Some(y)) => Vec2::new(x as f32, y as f32),
            _ => fallback,
        },
        _ => fallback,
    }
}

fn valid_theme_value(value: &Value) -> bool {
    match value {
        Value::Number(_) => true,
        Value::Array(items) => items.len() >= 2 && items.iter().all(Value::is_number),
        _ => false,
    }
}

fn valid_custom_theme(embedded: &Value, custom: &Value) -> bool {
    let Some(object) = custom.as_object() else {
        return false;
    };
    if ["name", "description", "background_image"]
        .iter()
        .any(|key| object.get(*key).is_some_and(|value| !value.is_string()))
    {
        return false;
    }
    if object
        .get("has_palette_editor")
        .is_some_and(|value| !value.is_boolean())
    {
        return false;
    }
    for section in ["style", "colors", "palette"] {
        let Some(values) = object.get(section) else {
            continue;
        };
        let Some(values) = values.as_object() else {
            return false;
        };
        for (key, value) in values {
            if !valid_theme_value(value) {
                return false;
            }
            if let Some(original) = embedded.get(section).and_then(|items| items.get(key)) {
                let matches = match original.as_array() {
                    Some(items) => value.as_array().is_some_and(|custom| custom.len() == items.len()),
                    None => value.is_number(),
                };
                if !matches {
                    return false;
                }
            }
            if section != "style" && value.as_array().is_none_or(|items| items.len() != 4) {
                return false;
            }
        }
    }
    true
}

fn merge_patch(target: &mut Value, patch: &Value) {
    let Some(patch) = patch.as_object() else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Default::default());
    }
    if let Some(target) = target.as_object_mut() {
        for (key, value) in patch {
            if value.is_null() {
                target.remove(key);
            } else {
                merge_patch(target.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
    }
}

pub fn merge_custom_theme(embedded: &str, custom: &str) -> Value {
    let mut result: Value = serde_json::from_str(embedded).unwrap_or(Value::Null);
    if let Ok(custom) = serde_json::from_str::<Value>(custom)
        && valid_custom_theme(&result, &custom)
    {
        merge_patch(&mut result, &custom);
    }
    result
}

pub fn load_theme_json(index: usize, folder: &Path) -> Value {
    let index = index.min(THEME_COUNT - 1);
    match std::fs::read_to_string(folder.join(FILE_NAMES[index])) {
        Ok(custom) => merge_custom_theme(EMBEDDED_JSON[index], &custom),
        Err(_) => serde_json::from_str(EMBEDDED_JSON[index]).unwrap_or(Value::Null),
    }
}

pub fn theme_metadata(index: usize, json: &Value) -> ThemeData {
    let index = index.min(THEME_COUNT - 1);
    let text = |key: &str, fallback: &str| {
        json.get(key)
            .and_then(Value::as_str)
            .unwrap_or(fallback)
            .to_string()
    };
    let last = index == THEME_COUNT - 1;
    let defaults = Palette::default();
    let palette = json.get("palette").filter(|value| value.is_object());
    let entry = |key: &str, fallback: Color32| json_color(palette.and_then(|items| items.get(key)), fallback);
    ThemeData {
        name: text("name", DEFAULT_NAMES[index]),
        has_palette_editor: json
            .get("has_palette_editor")
            .and_then(Value::as_bool)
            .unwrap_or(last),
        background_image: text("background_image", if last { "bg_crimson.png" } else { "" }),
        palette: Palette {
            child_bg: entry("child_bg", defaults.child_bg),
            selected_bg: entry("selected_bg", defaults.selected_bg),
            hovered_bg: entry("hovered_bg", defaults.hovered_bg),
            text: entry("text", defaults.text),
        },
    }
}

fn default_colors() -> BTreeMap<&'static str, Color32> {
    [
        ("WindowBg", [0.06, 0.06, 0.06, 0.94]),
        ("ChildBg", [0.0, 0.0, 0.0, 0.0]),
        ("PopupBg", [0.08, 0.08, 0.08, 0.94]),
        ("Border", [0.43, 0.43, 0.50, 0.50]),
        ("FrameBg", [0.16, 0.29, 0.48, 0.54]),
        ("FrameBgHovered", [0.26, 0.59, 0.98, 0.40]),
        ("FrameBgActive", [0.26, 0.59, 0.98, 0.67]),
        ("TitleBgActive", [0.16, 0.29, 0.48, 1.0]),
        ("Button", [0.26, 0.59, 0.98, 0.40]),
        ("ButtonHovered", [0.26, 0.59, 0.98, 1.0]),
        ("ButtonActive", [0.06, 0.53, 0.98, 1.0]),
        ("Header", [0.26, 0.59, 0.98, 0.31]),
        ("HeaderHovered", [0.26, 0.59, 0.98, 0.80]),
        ("HeaderActive", [0.26, 0.59, 0.98, 1.0]),
        ("Separator", [0.43, 0.43, 0.50, 0.50]),
        ("TextSelectedBg", [0.26, 0.59, 0.98, 0.35]),
        ("Text", [1.0, 1.0, 1.0, 1.0]),
        ("TextDisabled", [0.50, 0.50, 0.50, 1.0]),
    ]
    .into_iter()
    .map(|(name, value)| (name, color(value)))
    .collect()
}

fn radius(value: f32) -> CornerRadius {
    CornerRadius::same(value.clamp(0.0, 255.0).round() as u8)
}

fn margin(value: Vec2) -> Margin {
    Margin::symmetric(
        value.x.clamp(0.0, 127.0).round() as i8,
        value.y.clamp(0.0, 127.0).round() as i8,
    )
}

pub fn apply_theme_json(style: &mut egui::Style, json: &Value) -> ThemeColors {
    let section = json.get("style").filter(|value| value.is_object());
    let number = |key: &str, fallback: f32| {
        section
            .and_then(|items| items.get(key))
            .and_then(Value::as_f64)
            .map_or(fallback, |value| value as f32)
    };
    let pair = |key: &str, fallback: Vec2| json_vec2(section.and_then(|items| items.get(key)), fallback);
    let mut colors = default_colors();
    if let Some(custom) = json.get("colors").and_then(Value::as_object) {
        for (name, fallback) in colors.iter_mut() {
            *fallback = json_color(custom.get(*name), *fallback);
        }
    }
    let frame_rounding = radius(number("FrameRounding", 0.0));
    let frame_border = number("FrameBorderSize", 0.0);
    let frame_stroke = if frame_border > 0.0 {
        Stroke::new(frame_border, colors["Border"])
    } else {
        Stroke::NONE
    };
    let text = colors["Text"];

    style.spacing = egui::Spacing::default();
    style.spacing.window_margin = margin(pair("WindowPadding", Vec2::new(8.0, 8.0)));
    style.spacing.menu_margin = style.spacing.window_margin;
    style.spacing.button_padding = pair("FramePadding", Vec2::new(4.0, 3.0));
    style.spacing.item_spacing = pair("ItemSpacing", Vec2::new(8.0, 4.0));
    style.spacing.indent = number("IndentSpacing", 21.0);
    style.spacing.interact_size.y = 16.0 + style.spacing.button_padding.y * 2.0;
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    style.spacing.scroll.bar_width = number("ScrollbarSize", 14.0);

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = colors["WindowBg"];
    visuals.window_fill = colors["PopupBg"];
    visuals.window_stroke = Stroke::new(number("WindowBorderSize", 1.0), colors["Border"]);
    visuals.window_corner_radius = radius(number("WindowRounding", 0.0));
    visuals.menu_corner_radius = radius(number("PopupRounding", 0.0));
    visuals.window_shadow = egui::Shadow::NONE;
    visuals.popup_shadow = egui::Shadow::NONE;
    visuals.faint_bg_color = colors["ChildBg"];
    visuals.extreme_bg_color = colors["FrameBg"];
    visuals.text_edit_bg_color = Some(colors["FrameBg"]);
    visuals.selection.bg_fill = colors["TextSelectedBg"];
    visuals.selection.stroke = Stroke::new(1.0, text);
    visuals.hyperlink_color = colors["ButtonHovered"];
    visuals.weak_text_color = Some(colors["TextDisabled"]);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, colors["Separator"]);
    visuals.widgets.noninteractive.bg_fill = colors["WindowBg"];
    visuals.widgets.noninteractive.weak_bg_fill = colors["WindowBg"];
    for (widget, fill) in [
        (&mut visuals.widgets.inactive, colors["Button"]),
        (&mut visuals.widgets.hovered, colors["ButtonHovered"]),
        (&mut visuals.widgets.active, colors["ButtonActive"]),
        (&mut visuals.widgets.open, colors["FrameBgActive"]),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = frame_stroke;
        widget.expansion = 0.0;
    }
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = frame_rounding;
        widget.fg_stroke = Stroke::new(1.0, text);
    }
    style.visuals = visuals;

    ThemeColors {
        window_bg: colors["WindowBg"],
        child_bg: colors["ChildBg"],
        popup_bg: colors["PopupBg"],
        border: colors["Border"],
        frame_bg: colors["FrameBg"],
        title_bg: colors["TitleBgActive"],
        button_hovered: colors["ButtonHovered"],
        header: colors["Header"],
        header_hovered: colors["HeaderHovered"],
        header_active: colors["HeaderActive"],
        text_disabled: colors["TextDisabled"],
        child_rounding: number("ChildRounding", 0.0),
    }
}

pub fn themes_dir() -> PathBuf {
    let folder = platform::config_dir().join("themes");
    if folder.is_dir() {
        folder
    } else {
        platform::exe_dir().join("themes")
    }
}

pub struct Themes {
    pub data: [ThemeData; THEME_COUNT],
    pub current: AppTheme,
    pub palette: Palette,
    pub colors: ThemeColors,
    folder: Option<PathBuf>,
    background: Option<TextureHandle>,
}

impl Themes {
    pub fn new(folder: Option<PathBuf>) -> Self {
        let resolved = folder.clone().unwrap_or_else(themes_dir);
        let data = std::array::from_fn(|index| theme_metadata(index, &load_theme_json(index, &resolved)));
        let colors = apply_theme_json(&mut egui::Style::default(), &load_theme_json(0, &resolved));
        Self {
            data,
            current: AppTheme::Dark,
            palette: Palette::default(),
            colors,
            folder,
            background: None,
        }
    }

    fn folder(&self) -> PathBuf {
        self.folder.clone().unwrap_or_else(themes_dir)
    }

    pub fn label(&self, index: usize) -> &str {
        if index == 0 {
            "Dark"
        } else {
            self.data.get(index).map_or("Dark", |data| data.name.as_str())
        }
    }

    pub fn has_palette_editor(&self) -> bool {
        self.data[self.current.index()].has_palette_editor
    }

    pub fn default_palette(&self) -> Palette {
        self.data[self.current.index()].palette
    }

    pub fn background(&self) -> Option<&TextureHandle> {
        if self.data[self.current.index()].background_image.is_empty() {
            None
        } else {
            self.background.as_ref()
        }
    }

    pub fn apply(&mut self, ctx: &egui::Context, theme: AppTheme) {
        let index = theme.index();
        let folder = self.folder();
        let json = load_theme_json(index, &folder);
        self.current = theme;
        app::THEME.store(index as i32, Ordering::SeqCst);
        self.data[index] = theme_metadata(index, &json);
        let mut style = (*ctx.global_style()).clone();
        self.colors = apply_theme_json(&mut style, &json);
        ctx.set_theme(egui::Theme::Dark);
        ctx.all_styles_mut(|target| *target = style.clone());
        if self.background.is_none() && !self.data[index].background_image.is_empty() {
            self.background = load_background(ctx, &folder.join(&self.data[index].background_image));
        }
        if self.data[index].has_palette_editor {
            self.palette = self.data[index].palette;
        }
    }

    pub fn shutdown(&mut self) {
        self.background = None;
    }
}

fn load_background(ctx: &egui::Context, path: &Path) -> Option<TextureHandle> {
    let custom = std::fs::read(path)
        .ok()
        .filter(|bytes| !bytes.is_empty() && bytes.len() <= MAX_BACKGROUND_BYTES)
        .and_then(|bytes| image::load_from_memory(&bytes).ok());
    let decoded = custom
        .or_else(|| image::load_from_memory(EMBEDDED_BACKGROUND).ok())?
        .to_rgba8();
    let size = [decoded.width() as usize, decoded.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, decoded.as_raw());
    Some(ctx.load_texture("theme_background", pixels, TextureOptions::LINEAR))
}
