//! Shared desktop design system: tokens, typography, components and the
//! locally drawn vector icon set. Every page should build from these pieces
//! instead of hard-coding colours or sizes.
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontData, FontFamily, FontId, Frame, Margin, Painter, Pos2,
    Rect, Response, RichText, Rounding, Sense, Shape, Stroke, TextStyle, Ui, Vec2,
};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

// ── Palette ─────────────────────────────────────────────────────────────────

/// Every colour the interface uses, for one appearance. Pages read colours
/// through the accessor functions below so light and dark stay in step.
pub struct Palette {
    pub dark: bool,
    /// Window chrome and sidebar.
    pub bg: Color32,
    /// Main content and cards.
    pub surface: Color32,
    /// Recessed areas: list rows, drop zones, wells.
    pub sunken: Color32,
    /// Hover fill for quiet controls.
    pub hover: Color32,
    pub line: Color32,
    pub line_strong: Color32,
    pub line_hover: Color32,
    pub text: Color32,
    pub text_2: Color32,
    pub muted: Color32,
    pub faint: Color32,
    /// Accent for text, icons, strokes and progress.
    pub accent: Color32,
    /// Accent behind white text (primary buttons, selected step).
    pub accent_solid: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub accent_line: Color32,
    pub selection: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub danger_line: Color32,
    /// Category hues: icons and tiles only, never body text.
    pub hue_audio: Color32,
    pub hue_image: Color32,
    pub hue_pdf: Color32,
    pub hue_subtitle: Color32,
    pub hue_document: Color32,
    pub hue_download: Color32,
    /// App mark in the sidebar: tile and its lighter top half.
    pub brand: Color32,
    pub brand_top: Color32,
    /// How far a hue is mixed into the surface for icon tiles.
    pub wash: f32,
    /// Alpha of drop shadows.
    pub shadow: u8,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub const LIGHT: Palette = Palette {
    dark: false,
    bg: rgb(240, 240, 243),
    surface: rgb(255, 255, 255),
    sunken: rgb(248, 248, 250),
    hover: rgb(238, 238, 242),
    line: rgb(230, 230, 235),
    line_strong: rgb(212, 212, 220),
    line_hover: rgb(190, 190, 202),
    text: rgb(17, 17, 24),
    text_2: rgb(63, 63, 74),
    muted: rgb(110, 110, 122),
    faint: rgb(160, 160, 171),
    accent: rgb(91, 91, 214),
    accent_solid: rgb(91, 91, 214),
    accent_hover: rgb(76, 76, 196),
    accent_soft: rgb(239, 239, 253),
    accent_line: rgb(201, 203, 245),
    selection: rgb(224, 224, 250),
    success: rgb(21, 128, 61),
    success_soft: rgb(236, 253, 243),
    warning: rgb(180, 83, 9),
    warning_soft: rgb(255, 247, 230),
    danger: rgb(190, 28, 28),
    danger_soft: rgb(254, 242, 242),
    danger_line: rgb(252, 202, 202),
    hue_audio: rgb(219, 39, 119),
    hue_image: rgb(5, 150, 105),
    hue_pdf: rgb(229, 72, 77),
    hue_subtitle: rgb(217, 119, 6),
    hue_document: rgb(8, 145, 178),
    hue_download: rgb(124, 58, 237),
    brand: rgb(17, 17, 24),
    brand_top: rgb(40, 40, 52),
    wash: 0.9,
    shadow: 22,
};

pub const DARK: Palette = Palette {
    dark: true,
    bg: rgb(13, 13, 16),
    surface: rgb(24, 24, 28),
    sunken: rgb(19, 19, 22),
    hover: rgb(36, 36, 42),
    line: rgb(42, 42, 49),
    line_strong: rgb(60, 60, 69),
    line_hover: rgb(82, 82, 94),
    text: rgb(236, 236, 241),
    text_2: rgb(196, 196, 205),
    muted: rgb(150, 150, 162),
    faint: rgb(104, 104, 115),
    accent: rgb(147, 147, 247),
    accent_solid: rgb(91, 91, 214),
    accent_hover: rgb(110, 110, 226),
    accent_soft: rgb(40, 40, 70),
    accent_line: rgb(70, 70, 140),
    selection: rgb(52, 52, 104),
    success: rgb(79, 199, 140),
    success_soft: rgb(20, 42, 31),
    warning: rgb(242, 169, 78),
    warning_soft: rgb(45, 33, 18),
    danger: rgb(244, 123, 126),
    danger_soft: rgb(50, 24, 26),
    danger_line: rgb(92, 38, 42),
    hue_audio: rgb(240, 112, 176),
    hue_image: rgb(66, 206, 156),
    hue_pdf: rgb(244, 123, 126),
    hue_subtitle: rgb(242, 182, 66),
    hue_document: rgb(70, 198, 224),
    hue_download: rgb(170, 142, 250),
    brand: rgb(44, 44, 54),
    brand_top: rgb(62, 62, 74),
    wash: 0.84,
    shadow: 90,
};

static DARK_ACTIVE: AtomicBool = AtomicBool::new(false);

/// The palette currently on screen.
pub fn palette() -> &'static Palette {
    if DARK_ACTIVE.load(Ordering::Relaxed) {
        &DARK
    } else {
        &LIGHT
    }
}

pub fn is_dark() -> bool {
    palette().dark
}

macro_rules! colour_tokens {
    ($($name:ident),* $(,)?) => {
        $(
            #[doc = concat!("`", stringify!($name), "` in the current palette.")]
            pub fn $name() -> Color32 {
                palette().$name
            }
        )*
    };
}

colour_tokens!(
    bg,
    surface,
    sunken,
    hover,
    line,
    line_strong,
    line_hover,
    text,
    text_2,
    muted,
    faint,
    accent,
    accent_solid,
    accent_hover,
    accent_soft,
    accent_line,
    success,
    success_soft,
    warning,
    warning_soft,
    danger,
    danger_soft,
    danger_line,
    hue_audio,
    hue_image,
    hue_pdf,
    hue_subtitle,
    hue_document,
    hue_download,
);

/// Video uses the accent hue.
pub fn hue_video() -> Color32 {
    palette().accent
}

// ── Appearance ──────────────────────────────────────────────────────────────

/// The user's appearance preference. `System` follows the operating system.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Appearance {
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|appearance| appearance.key() == key)
    }
}

static APPEARANCE: AtomicU8 = AtomicU8::new(0);

pub fn appearance() -> Appearance {
    Appearance::ALL[APPEARANCE.load(Ordering::Relaxed) as usize % 3]
}

fn appearance_path() -> Option<std::path::PathBuf> {
    crate::os::config_file("appearance.json")
}

/// Read the saved preference. `VTK_THEME` overrides it for screenshot runs.
fn load_appearance() -> Appearance {
    if std::env::var_os("VTK_SCREENSHOT").is_some() {
        if let Some(appearance) = std::env::var("VTK_THEME")
            .ok()
            .and_then(|key| Appearance::from_key(&key))
        {
            return appearance;
        }
    }
    appearance_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|json| serde_json::from_str::<serde_json::Value>(&json).ok())
        .and_then(|value| Appearance::from_key(value.get("appearance")?.as_str()?))
        .unwrap_or(Appearance::System)
}

/// Remember the preference for both windows and future launches.
pub fn set_appearance(appearance: Appearance) -> std::io::Result<()> {
    let index = Appearance::ALL
        .iter()
        .position(|item| *item == appearance)
        .unwrap_or(0);
    APPEARANCE.store(index as u8, Ordering::Relaxed);
    let Some(path) = appearance_path() else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(
        path,
        serde_json::json!({ "appearance": appearance.key() }).to_string(),
    )
}

/// Keep the on-screen palette in step with the preference and the OS theme.
///
/// Cheap enough for every frame. It also re-applies our style if eframe has
/// replaced it with stock visuals after a system theme change.
pub fn sync(ctx: &egui::Context, system: Option<eframe::Theme>) {
    let dark = match appearance() {
        Appearance::System => system == Some(eframe::Theme::Dark),
        Appearance::Light => false,
        Appearance::Dark => true,
    };
    let wanted = if dark { &DARK } else { &LIGHT };
    let replaced = ctx.style().visuals.panel_fill != wanted.surface;
    if dark != is_dark() || replaced {
        DARK_ACTIVE.store(dark, Ordering::Relaxed);
        apply_style(ctx);
        ctx.request_repaint();
    }
}

/// Mix two colours; `amount` 0 keeps `from`, 1 gives `to`.
pub fn mix(from: Color32, to: Color32, amount: f32) -> Color32 {
    let channel = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amount).round() as u8;
    Color32::from_rgb(
        channel(from.r(), to.r()),
        channel(from.g(), to.g()),
        channel(from.b(), to.b()),
    )
}

/// A hue washed into the surface, for icon tiles and soft fills.
pub fn wash(hue: Color32) -> Color32 {
    mix(hue, palette().surface, palette().wash)
}

/// WCAG relative-luminance contrast ratio between two colours.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    fn luminance(color: Color32) -> f32 {
        let linear = |c: u8| {
            let c = c as f32 / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
    }
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

// ── Shape ───────────────────────────────────────────────────────────────────
pub const RADIUS_SM: f32 = 6.0;
pub const RADIUS: f32 = 8.0;
pub const RADIUS_LG: f32 = 12.0;
pub const CONTROL_HEIGHT: f32 = 34.0;
/// Comfortable reading width for form pages.
pub const FORM_WIDTH: f32 = 880.0;

const SEMIBOLD: &str = "dm-sans-semibold";
const BOLD: &str = "dm-sans-bold";

#[derive(Clone, Copy)]
pub enum Icon {
    Home,
    Video,
    Audio,
    Image,
    Folder,
    Add,
    Check,
    Queue,
    Settings,
    Search,
    Upload,
    Arrow,
    Grid,
    Scissors,
    Pdf,
    Subtitles,
    Document,
    Download,
    ChevronRight,
    ChevronLeft,
    Close,
    Link,
    Sparkle,
    Play,
    Shield,
    CheckCircle,
    Info,
    Alert,
    Warning,
    Copy,
    External,
    Clock,
    Sun,
    Moon,
    Contrast,
    /// ⌘, for shortcut hints.
    Command,
    /// ↵, for shortcut hints.
    Return,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

impl Tone {
    fn colors(self) -> (Color32, Color32) {
        let p = palette();
        match self {
            Tone::Neutral => (p.hover, p.text_2),
            Tone::Accent => (p.accent_soft, p.accent),
            Tone::Success => (p.success_soft, p.success),
            Tone::Warning => (p.warning_soft, p.warning),
            Tone::Danger => (p.danger_soft, p.danger),
        }
    }
}

/// Medium-weight UI text.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Display weight for page titles.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Install fonts, sizes and the palette that matches `system` and the saved
/// preference. Call once from the app creator.
pub fn configure(ctx: &egui::Context, system: Option<eframe::Theme>) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "dm-sans".into(),
        FontData::from_static(include_bytes!("../../../assets/fonts/DM-Sans.ttf")),
    );
    fonts.font_data.insert(
        SEMIBOLD.into(),
        FontData::from_static(include_bytes!("../../../assets/fonts/DM-Sans-SemiBold.ttf")),
    );
    fonts.font_data.insert(
        BOLD.into(),
        FontData::from_static(include_bytes!("../../../assets/fonts/DM-Sans-Bold.ttf")),
    );
    // egui's bundled Hack face covers key symbols such as ↵ and ⇧.
    let mut fallbacks = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    fallbacks.push("Hack".into());
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "dm-sans".into());
    proportional.push("Hack".into());
    for (family, face) in [(SEMIBOLD, SEMIBOLD), (BOLD, BOLD)] {
        let mut stack = vec![face.to_string()];
        stack.extend(fallbacks.iter().cloned());
        fonts
            .families
            .insert(FontFamily::Name(family.into()), stack);
    }
    #[cfg(target_os = "macos")]
    if let Ok(bytes) = std::fs::read("/System/Library/Fonts/STHeiti Medium.ttc") {
        fonts
            .font_data
            .insert("system-cjk".into(), FontData::from_owned(bytes));
        for family in [
            FontFamily::Proportional,
            FontFamily::Name(SEMIBOLD.into()),
            FontFamily::Name(BOLD.into()),
        ] {
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(1, "system-cjk".into());
        }
    }
    ctx.set_fonts(fonts);
    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(13.5)),
        (TextStyle::Heading, semibold(16.0)),
        (TextStyle::Monospace, FontId::monospace(12.5)),
    ]
    .into();

    let spacing = &mut style.spacing;
    spacing.item_spacing = vec2(8.0, 10.0);
    spacing.button_padding = vec2(14.0, 7.0);
    spacing.interact_size = vec2(32.0, 30.0);
    spacing.text_edit_width = 320.0;
    spacing.combo_width = 180.0;
    spacing.slider_width = 200.0;
    spacing.indent = 18.0;
    spacing.icon_width = 16.0;
    spacing.icon_width_inner = 9.0;
    spacing.icon_spacing = 8.0;
    spacing.window_margin = Margin::same(14.0);
    spacing.menu_margin = Margin::same(6.0);
    spacing.combo_height = 280.0;
    spacing.scroll = egui::style::ScrollStyle::thin();
    ctx.set_style(style);

    let saved = load_appearance();
    let index = Appearance::ALL
        .iter()
        .position(|item| *item == saved)
        .unwrap_or(0);
    APPEARANCE.store(index as u8, Ordering::Relaxed);
    // Force the first application even if the palette flag already matches.
    DARK_ACTIVE.store(
        !matches!(system, Some(eframe::Theme::Dark)),
        Ordering::Relaxed,
    );
    sync(ctx, system);
    apply_style(ctx);
}

/// Rebuild egui's visuals from the current palette.
fn apply_style(ctx: &egui::Context) {
    let p = palette();
    let mut style = (*ctx.style()).clone();
    let v = &mut style.visuals;
    *v = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.override_text_color = None;
    v.panel_fill = p.surface;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.surface;
    v.faint_bg_color = p.sunken;
    v.code_bg_color = p.hover;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.danger;
    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);
    v.text_cursor = Stroke::new(1.5_f32, p.accent);
    v.window_rounding = RADIUS_LG.into();
    v.menu_rounding = RADIUS.into();
    v.window_stroke = Stroke::new(1.0_f32, p.line);
    v.window_shadow = egui::epaint::Shadow {
        extrusion: 18.0,
        color: Color32::from_black_alpha(p.shadow),
    };
    v.popup_shadow = egui::epaint::Shadow {
        extrusion: 12.0,
        color: Color32::from_black_alpha(p.shadow.saturating_sub(4)),
    };
    v.slider_trailing_fill = true;
    v.indent_has_left_vline = false;
    v.collapsing_header_frame = false;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.line);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.noninteractive.rounding = RADIUS.into();

    w.inactive.bg_fill = p.sunken;
    w.inactive.weak_bg_fill = p.surface;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.line_strong);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_2);
    w.inactive.rounding = RADIUS.into();
    w.inactive.expansion = 0.0;

    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.sunken;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.line_hover);
    w.hovered.fg_stroke = Stroke::new(1.5_f32, p.text);
    w.hovered.rounding = RADIUS.into();
    w.hovered.expansion = 0.0;

    w.active.bg_fill = p.hover;
    w.active.weak_bg_fill = p.hover;
    w.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.active.fg_stroke = Stroke::new(1.5_f32, p.text);
    w.active.rounding = RADIUS.into();
    w.active.expansion = 0.0;

    w.open.bg_fill = p.surface;
    w.open.weak_bg_fill = p.sunken;
    w.open.bg_stroke = Stroke::new(1.0_f32, p.accent_line);
    w.open.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.open.rounding = RADIUS.into();

    ctx.set_style(style);
}

// ── Buttons ─────────────────────────────────────────────────────────────────

/// The one main action on a surface.
pub fn primary_button(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.into())
            .font(semibold(13.5))
            .color(Color32::WHITE),
    )
    .fill(palette().accent_solid)
    .stroke(Stroke::NONE)
    .rounding(RADIUS)
    .min_size(vec2(0.0, CONTROL_HEIGHT))
}

/// Bordered neutral action.
pub fn secondary_button(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.into())
            .font(semibold(13.5))
            .color(palette().text),
    )
    .fill(palette().surface)
    .stroke(Stroke::new(1.0_f32, palette().line_strong))
    .rounding(RADIUS)
    .min_size(vec2(0.0, CONTROL_HEIGHT))
}

/// Compact bordered action for rows and toolbars.
pub fn small_button(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.into())
            .font(semibold(12.0))
            .color(palette().text_2),
    )
    .fill(palette().surface)
    .stroke(Stroke::new(1.0_f32, palette().line))
    .rounding(RADIUS_SM)
    .min_size(vec2(0.0, 26.0))
}

/// Frameless text action.
pub fn ghost_button(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.into())
            .font(semibold(13.0))
            .color(palette().muted),
    )
    .fill(Color32::TRANSPARENT)
    .stroke(Stroke::NONE)
    .rounding(RADIUS_SM)
}

/// A square, frameless button showing one vector icon (e.g. remove, close).
pub struct IconButton {
    icon: Icon,
    size: f32,
}

impl IconButton {
    pub fn new(icon: Icon) -> Self {
        Self { icon, size: 28.0 }
    }
}

impl egui::Widget for IconButton {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rect, response) = ui.allocate_exact_size(vec2(self.size, self.size), Sense::click());
        if ui.is_rect_visible(rect) {
            let p = palette();
            let hovered = response.hovered();
            if hovered {
                ui.painter().rect_filled(rect, RADIUS_SM, p.hover);
            }
            let glyph = Rect::from_center_size(rect.center(), vec2(14.0, 14.0));
            paint_icon(
                ui.painter(),
                glyph,
                self.icon,
                if hovered { p.text } else { p.muted },
            );
            focus_ring(ui, response.has_focus(), rect, RADIUS_SM);
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

/// Destructive action.
pub fn danger_button(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.into())
            .font(semibold(13.5))
            .color(palette().danger),
    )
    .fill(palette().surface)
    .stroke(Stroke::new(1.0_f32, palette().danger_line))
    .rounding(RADIUS)
    .min_size(vec2(0.0, CONTROL_HEIGHT))
}

/// A primary button that stretches across the available width.
pub fn wide_primary(ui: &mut Ui, enabled: bool, text: impl Into<String>) -> Response {
    let width = ui.available_width();
    ui.add_enabled(
        enabled,
        primary_button(text).min_size(vec2(width, CONTROL_HEIGHT + 8.0)),
    )
}

/// Segmented control; returns the newly picked index.
pub fn segmented(ui: &mut Ui, selected: usize, labels: &[&str]) -> Option<usize> {
    let mut picked = None;
    Frame::none()
        .fill(palette().hover)
        .rounding(RADIUS + 2.0)
        .inner_margin(3.0)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for (index, label) in labels.iter().enumerate() {
                    let on = index == selected;
                    let button = egui::Button::new(
                        RichText::new(*label).font(semibold(13.0)).color(if on {
                            palette().text
                        } else {
                            palette().muted
                        }),
                    )
                    .fill(if on {
                        palette().surface
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(if on {
                        Stroke::new(1.0_f32, palette().line)
                    } else {
                        Stroke::NONE
                    })
                    .rounding(RADIUS)
                    .min_size(vec2(120.0, 30.0));
                    if ui.add(button).clicked() && !on {
                        picked = Some(index);
                    }
                }
            });
        });
    picked
}

/// Rounded filter chip.
pub fn chip(ui: &mut Ui, text: &str, selected: bool, dot: Option<Color32>) -> Response {
    let font = semibold(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), palette().text);
    let dot_space = if dot.is_some() { 14.0 } else { 0.0 };
    let size = vec2(galley.size().x + 22.0 + dot_space, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    let (fill, stroke, color) = if selected {
        (palette().text, palette().text, palette().surface)
    } else if hovered {
        (palette().sunken, palette().line_strong, palette().text)
    } else {
        (palette().surface, palette().line, palette().text_2)
    };
    let painter = ui.painter();
    painter.rect(rect, 14.0, fill, Stroke::new(1.0_f32, stroke));
    let mut x = rect.left() + 11.0;
    if let Some(dot) = dot {
        painter.circle_filled(pos2(x + 3.5, rect.center().y), 3.5, dot);
        x += dot_space;
    }
    painter.text(
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        font,
        color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ── Inputs ──────────────────────────────────────────────────────────────────

/// A checkbox drawn in the design system: a rounded square that fills with
/// the accent and draws an animated check. Works with `ui.add_enabled`.
pub struct Checkbox<'a> {
    checked: &'a mut bool,
    label: String,
}

impl<'a> Checkbox<'a> {
    pub fn new(checked: &'a mut bool, label: impl Into<String>) -> Self {
        Self {
            checked,
            label: label.into(),
        }
    }
}

impl egui::Widget for Checkbox<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let p = palette();
        let box_size = 18.0;
        let gap = 9.0;
        let wrap = (ui.available_width() - box_size - gap).max(40.0);
        let galley =
            ui.painter()
                .layout(self.label.clone(), FontId::proportional(13.5), p.text, wrap);
        let size = vec2(
            box_size + gap + galley.size().x,
            galley.size().y.max(box_size).max(22.0),
        );
        let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
        if response.clicked() {
            *self.checked = !*self.checked;
            response.mark_changed();
        }
        let checked = *self.checked;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, checked, &self.label)
        });
        if ui.is_rect_visible(rect) {
            let t = ui.ctx().animate_bool(response.id, checked);
            let painter = ui.painter();
            let square = Rect::from_min_size(
                pos2(rect.left(), rect.top() + (rect.height() - box_size) / 2.0),
                vec2(box_size, box_size),
            );
            let border = if checked {
                p.accent_solid
            } else if response.hovered() {
                p.line_hover
            } else {
                p.line_strong
            };
            painter.rect(
                square,
                5.0,
                mix(p.surface, p.accent_solid, t),
                Stroke::new(1.0_f32, border),
            );
            if t > 0.0 {
                let at = |x: f32, y: f32| {
                    pos2(
                        square.left() + x * square.width(),
                        square.top() + y * square.height(),
                    )
                };
                let tick = Stroke::new(2.0_f32, Color32::WHITE.gamma_multiply(t));
                painter.line_segment([at(0.27, 0.52), at(0.44, 0.68)], tick);
                painter.line_segment([at(0.44, 0.68), at(0.75, 0.34)], tick);
            }
            focus_ring(ui, response.has_focus(), square, 5.0);
            painter.galley(
                pos2(
                    square.right() + gap,
                    rect.center().y - galley.size().y / 2.0,
                ),
                galley,
            );
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

/// Toggle a boolean with a design-system checkbox.
pub fn checkbox(ui: &mut Ui, checked: &mut bool, label: impl Into<String>) -> Response {
    ui.add(Checkbox::new(checked, label))
}

/// A design-system radio button; sets `current` to `value` when clicked.
pub fn radio_value<T: PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    value: T,
    label: impl Into<String>,
) -> Response {
    let p = palette();
    let label = label.into();
    let selected = *current == value;
    let dot = 18.0;
    let gap = 9.0;
    let galley = ui.painter().layout(
        label.clone(),
        FontId::proportional(13.5),
        p.text,
        (ui.available_width() - dot - gap).max(40.0),
    );
    let size = vec2(dot + gap + galley.size().x, galley.size().y.max(22.0));
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    let selected = if response.clicked() && !selected {
        *current = value;
        response.mark_changed();
        true
    } else {
        selected
    };
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, selected, &label)
    });
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool(response.id, selected);
        let painter = ui.painter();
        let center = pos2(rect.left() + dot / 2.0, rect.center().y);
        let border = if selected {
            p.accent_solid
        } else if response.hovered() {
            p.line_hover
        } else {
            p.line_strong
        };
        painter.circle(center, dot / 2.0, p.surface, Stroke::new(1.0_f32, border));
        if t > 0.0 {
            painter.circle_filled(center, 4.5 * t, p.accent_solid);
        }
        let ring = Rect::from_center_size(center, vec2(dot, dot));
        focus_ring(ui, response.has_focus(), ring, dot / 2.0);
        painter.galley(
            pos2(
                rect.left() + dot + gap,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Keyboard focus outline around a custom-drawn control.
pub fn focus_ring(ui: &Ui, focused: bool, rect: Rect, rounding: f32) {
    if focused {
        ui.painter().rect_stroke(
            rect.expand(3.0),
            rounding + 3.0,
            Stroke::new(2.0_f32, palette().accent_line),
        );
    }
}

/// Single-line text input sized to match buttons.
pub fn text_input(ui: &mut Ui, value: &mut String) -> Response {
    ui.add(
        egui::TextEdit::singleline(value)
            .margin(vec2(10.0, 7.0))
            .desired_width(ui.spacing().text_edit_width),
    )
}

/// Full-width single-line input with placeholder text.
pub fn wide_input(ui: &mut Ui, value: &mut String, hint: &str) -> Response {
    // `desired_width(INFINITY)` leaves the margins out of the width, so the
    // field would stop short of the column's edge.
    ui.add_sized(
        vec2(ui.available_width(), 32.0),
        egui::TextEdit::singleline(value)
            .margin(vec2(10.0, 7.0))
            .hint_text(RichText::new(hint).color(palette().faint)),
    )
}

/// Path field with a Browse button; returns true when Browse is clicked.
pub fn path_input(ui: &mut Ui, value: &mut String, hint: &str) -> bool {
    let mut browse = false;
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 96.0).max(120.0);
        ui.add(
            egui::TextEdit::singleline(value)
                .margin(vec2(10.0, 7.0))
                .hint_text(RichText::new(hint).color(palette().faint))
                .desired_width(width),
        );
        browse = ui.add(secondary_button("Browse")).clicked();
    });
    browse
}

/// A labelled row: fixed-width label column, control on the right.
pub fn field<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(160.0, CONTROL_HEIGHT), Sense::hover());
        ui.painter().text(
            pos2(rect.left(), rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.5),
            palette().text_2,
        );
        add(ui)
    })
    .inner
}

/// Platform shortcut label: `⌘K` on macOS, `Ctrl+K` elsewhere.
pub fn shortcut_label(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("\u{2318}{key}")
    } else {
        format!("Ctrl+{key}")
    }
}

/// A keyboard-shortcut hint drawn as a small key cap.
pub fn kbd(ui: &mut Ui, text: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(key_cap_size(ui.painter(), text), Sense::hover());
    paint_key_cap(ui.painter(), rect, text);
    response
}

/// Size of a key cap for `keys`.
pub fn key_cap_size(painter: &Painter, keys: &str) -> Vec2 {
    vec2(keys_width(painter, keys, semibold(11.0)) + 12.0, 20.0)
}

/// Paint a key cap such as `esc` or `⌘K` filling `rect`.
pub fn paint_key_cap(painter: &Painter, rect: Rect, keys: &str) {
    let p = palette();
    painter.rect(rect, 5.0, p.sunken, Stroke::new(1.0_f32, p.line_strong));
    paint_keys(
        painter,
        pos2(rect.left() + 6.0, rect.center().y),
        keys,
        semibold(11.0),
        p.muted,
    );
}

/// Characters drawn as vector glyphs in shortcut hints: no bundled face has
/// ⌘ and ↵ at the weight of the surrounding text.
fn key_glyph(character: char) -> Option<Icon> {
    match character {
        '\u{2318}' => Some(Icon::Command),
        '\u{21B5}' => Some(Icon::Return),
        _ => None,
    }
}

/// Paint a shortcut such as `⌘K` or `⌘↵` starting at `at` (left edge,
/// vertical centre). Returns the width used.
pub fn paint_keys(painter: &Painter, at: Pos2, keys: &str, font: FontId, color: Color32) -> f32 {
    lay_out_keys(painter, at, keys, font, color, true)
}

/// Width of a shortcut painted with [`paint_keys`].
pub fn keys_width(painter: &Painter, keys: &str, font: FontId) -> f32 {
    lay_out_keys(painter, Pos2::ZERO, keys, font, Color32::TRANSPARENT, false)
}

fn lay_out_keys(
    painter: &Painter,
    at: Pos2,
    keys: &str,
    font: FontId,
    color: Color32,
    draw: bool,
) -> f32 {
    let glyph = font.size * 0.86;
    let mut x = at.x;
    let mut text = String::new();
    let flush = |text: &mut String, x: &mut f32| {
        if !text.is_empty() {
            let galley = painter.layout_no_wrap(std::mem::take(text), font.clone(), color);
            let width = galley.size().x;
            if draw {
                painter.galley(pos2(*x, at.y - galley.size().y / 2.0), galley);
            }
            *x += width;
        }
    };
    for character in keys.chars() {
        match key_glyph(character) {
            Some(icon) => {
                flush(&mut text, &mut x);
                if draw {
                    let rect =
                        Rect::from_min_size(pos2(x + 0.5, at.y - glyph / 2.0), vec2(glyph, glyph));
                    paint_icon(painter, rect, icon, color);
                }
                x += glyph + 2.0;
            }
            None => text.push(character),
        }
    }
    flush(&mut text, &mut x);
    x - at.x
}

/// Icon and short text allocated as one unit, so wrapping rows keep them
/// together. (A nested `ui.horizontal` would claim the whole row width.)
pub fn icon_label(ui: &mut Ui, kind: Icon, icon_color: Color32, text: &str) -> Response {
    let font = FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, palette().muted);
    let icon_size = 13.0;
    let gap = 6.0;
    let size = vec2(
        icon_size + gap + galley.size().x,
        galley.size().y.max(icon_size),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let icon_rect = Rect::from_min_size(
        pos2(rect.left(), rect.center().y - icon_size / 2.0),
        vec2(icon_size, icon_size),
    );
    paint_icon(ui.painter(), icon_rect, kind, icon_color);
    ui.painter().galley(
        pos2(
            icon_rect.right() + gap,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
    );
    response
}

/// Small helper text under a control.
pub fn hint(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(palette().muted)).wrap(true));
}

// ── Surfaces ────────────────────────────────────────────────────────────────

/// Bordered white card.
pub fn card() -> Frame {
    Frame::none()
        .fill(palette().surface)
        .stroke(Stroke::new(1.0_f32, palette().line))
        .rounding(RADIUS_LG)
        .inner_margin(Margin::same(20.0))
}

/// Recessed panel used inside cards.
pub fn well() -> Frame {
    Frame::none()
        .fill(palette().sunken)
        .stroke(Stroke::new(1.0_f32, palette().line))
        .rounding(RADIUS)
        .inner_margin(Margin::same(14.0))
}

/// Card with a title and optional description.
pub fn section<R>(
    ui: &mut Ui,
    title: &str,
    description: Option<&str>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let inner = card()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .font(semibold(15.0))
                    .color(palette().text),
            );
            if let Some(description) = description {
                ui.add_space(-6.0);
                ui.label(RichText::new(description).size(13.0).color(palette().muted));
            }
            ui.add_space(6.0);
            add(ui)
        })
        .inner;
    ui.add_space(12.0);
    inner
}

/// Upper-case group label.
pub fn overline(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .font(semibold(11.0))
            .color(palette().faint),
    );
}

/// Page title block. `trail` is an optional breadcrumb parent; returns true
/// when it is clicked.
pub fn page_header(ui: &mut Ui, trail: Option<&str>, title: &str, description: &str) -> bool {
    let mut back = false;
    if let Some(parent) = trail {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let response = ui
                .add(
                    egui::Label::new(
                        RichText::new(parent)
                            .font(semibold(13.0))
                            .color(palette().muted),
                    )
                    .sense(Sense::click()),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.hovered() {
                ui.painter().line_segment(
                    [
                        response.rect.left_bottom() + vec2(0.0, 1.0),
                        response.rect.right_bottom() + vec2(0.0, 1.0),
                    ],
                    Stroke::new(1.0_f32, palette().muted),
                );
            }
            back = response.clicked();
            icon(ui, Icon::ChevronRight, 12.0, palette().faint);
            ui.label(
                RichText::new(title)
                    .font(semibold(13.0))
                    .color(palette().text_2),
            );
        });
        ui.add_space(2.0);
    }
    ui.label(RichText::new(title).font(bold(24.0)).color(palette().text));
    ui.add_space(-5.0);
    ui.label(RichText::new(description).size(13.5).color(palette().muted));
    ui.add_space(20.0);
    back
}

/// `page_header` with actions (buttons, a segmented control) aligned to the
/// right of the title line. Returns whether the breadcrumb was clicked.
pub fn page_header_with(
    ui: &mut Ui,
    trail: Option<&str>,
    title: &str,
    description: &str,
    actions: impl FnOnce(&mut Ui),
) -> bool {
    let top = ui.cursor().top() + if trail.is_some() { 24.0 } else { 0.0 };
    let (left, right) = (ui.max_rect().left(), ui.max_rect().right());
    let back = page_header(ui, trail, title, description);
    let row = Rect::from_min_max(pos2(left, top), pos2(right, top + 34.0));
    let mut child = ui.child_ui(row, egui::Layout::right_to_left(egui::Align::Center));
    child.spacing_mut().item_spacing.x = 8.0;
    actions(&mut child);
    back
}

// ── Shell ───────────────────────────────────────────────────────────────────

/// Gap between the window edge, the sidebar and the content panel.
pub const INSET: f32 = 8.0;
/// Corner radius of the raised content panel.
pub const PANEL_RADIUS: f32 = 12.0;
/// Width of the inspector column on workspace pages.
pub const INSPECTOR_WIDTH: f32 = 320.0;

/// The raised content panel beside the sidebar, as in Linear and Arc: a
/// rounded surface floating on the window background. `add` draws the page
/// inside it, clipped to the panel.
pub fn content_panel<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let rect = ui.available_rect_before_wrap();
    let p = palette();
    let painter = ui.painter().clone();
    painter.add(
        egui::epaint::Shadow {
            extrusion: 6.0,
            color: Color32::from_black_alpha(if p.dark { 40 } else { 7 }),
        }
        .tessellate(rect.translate(vec2(0.0, 1.0)), Rounding::same(PANEL_RADIUS)),
    );
    painter.rect_filled(rect, PANEL_RADIUS, p.surface);
    let inner = ui
        .allocate_ui_at_rect(rect, |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            add(ui)
        })
        .inner;
    painter.rect_stroke(rect, PANEL_RADIUS, Stroke::new(1.0_f32, p.line));
    inner
}

/// Paint the recessed inspector column that sits flush with the content
/// panel's right edge. Draw before the inspector's contents.
pub fn paint_inspector(painter: &Painter, rect: Rect) {
    let p = palette();
    painter.rect_filled(
        rect,
        Rounding {
            nw: 0.0,
            sw: 0.0,
            ne: PANEL_RADIUS - 1.0,
            se: PANEL_RADIUS - 1.0,
        },
        p.sunken,
    );
    painter.line_segment(
        [rect.left_top(), rect.left_bottom()],
        Stroke::new(1.0_f32, p.line),
    );
}

/// Split an inspector column into a scrolling body and a footer pinned to
/// the bottom. The footer is sized from what it drew last frame; pass its
/// drawn height to `record_footer` afterwards.
pub fn inspector_split(ui: &Ui, id: egui::Id) -> (Rect, Rect) {
    let rect = ui.max_rect();
    let height = ui
        .ctx()
        .data(|data| data.get_temp::<f32>(id))
        .unwrap_or(96.0);
    let footer = Rect::from_min_max(pos2(rect.left(), rect.bottom() - height), rect.max);
    let body = Rect::from_min_max(rect.min, pos2(rect.right(), footer.top()));
    ui.painter().line_segment(
        [footer.left_top(), footer.right_top()],
        Stroke::new(1.0_f32, palette().line),
    );
    (body, footer)
}

/// Remember the pinned footer's height for the next frame's split.
pub fn record_footer(ui: &Ui, id: egui::Id, used: f32) {
    let previous = ui.ctx().data(|data| data.get_temp::<f32>(id));
    if previous.is_none_or(|height| (height - used).abs() > 0.5) {
        ui.ctx().data_mut(|data| data.insert_temp(id, used));
        ui.ctx().request_repaint();
    }
}

/// Small heading for a group of inspector controls.
pub fn inspector_heading(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(semibold(12.5))
            .color(palette().text),
    );
}

/// Hairline divider spanning the available width.
pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, palette().line),
    );
}

/// Selectable tile in a grid of choices, such as output formats. Disabled
/// tiles stay legible but quiet (egui's own disabled fade would hide them).
pub fn option_tile(
    ui: &mut Ui,
    size: Vec2,
    label: &str,
    selected: bool,
    enabled: bool,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, selected, label));
    if ui.is_rect_visible(rect) {
        let p = palette();
        let hovered = response.hovered() && enabled;
        let (fill, stroke, color) = if !enabled {
            (p.sunken, Stroke::new(1.0_f32, p.line), p.faint)
        } else if selected {
            (p.accent_soft, Stroke::new(1.5_f32, p.accent), p.accent)
        } else if hovered {
            (p.surface, Stroke::new(1.0_f32, p.line_hover), p.text)
        } else {
            (p.surface, Stroke::new(1.0_f32, p.line), p.text_2)
        };
        let painter = ui.painter();
        painter.rect(rect, RADIUS, fill, stroke);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            semibold(12.5),
            color,
        );
        focus_ring(ui, response.has_focus(), rect, RADIUS);
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Vertical gradient filling `rect`, for soft hero backgrounds.
pub fn paint_vertical_gradient(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(mesh));
}

/// Tinted pill label.
pub fn badge(ui: &mut Ui, text: &str, tone: Tone) -> Response {
    let (fill, color) = tone.colors();
    Frame::none()
        .fill(fill)
        .rounding(10.0)
        .inner_margin(Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).font(semibold(11.5)).color(color));
        })
        .response
}

/// Coloured status dot followed by text.
pub fn status_dot(ui: &mut Ui, color: Color32, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 6.0, color.gamma_multiply(0.18));
        ui.painter().circle_filled(rect.center(), 3.5, color);
        ui.label(RichText::new(text).size(12.5).color(palette().text_2));
    });
}

/// Rounded square tile with a tinted fill and an icon.
pub fn paint_icon_tile(painter: &Painter, rect: Rect, kind: Icon, hue: Color32) {
    painter.rect_filled(rect, rect.width() * 0.26, wash(hue));
    let inset = rect.width() * 0.27;
    paint_icon(painter, rect.shrink(inset), kind, hue);
}

pub fn icon_tile(ui: &mut Ui, kind: Icon, hue: Color32, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_icon_tile(ui.painter(), rect, kind, hue);
    response
}

/// Rounded rectangle outline drawn with dashes, for drop targets.
pub fn dashed_rect(painter: &Painter, rect: Rect, radius: f32, stroke: Stroke) {
    let mut points: Vec<Pos2> = Vec::new();
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let corners = [
        (rect.right_top() + vec2(-r, r), -90.0_f32),
        (rect.right_bottom() + vec2(-r, -r), 0.0),
        (rect.left_bottom() + vec2(r, -r), 90.0),
        (rect.left_top() + vec2(r, r), 180.0),
    ];
    for (center, start) in corners {
        for step in 0..=8 {
            let angle = (start + step as f32 * 90.0 / 8.0).to_radians();
            points.push(center + r * Vec2::new(angle.cos(), angle.sin()));
        }
    }
    points.push(points[0]);
    painter.extend(Shape::dashed_line(&points, stroke, 6.0, 5.0));
}

/// Subtle lifted shadow behind a rect.
pub fn paint_shadow(painter: &Painter, rect: Rect, radius: f32) {
    painter.add(
        egui::epaint::Shadow {
            extrusion: 8.0,
            color: Color32::from_black_alpha(palette().shadow / 2),
        }
        .tessellate(rect.translate(vec2(0.0, 2.0)), Rounding::same(radius)),
    );
}

/// Empty-state block: tile, title, explanation.
pub fn empty_state(ui: &mut Ui, kind: Icon, title: &str, body: &str) {
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
        ui.painter().rect(
            rect,
            14.0,
            palette().sunken,
            Stroke::new(1.0_f32, palette().line),
        );
        paint_icon(ui.painter(), rect.shrink(15.0), kind, palette().faint);
        ui.add_space(4.0);
        ui.label(
            RichText::new(title)
                .font(semibold(14.0))
                .color(palette().text),
        );
        ui.add_space(-6.0);
        ui.label(RichText::new(body).size(12.5).color(palette().muted));
    });
}

/// Replace the home directory prefix with `~` for display.
pub fn display_path(path: &std::path::Path) -> String {
    display_path_in(path, home_dir().as_deref())
}

/// Inverse of [`display_path`]: expand a leading `~` to the home directory.
pub fn expand_home(text: &str) -> std::path::PathBuf {
    expand_home_in(text, home_dir().as_deref())
}

/// The user's home directory: `HOME`, or `USERPROFILE` on Windows.
fn home_dir() -> Option<std::path::PathBuf> {
    ["HOME", "USERPROFILE"]
        .into_iter()
        .filter_map(std::env::var_os)
        .find(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
}

fn display_path_in(path: &std::path::Path, home: Option<&std::path::Path>) -> String {
    // Compare whole components so `/Users/al` never shortens `/Users/alex`.
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => path.display().to_string(),
    }
}

fn expand_home_in(text: &str, home: Option<&std::path::Path>) -> std::path::PathBuf {
    match (text.strip_prefix('~'), home) {
        (Some(""), Some(home)) => home.to_path_buf(),
        (Some(rest), Some(home)) if rest.starts_with(['/', '\\']) => {
            home.join(rest.trim_start_matches(['/', '\\']))
        }
        _ => std::path::PathBuf::from(text),
    }
}

/// Restrict content to a comfortable reading width, left-aligned.
pub fn constrained<R>(ui: &mut Ui, max_width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width().min(max_width);
    ui.allocate_ui_with_layout(
        vec2(width, 0.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            add(ui)
        },
    )
    .inner
}

pub fn icon(ui: &mut Ui, kind: Icon, size: f32, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    paint_icon(ui.painter(), rect, kind, color);
    response
}

pub fn paint_icon(p: &Painter, r: Rect, kind: Icon, color: Color32) {
    let at = |x: f32, y: f32| pos2(r.left() + x * r.width(), r.top() + y * r.height());
    let stroke = Stroke::new((r.width() / 12.0).clamp(1.4, 2.0), color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([at(a.0, a.1), at(b.0, b.1)], stroke);
    };
    let box_at = |a: (f32, f32), b: (f32, f32), rounding: f32| {
        p.rect_stroke(
            Rect::from_min_max(at(a.0, a.1), at(b.0, b.1)),
            rounding,
            stroke,
        );
    };
    match kind {
        Icon::Home => {
            line((0.13, 0.45), (0.5, 0.13));
            line((0.5, 0.13), (0.87, 0.45));
            line((0.23, 0.39), (0.23, 0.86));
            line((0.23, 0.86), (0.77, 0.86));
            line((0.77, 0.86), (0.77, 0.39));
            line((0.42, 0.86), (0.42, 0.60));
            line((0.42, 0.60), (0.59, 0.60));
            line((0.59, 0.60), (0.59, 0.86));
        }
        Icon::Video => {
            box_at((0.1, 0.24), (0.67, 0.78), 3.0);
            line((0.68, 0.43), (0.9, 0.28));
            line((0.9, 0.28), (0.9, 0.74));
            line((0.9, 0.74), (0.68, 0.6));
        }
        Icon::Audio => {
            line((0.42, 0.72), (0.42, 0.2));
            line((0.42, 0.2), (0.8, 0.12));
            line((0.8, 0.12), (0.8, 0.63));
            p.circle_stroke(at(0.28, 0.75), r.width() * 0.14, stroke);
            p.circle_stroke(at(0.66, 0.66), r.width() * 0.14, stroke);
        }
        Icon::Image => {
            box_at((0.13, 0.13), (0.87, 0.87), 3.0);
            p.circle_stroke(at(0.36, 0.35), r.width() * 0.07, stroke);
            line((0.16, 0.76), (0.48, 0.46));
            line((0.48, 0.46), (0.67, 0.63));
            line((0.67, 0.63), (0.84, 0.48));
        }
        Icon::Folder => {
            for (a, b) in [
                ((0.12, 0.8), (0.12, 0.2)),
                ((0.12, 0.2), (0.4, 0.2)),
                ((0.4, 0.2), (0.5, 0.32)),
                ((0.5, 0.32), (0.88, 0.32)),
                ((0.88, 0.32), (0.88, 0.8)),
                ((0.88, 0.8), (0.12, 0.8)),
            ] {
                line(a, b);
            }
        }
        Icon::Add => {
            line((0.5, 0.18), (0.5, 0.82));
            line((0.18, 0.5), (0.82, 0.5));
        }
        Icon::Check => {
            line((0.18, 0.52), (0.4, 0.75));
            line((0.4, 0.75), (0.84, 0.24));
        }
        Icon::Queue => {
            line((0.1, 0.22), (0.83, 0.22));
            line((0.1, 0.47), (0.6, 0.47));
            line((0.1, 0.72), (0.4, 0.72));
            line((0.66, 0.5), (0.66, 0.86));
            line((0.66, 0.86), (0.91, 0.68));
            line((0.91, 0.68), (0.66, 0.5));
        }
        Icon::Settings => {
            p.circle_stroke(at(0.5, 0.5), r.width() * 0.29, stroke);
            p.circle_stroke(at(0.5, 0.5), r.width() * 0.10, stroke);
            for n in 0..8 {
                let t = n as f32 * std::f32::consts::TAU / 8.0;
                line(
                    (0.5 + 0.3 * t.cos(), 0.5 + 0.3 * t.sin()),
                    (0.5 + 0.43 * t.cos(), 0.5 + 0.43 * t.sin()),
                );
            }
        }
        Icon::Search => {
            p.circle_stroke(at(0.42, 0.42), r.width() * 0.26, stroke);
            line((0.61, 0.61), (0.88, 0.88));
        }
        Icon::Upload => {
            line((0.5, 0.12), (0.5, 0.64));
            line((0.5, 0.12), (0.28, 0.34));
            line((0.5, 0.12), (0.72, 0.34));
            line((0.13, 0.58), (0.13, 0.88));
            line((0.13, 0.88), (0.87, 0.88));
            line((0.87, 0.88), (0.87, 0.58));
        }
        Icon::Arrow => {
            line((0.16, 0.5), (0.86, 0.5));
            line((0.86, 0.5), (0.58, 0.23));
            line((0.86, 0.5), (0.58, 0.77));
        }
        Icon::Grid => {
            for x in [0.14, 0.57] {
                for y in [0.14, 0.57] {
                    box_at((x, y), (x + 0.28, y + 0.28), 2.0);
                }
            }
        }
        Icon::Scissors => {
            p.circle_stroke(at(0.24, 0.27), r.width() * 0.15, stroke);
            p.circle_stroke(at(0.24, 0.75), r.width() * 0.15, stroke);
            line((0.36, 0.36), (0.88, 0.84));
            line((0.36, 0.66), (0.88, 0.13));
        }
        Icon::Pdf | Icon::Document => {
            for (a, b) in [
                ((0.22, 0.1), (0.62, 0.1)),
                ((0.62, 0.1), (0.82, 0.31)),
                ((0.82, 0.31), (0.82, 0.9)),
                ((0.82, 0.9), (0.22, 0.9)),
                ((0.22, 0.9), (0.22, 0.1)),
                ((0.62, 0.1), (0.62, 0.31)),
                ((0.62, 0.31), (0.82, 0.31)),
            ] {
                line(a, b);
            }
            if matches!(kind, Icon::Pdf) {
                line((0.34, 0.7), (0.53, 0.43));
                line((0.53, 0.43), (0.68, 0.72));
                line((0.34, 0.7), (0.69, 0.63));
            } else {
                line((0.34, 0.48), (0.68, 0.48));
                line((0.34, 0.63), (0.68, 0.63));
                line((0.34, 0.77), (0.58, 0.77));
            }
        }
        Icon::Subtitles => {
            box_at((0.1, 0.2), (0.9, 0.8), 3.0);
            line((0.23, 0.43), (0.41, 0.43));
            line((0.53, 0.43), (0.76, 0.43));
            line((0.23, 0.61), (0.56, 0.61));
            line((0.68, 0.61), (0.77, 0.61));
        }
        Icon::Download => {
            line((0.5, 0.1), (0.5, 0.64));
            line((0.5, 0.64), (0.29, 0.43));
            line((0.5, 0.64), (0.71, 0.43));
            line((0.15, 0.66), (0.15, 0.87));
            line((0.15, 0.87), (0.85, 0.87));
            line((0.85, 0.87), (0.85, 0.66));
        }
        Icon::ChevronRight => {
            line((0.38, 0.2), (0.68, 0.5));
            line((0.68, 0.5), (0.38, 0.8));
        }
        Icon::ChevronLeft => {
            line((0.62, 0.2), (0.32, 0.5));
            line((0.32, 0.5), (0.62, 0.8));
        }
        Icon::Close => {
            line((0.25, 0.25), (0.75, 0.75));
            line((0.75, 0.25), (0.25, 0.75));
        }
        Icon::Link => {
            line((0.42, 0.58), (0.58, 0.42));
            p.circle_stroke(at(0.32, 0.68), r.width() * 0.17, stroke);
            p.circle_stroke(at(0.68, 0.32), r.width() * 0.17, stroke);
        }
        Icon::Sparkle => {
            let c = at(0.5, 0.5);
            let pts = [
                at(0.5, 0.08),
                at(0.6, 0.4),
                at(0.92, 0.5),
                at(0.6, 0.6),
                at(0.5, 0.92),
                at(0.4, 0.6),
                at(0.08, 0.5),
                at(0.4, 0.4),
            ];
            let _ = c;
            p.add(egui::Shape::closed_line(pts.to_vec(), stroke));
        }
        Icon::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![at(0.3, 0.18), at(0.84, 0.5), at(0.3, 0.82)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Shield => {
            for (a, b) in [
                ((0.5, 0.1), (0.85, 0.24)),
                ((0.85, 0.24), (0.8, 0.6)),
                ((0.8, 0.6), (0.5, 0.9)),
                ((0.5, 0.9), (0.2, 0.6)),
                ((0.2, 0.6), (0.15, 0.24)),
                ((0.15, 0.24), (0.5, 0.1)),
            ] {
                line(a, b);
            }
            line((0.35, 0.5), (0.47, 0.62));
            line((0.47, 0.62), (0.66, 0.4));
        }
        Icon::CheckCircle => {
            p.circle_stroke(at(0.5, 0.5), r.width() * 0.4, stroke);
            line((0.33, 0.52), (0.45, 0.64));
            line((0.45, 0.64), (0.68, 0.38));
        }
        Icon::Info => {
            p.circle_stroke(at(0.5, 0.5), r.width() * 0.4, stroke);
            line((0.5, 0.47), (0.5, 0.7));
            p.circle_filled(at(0.5, 0.31), stroke.width * 0.8, color);
        }
        Icon::Alert => {
            p.circle_stroke(at(0.5, 0.5), r.width() * 0.4, stroke);
            line((0.5, 0.29), (0.5, 0.54));
            p.circle_filled(at(0.5, 0.69), stroke.width * 0.8, color);
        }
        Icon::Warning => {
            p.add(Shape::closed_line(
                vec![at(0.5, 0.12), at(0.92, 0.85), at(0.08, 0.85)],
                stroke,
            ));
            line((0.5, 0.39), (0.5, 0.6));
            p.circle_filled(at(0.5, 0.72), stroke.width * 0.8, color);
        }
        Icon::Copy => {
            box_at((0.14, 0.34), (0.66, 0.86), r.width() * 0.08);
            line((0.34, 0.34), (0.34, 0.14));
            line((0.34, 0.14), (0.86, 0.14));
            line((0.86, 0.14), (0.86, 0.66));
            line((0.86, 0.66), (0.66, 0.66));
        }
        Icon::External => {
            line((0.44, 0.18), (0.18, 0.18));
            line((0.18, 0.18), (0.18, 0.82));
            line((0.18, 0.82), (0.82, 0.82));
            line((0.82, 0.82), (0.82, 0.56));
            line((0.48, 0.52), (0.84, 0.16));
            line((0.58, 0.16), (0.84, 0.16));
            line((0.84, 0.16), (0.84, 0.42));
        }
        Icon::Clock => {
            p.circle_stroke(at(0.5, 0.5), r.width() * 0.4, stroke);
            line((0.5, 0.5), (0.5, 0.27));
            line((0.5, 0.5), (0.66, 0.6));
        }
        Icon::Sun => {
            p.circle_stroke(at(0.5, 0.5), r.width() * 0.17, stroke);
            for ray in 0..8 {
                let (sin, cos) = (ray as f32 * std::f32::consts::TAU / 8.0).sin_cos();
                line(
                    (0.5 + 0.31 * cos, 0.5 + 0.31 * sin),
                    (0.5 + 0.43 * cos, 0.5 + 0.43 * sin),
                );
            }
        }
        Icon::Moon => {
            // Crescent: the part of one disc not covered by an offset disc.
            let outer = (at(0.46, 0.54), r.width() * 0.36);
            let bite = (at(0.7, 0.32), r.width() * 0.3);
            let arc = |(centre, radius): (Pos2, f32),
                       (other, other_radius): (Pos2, f32),
                       inside: bool,
                       start: f32| {
                (0..=48)
                    .filter_map(|step| {
                        let angle = start + step as f32 / 48.0 * std::f32::consts::TAU;
                        let point = centre + radius * Vec2::angled(angle);
                        ((point.distance(other) < other_radius) == inside).then_some(point)
                    })
                    .collect::<Vec<_>>()
            };
            // Start each sweep where its kept part is not split in two.
            let mut points = arc(outer, bite, false, (bite.0 - outer.0).angle());
            let mut edge = arc(bite, outer, true, (bite.0 - outer.0).angle());
            if let (Some(end), Some(first), Some(last)) = (points.last(), edge.first(), edge.last())
            {
                if end.distance(*first) > end.distance(*last) {
                    edge.reverse();
                }
            }
            points.extend(edge);
            p.add(Shape::closed_line(points, stroke));
        }
        Icon::Contrast => {
            let (centre, radius) = (at(0.5, 0.5), r.width() * 0.38);
            p.circle_stroke(centre, radius, stroke);
            let half = (0..=16)
                .map(|step| {
                    let angle =
                        -std::f32::consts::FRAC_PI_2 + step as f32 / 16.0 * std::f32::consts::PI;
                    centre + radius * Vec2::angled(angle)
                })
                .collect();
            p.add(Shape::convex_polygon(half, color, Stroke::NONE));
        }
        Icon::Command => {
            // A square whose sides run on into loops at each corner.
            let (a, b, loop_radius) = (0.37, 0.63, 0.15);
            let thin = Stroke::new(stroke.width * 0.85, color);
            for y in [a, b] {
                p.line_segment([at(a - loop_radius, y), at(b + loop_radius, y)], thin);
            }
            for x in [a, b] {
                p.line_segment([at(x, a - loop_radius), at(x, b + loop_radius)], thin);
            }
            // Each loop skips the quarter that faces the square.
            for (centre, start) in [
                ((a - loop_radius, a - loop_radius), 90.0_f32),
                ((b + loop_radius, a - loop_radius), 180.0),
                ((b + loop_radius, b + loop_radius), 270.0),
                ((a - loop_radius, b + loop_radius), 0.0),
            ] {
                let points = (0..=18)
                    .map(|step| {
                        let angle = (start + step as f32 * 15.0).to_radians();
                        at(centre.0, centre.1) + r.width() * loop_radius * Vec2::angled(angle)
                    })
                    .collect();
                p.add(Shape::line(points, thin));
            }
        }
        Icon::Return => {
            line((0.8, 0.16), (0.8, 0.6));
            line((0.8, 0.6), (0.2, 0.6));
            line((0.4, 0.4), (0.2, 0.6));
            line((0.2, 0.6), (0.4, 0.8));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn heading_weights_resolve_to_bundled_faces() {
        let context = egui::Context::default();
        configure(&context, None);
        let _ = context.run(egui::RawInput::default(), |ctx| {
            for font in [semibold(14.0), bold(26.0)] {
                assert!(ctx.fonts(|fonts| fonts.has_glyphs(&font, "Video Toolkit")));
            }
        });
    }

    #[test]
    fn home_paths_round_trip_and_other_tildes_are_left_alone() {
        use std::path::{PathBuf, MAIN_SEPARATOR as SEP};
        let home = PathBuf::from("/home/someone");
        let path = home.join("Movies").join("task");
        let shown = format!("~{SEP}Movies{SEP}task");
        assert_eq!(display_path_in(&path, Some(&home)), shown);
        assert_eq!(expand_home_in(&shown, Some(&home)), path);
        assert_eq!(expand_home_in("~", Some(&home)), home);
        assert_eq!(display_path_in(&home, Some(&home)), "~");
        // A sibling that merely shares a string prefix is not under home.
        let sibling = PathBuf::from("/home/someone2").join("x");
        assert_eq!(
            display_path_in(&sibling, Some(&home)),
            sibling.display().to_string()
        );
        assert_eq!(
            expand_home_in("~other/x", Some(&home)),
            PathBuf::from("~other/x")
        );
        assert_eq!(
            expand_home_in("/abs/x", Some(&home)),
            PathBuf::from("/abs/x")
        );
        // Without a known home directory, paths pass through unchanged.
        assert_eq!(expand_home_in("~/x", None), PathBuf::from("~/x"));
        assert_eq!(display_path_in(&path, None), path.display().to_string());
    }

    #[test]
    fn mix_interpolates_between_colours() {
        let blue = Color32::from_rgb(0, 100, 200);
        assert_eq!(mix(blue, Color32::WHITE, 0.0), blue);
        assert_eq!(mix(Color32::BLACK, Color32::WHITE, 1.0), Color32::WHITE);
        assert_eq!(
            mix(Color32::BLACK, Color32::WHITE, 0.5),
            Color32::from_rgb(128, 128, 128)
        );
    }

    #[test]
    fn both_palettes_meet_text_contrast_targets() {
        // WCAG: 4.5:1 for body text, 3:1 for large text and UI strokes.
        for p in [&LIGHT, &DARK] {
            let name = if p.dark { "dark" } else { "light" };
            for (label, fg, bg, minimum) in [
                ("text on surface", p.text, p.surface, 12.0),
                ("text on sidebar", p.text, p.bg, 12.0),
                ("secondary text", p.text_2, p.surface, 7.0),
                ("muted text", p.muted, p.surface, 4.5),
                ("muted text in wells", p.muted, p.sunken, 4.5),
                ("accent text", p.accent, p.surface, 4.5),
                ("accent badge", p.accent, p.accent_soft, 4.5),
                ("success badge", p.success, p.success_soft, 4.5),
                ("warning badge", p.warning, p.warning_soft, 4.5),
                ("danger badge", p.danger, p.danger_soft, 4.5),
                ("primary button label", Color32::WHITE, p.accent_solid, 4.5),
                ("selected chip label", p.surface, p.text, 12.0),
                ("input border", p.line_strong, p.surface, 1.3),
            ] {
                let ratio = contrast(fg, bg);
                assert!(ratio >= minimum, "{name} {label}: {ratio:.2} < {minimum}");
            }
        }
    }

    #[test]
    fn appearance_keys_round_trip() {
        for appearance in Appearance::ALL {
            assert_eq!(Appearance::from_key(appearance.key()), Some(appearance));
        }
        assert_eq!(Appearance::from_key("sepia"), None);
    }

    #[test]
    fn key_symbols_render_in_every_ui_weight() {
        let context = egui::Context::default();
        configure(&context, None);
        let _ = context.run(egui::RawInput::default(), |ctx| {
            for font in [FontId::proportional(12.0), semibold(12.0), bold(12.0)] {
                assert!(
                    ctx.fonts(
                        |fonts| fonts.has_glyphs(&font, "\u{2318}\u{21B5}\u{2191}\u{2193}\u{21E7}")
                    ),
                    "{font:?}"
                );
            }
        });
    }

    #[test]
    fn bundled_ui_font_produces_visible_letter_glyphs() {
        let context = egui::Context::default();
        configure(&context, None);
        let mut visible = 0;
        let _ = context.run(egui::RawInput::default(), |ctx| {
            #[cfg(target_os = "macos")]
            if std::path::Path::new("/System/Library/Fonts/STHeiti Medium.ttc").is_file() {
                assert!(ctx
                    .fonts(|fonts| fonts.has_glyphs(&FontId::proportional(14.0), "字幕文档图片")));
            }
            let galley = ctx.fonts(|fonts| {
                fonts.layout_no_wrap(
                    "What do you want to make?".into(),
                    FontId::proportional(30.0),
                    palette().text,
                )
            });
            visible = galley
                .rows
                .iter()
                .flat_map(|row| &row.glyphs)
                .filter(|glyph| !glyph.chr.is_whitespace() && !glyph.uv_rect.is_nothing())
                .count();
        });
        assert_eq!(
            visible,
            "What do you want to make?"
                .chars()
                .filter(|c| !c.is_whitespace())
                .count()
        );
    }
}
