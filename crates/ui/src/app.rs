use eframe::egui;
use egui::{vec2, Color32, RichText, Sense, Stroke};
use file_conversion::TargetFormat;
use file_workflows::WorkflowKind;
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::editor::{self, Editor};
use crate::palette::{Command, Palette};
use crate::toast;

use crate::tabs::{
    batch_tab::BatchTab,
    clipper_tab::ClipperTab,
    convert_tab::ConvertTab,
    gif_converter_tab::GifConverterTab,
    gif_transparency_tab::GifTransparencyTab,
    merger_tab::MergerTab,
    plugins_tab::PluginsTab,
    profiles_tab::ProfilesTab,
    splitter_tab::SplitterTab,
    workflow_tab::{Studio, WorkflowTab},
};
use crate::theme::{self, Icon, Tone};

const SIDEBAR_WIDTH: f32 = 232.0;
const APP_TITLE: &str = "Video Toolkit";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Convert,
    Workflows,
    Editors,
    Settings,
    Agent,
    Clipper,
    GifConverter,
    GifTransparency,
    Splitter,
    Merger,
    Batch,    // New tab
    Profiles, // New tab
    Plugins,  // New tab
}

impl Tab {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "convert" => Tab::Convert,
            "tools" | "workflows" => Tab::Workflows,
            "editors" => Tab::Editors,
            "settings" => Tab::Settings,
            "agent" => Tab::Agent,
            "clipper" => Tab::Clipper,
            "gif" => Tab::GifConverter,
            "transparency" => Tab::GifTransparency,
            "splitter" => Tab::Splitter,
            "merger" => Tab::Merger,
            "batch" => Tab::Batch,
            "profiles" => Tab::Profiles,
            "plugins" => Tab::Plugins,
            _ => return None,
        })
    }
}

pub struct VideoToolKitApp {
    active_tab: Tab,
    status: Arc<Mutex<String>>,
    processing: Arc<Mutex<bool>>,
    ffmpeg_available: bool,

    convert_tab: ConvertTab,
    workflow_tab: WorkflowTab,
    clipper_tab: ClipperTab,
    gif_converter_tab: GifConverterTab,
    gif_transparency_tab: GifTransparencyTab,
    splitter_tab: SplitterTab,
    merger_tab: MergerTab,
    batch_tab: BatchTab,       // New tab
    profiles_tab: ProfilesTab, // New tab
    plugins_tab: PluginsTab,   // New tab
    capture: Option<crate::capture::Capture>,
    /// Last OS theme eframe reported, for applying appearance changes.
    system_theme: Option<eframe::Theme>,
    /// Capture runs with `VTK_AUTOSTART` start the queue once.
    auto_started: bool,
    palette: Palette,
    /// Window title last sent, which shows conversion progress.
    title: String,
    /// Large thumbnails for the editors' source cards.
    editor_previews: crate::preview::Previews,
    /// The editor that started the last job, which owns the shared status.
    last_editor: Option<Tab>,
}

/// What a command palette entry does.
#[derive(Clone, Copy)]
enum Action {
    Go(Tab),
    Tool(WorkflowKind),
    Format(TargetFormat),
    AddFiles,
    AddFolder,
    StartConversion,
    Appearance(theme::Appearance),
    OpenAgent,
    CheckEngines,
    Link(&'static str),
}

/// Pages in the palette: page, icon, title, extra search words.
const PAGES: [(Tab, Icon, &str, &str); 8] = [
    (
        Tab::Convert,
        Icon::Home,
        "Convert",
        "home files queue formats",
    ),
    (
        Tab::Editors,
        Icon::Scissors,
        "Tools",
        "editors clip gif split merge trim pdf subtitles documents downloads",
    ),
    (
        Tab::Workflows,
        Icon::Document,
        "PDF and document tools",
        "file tools pdf subtitles documents downloads",
    ),
    (
        Tab::Agent,
        Icon::Sparkle,
        "Video Agent",
        "ai edit cut highlights",
    ),
    (Tab::Batch, Icon::Queue, "Batches", "batch many bulk"),
    (
        Tab::Profiles,
        Icon::Folder,
        "Profiles",
        "presets saved settings",
    ),
    (
        Tab::Plugins,
        Icon::Grid,
        "Plugins",
        "extensions executables",
    ),
    (
        Tab::Settings,
        Icon::Settings,
        "Settings",
        "preferences appearance engines about",
    ),
];

impl Default for VideoToolKitApp {
    fn default() -> Self {
        Self::with_profiles_directory(None)
    }
}

impl VideoToolKitApp {
    pub fn with_profiles_directory(directory: Option<&Path>) -> Self {
        let status = Arc::new(Mutex::new("Ready".to_string()));
        let processing = Arc::new(Mutex::new(false));

        Self {
            active_tab: crate::capture::Capture::page()
                .and_then(|page| Tab::from_name(&page))
                .unwrap_or(Tab::Convert),
            status: Arc::clone(&status),
            processing: Arc::clone(&processing),
            ffmpeg_available: file_conversion::dependencies()
                .iter()
                .any(|tool| tool.name == "FFmpeg" && tool.available),

            convert_tab: ConvertTab::new(Arc::clone(&status), Arc::clone(&processing)),
            workflow_tab: WorkflowTab::new(Arc::clone(&status), Arc::clone(&processing)),
            clipper_tab: ClipperTab::new(Arc::clone(&status), Arc::clone(&processing)),
            gif_converter_tab: GifConverterTab::new(Arc::clone(&status), Arc::clone(&processing)),
            gif_transparency_tab: GifTransparencyTab::new(
                Arc::clone(&status),
                Arc::clone(&processing),
            ),
            splitter_tab: SplitterTab::new(Arc::clone(&status), Arc::clone(&processing)),
            merger_tab: MergerTab::new(Arc::clone(&status), Arc::clone(&processing)),
            batch_tab: BatchTab::new(Arc::clone(&status), Arc::clone(&processing)),
            profiles_tab: ProfilesTab::with_directory(
                Arc::clone(&status),
                Arc::clone(&processing),
                directory,
            ),
            plugins_tab: PluginsTab::new(Arc::clone(&status), Arc::clone(&processing)),
            capture: crate::capture::Capture::from_env(),
            system_theme: None,
            auto_started: false,
            palette: {
                let mut palette = Palette::load();
                if let Some(query) = crate::capture::Capture::palette_query() {
                    palette.open(&query);
                }
                palette
            },
            title: APP_TITLE.to_string(),
            editor_previews: crate::preview::Previews::with_size(480, 270),
            last_editor: None,
        }
    }
}

/// How to install a missing engine, where there is one obvious command.
fn install_hint(name: &str) -> Option<&'static str> {
    let homebrew = cfg!(target_os = "macos");
    match name {
        "FFmpeg" | "ffprobe" | "ffmpeg" if homebrew => Some("brew install ffmpeg"),
        "ImageMagick" | "magick" if homebrew => Some("brew install imagemagick"),
        "gs" if homebrew => Some("brew install ghostscript"),
        "soffice" if homebrew => Some("brew install --cask libreoffice"),
        "python3" | "pandoc" | "yt-dlp" => Some("./scripts/setup-file-workflows.sh"),
        _ => None,
    }
}

/// Pages reachable with ⌘1…⌘6 (Ctrl elsewhere), in sidebar order.
const PAGE_SHORTCUTS: [Tab; 6] = [
    Tab::Convert,
    Tab::Editors,
    Tab::Agent,
    Tab::Batch,
    Tab::Profiles,
    Tab::Plugins,
];

/// Sidebar destination: page, icon, label.
type NavEntry = (Tab, Icon, &'static str);

struct EditorTool {
    tab: Tab,
    icon: Icon,
    /// Read when drawn, so the hue follows the light/dark palette.
    hue: fn() -> Color32,
    title: &'static str,
    description: &'static str,
}

const EDITOR_TOOLS: [EditorTool; 5] = [
    EditorTool {
        tab: Tab::Clipper,
        icon: Icon::Scissors,
        hue: theme::hue_video,
        title: "Clip video",
        description: "Extract precise time ranges from a longer recording.",
    },
    EditorTool {
        tab: Tab::GifConverter,
        icon: Icon::Play,
        hue: theme::hue_subtitle,
        title: "Make a GIF",
        description: "Turn a video into a looping GIF with frame rate and size control.",
    },
    EditorTool {
        tab: Tab::GifTransparency,
        icon: Icon::Image,
        hue: theme::hue_image,
        title: "GIF transparency",
        description: "Make the background of an animated GIF transparent.",
    },
    EditorTool {
        tab: Tab::Splitter,
        icon: Icon::Grid,
        hue: theme::hue_download,
        title: "Split video",
        description: "Divide a wide recording into equal vertical slices.",
    },
    EditorTool {
        tab: Tab::Merger,
        icon: Icon::Audio,
        hue: theme::hue_audio,
        title: "Merge media",
        description: "Pair a video with a new soundtrack and pick the output format.",
    },
];

impl Tab {
    fn key(&self) -> &'static str {
        match self {
            Tab::Convert => "convert",
            Tab::Workflows => "tools",
            Tab::Editors => "editors",
            Tab::Settings => "settings",
            Tab::Agent => "agent",
            Tab::Clipper => "clipper",
            Tab::GifConverter => "gif",
            Tab::GifTransparency => "transparency",
            Tab::Splitter => "splitter",
            Tab::Merger => "merger",
            Tab::Batch => "batch",
            Tab::Profiles => "profiles",
            Tab::Plugins => "plugins",
        }
    }
}

impl VideoToolKitApp {
    fn editors_active(&self) -> bool {
        matches!(
            self.active_tab,
            Tab::Editors
                | Tab::Workflows
                | Tab::Clipper
                | Tab::GifConverter
                | Tab::GifTransparency
                | Tab::Splitter
                | Tab::Merger
        )
    }

    /// Load files passed on the command line (`video-toolkit open …`).
    pub fn with_files(mut self, files: Vec<std::path::PathBuf>) -> Self {
        if files.is_empty() {
            return self;
        }
        // A capture run that opens an editor page hands the files to it.
        let tab = self.active_tab;
        if let Some((_, _, editor)) = self.editor_for(tab) {
            if editor.accept_drop(&files) {
                return self;
            }
        }
        self.active_tab = Tab::Convert;
        self.convert_tab.add_paths(files);
        self
    }

    fn busy(&self) -> bool {
        self.convert_tab.is_running()
            || self.workflow_tab.is_running()
            || *self.processing.lock().unwrap()
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        let pressed = |key| {
            ctx.input_mut(|input| {
                input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, key))
            })
        };
        // ⌘K toggles the palette anywhere. Ctrl+K edits text on Windows and
        // Linux, so there it waits until no text field has focus.
        let palette_key =
            cfg!(target_os = "macos") || !ctx.wants_keyboard_input() || self.palette.is_open();
        if palette_key && pressed(Key::K) {
            self.palette.toggle();
        }
        // `/` opens search too, as on GitHub and YouTube.
        if !self.palette.is_open() && !ctx.wants_keyboard_input() {
            let slash = ctx.input_mut(|input| {
                let before = input.events.len();
                input
                    .events
                    .retain(|event| !matches!(event, egui::Event::Text(text) if text == "/"));
                input.events.len() != before
            });
            if slash {
                self.palette.open("");
            }
        }
        if matches!(self.active_tab, Tab::Convert)
            && !self.palette.is_open()
            && self.convert_tab.can_start()
            && pressed(Key::Enter)
        {
            self.convert_tab.start(ctx.clone());
        }
        let digits = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
        ];
        for (key, tab) in digits.into_iter().zip(PAGE_SHORTCUTS.iter()) {
            if pressed(key) {
                self.active_tab = *tab;
                self.palette.close();
            }
        }
        if pressed(Key::O) && !self.busy() {
            self.palette.close();
            if matches!(self.active_tab, Tab::Workflows) {
                self.workflow_tab.pick_files();
            } else {
                self.active_tab = Tab::Convert;
                self.convert_tab.pick_files();
            }
        }
    }

    /// Files dropped on a page without its own drop zone open in Convert,
    /// which forwards PDFs, subtitles and documents to their Tools studio.
    fn route_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<std::path::PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect()
        });
        if dropped.is_empty() {
            return;
        }
        if self.busy() {
            toast::warning(
                ctx,
                "Finish or cancel the running task before adding files.",
            );
            return;
        }
        let tab = self.active_tab;
        if let Some((_, _, editor)) = self.editor_for(tab) {
            if editor.accept_drop(&dropped) {
                return;
            }
        }
        self.active_tab = Tab::Convert;
        self.convert_tab.add_paths(dropped);
    }

    /// Everything the command palette offers, in display order.
    fn commands(&self) -> Vec<Command<Action>> {
        let page_shortcut = |tab: Tab| {
            PAGE_SHORTCUTS
                .iter()
                .position(|page| *page == tab)
                .map(|index| theme::shortcut_label(&(index + 1).to_string()))
        };
        let mut commands: Vec<Command<Action>> = PAGES
            .iter()
            .map(|(tab, icon, title, keywords)| {
                Command::new(
                    format!("page:{}", tab.key()),
                    *title,
                    "Pages",
                    *icon,
                    Action::Go(*tab),
                )
                .keywords(*keywords)
                .shortcut(page_shortcut(*tab))
            })
            .collect();

        let actions = "Actions";
        commands.push(
            Command::new(
                "action:add-files",
                "Add files…",
                actions,
                Icon::Add,
                Action::AddFiles,
            )
            .keywords("open import choose browse")
            .hue(theme::accent())
            .shortcut(Some(theme::shortcut_label("O"))),
        );
        commands.push(
            Command::new(
                "action:add-folder",
                "Add a folder…",
                actions,
                Icon::Folder,
                Action::AddFolder,
            )
            .keywords("open import directory")
            .hue(theme::accent()),
        );
        if self.convert_tab.can_start() {
            commands.push(
                Command::new(
                    "action:start",
                    self.convert_tab.start_label(),
                    actions,
                    Icon::Play,
                    Action::StartConversion,
                )
                .keywords("start run go begin")
                .hue(theme::accent())
                .shortcut(Some(theme::shortcut_label("\u{21B5}"))),
            );
        }
        commands.push(
            Command::new(
                "action:agent",
                "Open Video Agent window",
                actions,
                Icon::Sparkle,
                Action::OpenAgent,
            )
            .keywords("ai editor launch")
            .hue(theme::accent()),
        );
        commands.push(
            Command::new(
                "action:engines",
                "Check engines again",
                actions,
                Icon::Settings,
                Action::CheckEngines,
            )
            .keywords("ffmpeg imagemagick dependencies install tools")
            .hue(theme::accent()),
        );
        for (appearance, icon, title) in [
            (theme::Appearance::Light, Icon::Sun, "Use light appearance"),
            (theme::Appearance::Dark, Icon::Moon, "Use dark appearance"),
            (
                theme::Appearance::System,
                Icon::Contrast,
                "Match system appearance",
            ),
        ] {
            if appearance != theme::appearance() {
                commands.push(
                    Command::new(
                        format!("appearance:{}", appearance.label().to_lowercase()),
                        title,
                        actions,
                        icon,
                        Action::Appearance(appearance),
                    )
                    .keywords("theme mode colour color night")
                    .hue(theme::accent()),
                );
            }
        }
        for (key, title, url) in [
            (
                "link:docs",
                "Open documentation",
                "https://github.com/Alaneel/video-toolkit/tree/master/docs",
            ),
            (
                "link:source",
                "View source on GitHub",
                "https://github.com/Alaneel/video-toolkit",
            ),
        ] {
            commands.push(
                Command::new(key, title, actions, Icon::External, Action::Link(url))
                    .keywords("help guide repository")
                    .hue(theme::accent()),
            );
        }

        for format in TargetFormat::all() {
            let name = format.to_string().to_uppercase();
            let (icon, hue, keywords) = if format.is_audio() {
                (Icon::Audio, theme::hue_audio(), "audio sound music extract")
            } else if format.is_image() {
                (Icon::Image, theme::hue_image(), "image photo picture")
            } else {
                (Icon::Video, theme::hue_video(), "video movie clip")
            };
            commands.push(
                Command::new(
                    format!("format:{}", format.extension()),
                    format!("Convert to {name}"),
                    "Convert to",
                    icon,
                    Action::Format(*format),
                )
                .keywords(keywords)
                .hue(hue),
            );
        }

        for tool in file_workflows::tools() {
            let studio = crate::tabs::workflow_tab::studio_for(tool.kind);
            commands.push(
                Command::new(
                    format!("tool:{:?}", tool.kind).to_lowercase(),
                    tool.title,
                    "Files and documents",
                    studio.icon(),
                    Action::Tool(tool.kind),
                )
                .keywords(tool.category)
                .detail(tool.description)
                .hue(studio.color()),
            );
        }

        for tool in &EDITOR_TOOLS {
            commands.push(
                Command::new(
                    format!("editor:{}", tool.tab.key()),
                    tool.title,
                    "Edit video",
                    tool.icon,
                    Action::Go(tool.tab),
                )
                .detail(tool.description)
                .hue((tool.hue)()),
            );
        }
        commands
    }

    fn run(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::Go(tab) => self.active_tab = tab,
            Action::Tool(kind) => {
                if self.busy() {
                    toast::warning(ctx, "Finish or cancel the running task first.");
                    return;
                }
                self.workflow_tab.open(kind, Vec::new());
                self.active_tab = Tab::Workflows;
            }
            Action::Format(format) => {
                self.convert_tab.set_format(format);
                self.active_tab = Tab::Convert;
                toast::info(
                    ctx,
                    format!(
                        "New conversions will make {} files.",
                        format.to_string().to_uppercase()
                    ),
                );
            }
            Action::AddFiles | Action::AddFolder => {
                if self.busy() {
                    toast::warning(
                        ctx,
                        "Finish or cancel the running task before adding files.",
                    );
                    return;
                }
                self.active_tab = Tab::Convert;
                if matches!(action, Action::AddFiles) {
                    self.convert_tab.pick_files();
                } else {
                    self.convert_tab.pick_folder();
                }
            }
            Action::StartConversion => {
                self.active_tab = Tab::Convert;
                self.convert_tab.start(ctx.clone());
            }
            Action::Appearance(appearance) => self.set_appearance(ctx, appearance),
            Action::OpenAgent => self.open_agent(ctx),
            Action::CheckEngines => self.check_engines(ctx),
            Action::Link(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
        }
    }

    fn set_appearance(&mut self, ctx: &egui::Context, appearance: theme::Appearance) {
        if let Err(error) = theme::set_appearance(appearance) {
            toast::error(ctx, format!("Appearance applied but not saved: {error}"));
        }
        theme::sync(ctx, self.system_theme);
    }

    fn open_agent(&mut self, ctx: &egui::Context) {
        let result = std::env::current_exe()
            .and_then(|exe| std::process::Command::new(exe).arg("agent").spawn());
        match result {
            Ok(_) => {
                *self.status.lock().unwrap() = "Video Agent opened in a separate window".into();
                toast::info(ctx, "Video Agent is opening in its own window.");
            }
            Err(error) => toast::error(ctx, format!("Cannot open Video Agent: {error}")),
        }
    }

    fn check_engines(&mut self, ctx: &egui::Context) {
        let engines: Vec<_> = file_conversion::dependencies()
            .into_iter()
            .chain(file_workflows::dependencies())
            .collect();
        self.ffmpeg_available = engines
            .iter()
            .any(|tool| tool.name == "FFmpeg" && tool.available);
        let missing: Vec<&str> = engines
            .iter()
            .filter(|tool| !tool.available)
            .map(|tool| tool.name.as_str())
            .collect();
        *self.status.lock().unwrap() = "Conversion tools checked".into();
        if missing.is_empty() {
            toast::success(ctx, "All engines are installed and ready.");
        } else {
            toast::warning(ctx, format!("Not installed: {}", missing.join(", ")));
        }
    }

    /// The sidebar's search field, which opens the command palette.
    fn search_button(&mut self, ui: &mut egui::Ui) {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, "Search or jump to")
        });
        let painter = ui.painter();
        let hovered = response.hovered();
        painter.rect(
            rect,
            theme::RADIUS,
            theme::surface(),
            Stroke::new(
                1.0_f32,
                if hovered {
                    theme::line_strong()
                } else {
                    theme::line()
                },
            ),
        );
        theme::paint_icon(
            painter,
            egui::Rect::from_center_size(
                egui::pos2(rect.left() + 18.0, rect.center().y),
                vec2(14.0, 14.0),
            ),
            Icon::Search,
            theme::muted(),
        );
        painter.text(
            egui::pos2(rect.left() + 34.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            "Search…",
            egui::FontId::proportional(13.0),
            theme::muted(),
        );
        let key = theme::shortcut_label("K");
        let size = theme::key_cap_size(painter, &key);
        let cap = egui::Rect::from_min_size(
            egui::pos2(rect.right() - 8.0 - size.x, rect.center().y - size.y / 2.0),
            size,
        );
        theme::paint_key_cap(painter, cap, &key);
        let response = response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Search pages, formats, tools and actions");
        if response.clicked() {
            self.palette.open("");
        }
    }

    /// Full-window hint while files are dragged over the app.
    fn drop_overlay(&self, ctx: &egui::Context) {
        let count = ctx
            .input(|input| input.raw.hovered_files.len())
            .max(crate::capture::Capture::simulated_hover_files());
        if count == 0 {
            return;
        }
        let destination = if self.busy() {
            "A task is running. Files can be added when it finishes.".to_string()
        } else {
            match self.active_tab {
                Tab::Workflows => format!("Adds to {}.", self.workflow_tab.studio_title()),
                Tab::Convert => {
                    "Adds to Convert. PDFs, subtitles and documents open in Tools.".into()
                }
                Tab::Clipper | Tab::GifConverter | Tab::Splitter | Tab::Merger => {
                    "Sets the source. Other files open in Convert.".into()
                }
                Tab::GifTransparency => "Adds GIFs, or a folder of them.".into(),
                _ => "Opens Convert with these files.".into(),
            }
        };
        let title = if count == 1 {
            "Drop to add 1 file".to_string()
        } else {
            format!("Drop to add {count} files")
        };
        egui::Area::new("drop_overlay")
            .order(egui::Order::Foreground)
            .fixed_pos(egui::Pos2::ZERO)
            .interactable(false)
            .show(ctx, |ui| {
                let screen = ctx.screen_rect();
                let painter = ui.painter();
                painter.rect_filled(screen, 0.0, theme::bg().gamma_multiply(0.82));
                let card = egui::Rect::from_center_size(screen.center(), vec2(440.0, 210.0));
                theme::paint_shadow(painter, card, 18.0);
                painter.rect(
                    card,
                    18.0,
                    theme::surface(),
                    Stroke::new(1.0_f32, theme::line()),
                );
                theme::dashed_rect(
                    painter,
                    card.shrink(12.0),
                    12.0,
                    Stroke::new(1.5_f32, theme::accent()),
                );
                let tile = egui::Rect::from_center_size(
                    card.center_top() + vec2(0.0, 62.0),
                    vec2(48.0, 48.0),
                );
                theme::paint_icon_tile(painter, tile, Icon::Upload, theme::accent());
                painter.text(
                    card.center_top() + vec2(0.0, 118.0),
                    egui::Align2::CENTER_CENTER,
                    title,
                    theme::semibold(18.0),
                    theme::text(),
                );
                painter.text(
                    card.center_top() + vec2(0.0, 146.0),
                    egui::Align2::CENTER_CENTER,
                    destination,
                    egui::FontId::proportional(13.0),
                    theme::muted(),
                );
            });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add_space(6.0);
        // Brand lockup.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let (rect, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, 9.0, theme::palette().brand);
            painter.rect_filled(
                egui::Rect::from_min_size(rect.min, vec2(32.0, 16.0)),
                egui::Rounding {
                    nw: 9.0,
                    ne: 9.0,
                    sw: 0.0,
                    se: 0.0,
                },
                theme::palette().brand_top,
            );
            if theme::is_dark() {
                painter.rect_stroke(rect, 9.0, Stroke::new(1.0_f32, theme::line_strong()));
            }
            theme::paint_icon(painter, rect.shrink(9.5), Icon::Play, Color32::WHITE);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(
                    RichText::new("Video Toolkit")
                        .font(theme::semibold(14.5))
                        .color(theme::text()),
                );
                ui.label(
                    RichText::new("Local media studio")
                        .size(11.5)
                        .color(theme::muted()),
                );
            });
        });
        ui.add_space(16.0);
        self.search_button(ui);
        ui.add_space(18.0);

        let groups: [(&str, &[NavEntry]); 2] = [
            (
                "Create",
                &[
                    (Tab::Convert, Icon::Home, "Convert"),
                    (Tab::Editors, Icon::Scissors, "Tools"),
                    (Tab::Agent, Icon::Sparkle, "Video Agent"),
                ],
            ),
            (
                "Automate",
                &[
                    (Tab::Batch, Icon::Queue, "Batches"),
                    (Tab::Profiles, Icon::Folder, "Profiles"),
                    (Tab::Plugins, Icon::Grid, "Plugins"),
                ],
            ),
        ];
        for (title, items) in groups {
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                theme::overline(ui, title);
            });
            ui.add_space(2.0);
            for (tab, symbol, label) in items {
                let selected = if matches!(tab, Tab::Editors) {
                    self.editors_active()
                } else {
                    self.active_tab == *tab
                };
                let shortcut = PAGE_SHORTCUTS
                    .iter()
                    .position(|page| page == tab)
                    .map(|index| theme::shortcut_label(&(index + 1).to_string()));
                if nav_item(ui, *symbol, label, selected, shortcut.as_deref()) {
                    self.active_tab = *tab;
                }
            }
            ui.add_space(18.0);
        }

        ui.add_space((ui.available_height() - 112.0).max(8.0));
        self.status_card(ui);
        ui.add_space(8.0);
        if nav_item(
            ui,
            Icon::Settings,
            "Settings",
            matches!(self.active_tab, Tab::Settings),
            None,
        ) {
            self.active_tab = Tab::Settings;
        }
    }

    /// The Tools library: focused video editors, then the PDF, subtitle,
    /// document and download studios.
    fn editors(&mut self, ui: &mut egui::Ui) {
        theme::page_header(
            ui,
            None,
            "Tools",
            "Focused editors for video, and helpers for PDFs, subtitles and documents.",
        );
        let mut chosen = None;
        let columns = ((ui.available_width() + 12.0) / 300.0)
            .floor()
            .clamp(1.0, 3.0) as usize;
        let grid = |ui: &mut egui::Ui, cards: &[(Icon, Color32, &str, &str)]| {
            let mut picked = None;
            for (row_index, row) in cards.chunks(columns).enumerate() {
                ui.columns(columns, |cols| {
                    for (index, (col, (icon, hue, title, description))) in
                        cols.iter_mut().zip(row).enumerate()
                    {
                        if tool_card(col, *icon, *hue, title, description) {
                            picked = Some(row_index * columns + index);
                        }
                    }
                });
                ui.add_space(4.0);
            }
            picked
        };
        theme::overline(ui, "Edit video");
        ui.add_space(2.0);
        let media: Vec<_> = EDITOR_TOOLS
            .iter()
            .map(|tool| (tool.icon, (tool.hue)(), tool.title, tool.description))
            .collect();
        if let Some(index) = grid(ui, &media) {
            chosen = Some(EDITOR_TOOLS[index].tab);
        }
        ui.add_space(20.0);
        theme::overline(ui, "Files and documents");
        ui.add_space(2.0);
        let studios = [
            Studio::Pdf,
            Studio::Subtitles,
            Studio::Documents,
            Studio::Downloads,
        ];
        let files: Vec<_> = studios
            .iter()
            .map(|studio| {
                (
                    studio.icon(),
                    studio.color(),
                    studio.title(),
                    studio.blurb(),
                )
            })
            .collect();
        if let Some(index) = grid(ui, &files) {
            self.workflow_tab
                .open(studios[index].default_kind(), Vec::new());
            chosen = Some(Tab::Workflows);
        }
        ui.add_space(20.0);
        theme::well().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                theme::icon(ui, Icon::Search, 14.0, theme::muted());
                ui.label(
                    RichText::new("Looking for something specific? Search every tool and format.")
                        .size(12.5)
                        .color(theme::text_2()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(theme::small_button(format!(
                            "Search  {}",
                            theme::shortcut_label("K")
                        )))
                        .clicked()
                    {
                        self.palette.open("");
                    }
                });
            });
        });
        if let Some(tab) = chosen {
            self.active_tab = tab;
        }
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        theme::page_header(
            ui,
            None,
            "Settings",
            "Appearance, local engines and how your files are handled.",
        );
        theme::constrained(ui, theme::FORM_WIDTH, |ui| {
            theme::section(
                ui,
                "Appearance",
                Some(
                    "System follows your Mac's light or dark setting. Both windows use the choice.",
                ),
                |ui| {
                    let current = theme::appearance();
                    let index = theme::Appearance::ALL
                        .iter()
                        .position(|item| *item == current)
                        .unwrap_or(0);
                    let labels = theme::Appearance::ALL.map(theme::Appearance::label);
                    if let Some(picked) = theme::segmented(ui, index, &labels) {
                        self.set_appearance(ui.ctx(), theme::Appearance::ALL[picked]);
                    }
                },
            );
            theme::section(
                ui,
                "Local engines",
                Some("Video and audio use FFmpeg; images use ImageMagick. Everything runs on this machine."),
                |ui| {
                    let dependencies: Vec<_> = file_conversion::dependencies()
                        .into_iter()
                        .chain(file_workflows::dependencies())
                        .collect();
                    for (index, dependency) in dependencies.iter().enumerate() {
                        if index > 0 {
                            ui.separator();
                        }
                        ui.horizontal(|ui| {
                            ui.set_min_height(34.0);
                            theme::icon_tile(
                                ui,
                                if dependency.available {
                                    Icon::Check
                                } else {
                                    Icon::Settings
                                },
                                if dependency.available { theme::success() } else { theme::warning() },
                                28.0,
                            );
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.label(
                                    RichText::new(&dependency.name)
                                        .font(theme::semibold(13.5))
                                        .color(theme::text()),
                                );
                                let location = dependency
                                    .path
                                    .as_ref()
                                    .map(|path| theme::display_path(path))
                                    .unwrap_or_else(|| "Not found on PATH".into());
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(location).monospace().size(11.0).color(theme::muted()),
                                    )
                                    .truncate(true),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if dependency.available {
                                        theme::badge(ui, "Ready", Tone::Success);
                                    } else {
                                        theme::badge(ui, "Not installed", Tone::Warning);
                                    }
                                },
                            );
                        });
                        if let (false, Some(command)) =
                            (dependency.available, install_hint(&dependency.name))
                        {
                            ui.horizontal(|ui| {
                                ui.add_space(36.0);
                                egui::Frame::none()
                                    .fill(theme::sunken())
                                    .stroke(Stroke::new(1.0_f32, theme::line()))
                                    .rounding(theme::RADIUS_SM)
                                    .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(command)
                                                .monospace()
                                                .color(theme::text()),
                                        );
                                    });
                                if ui
                                    .add(theme::small_button("Copy"))
                                    .on_hover_text("Copy the install command")
                                    .clicked()
                                {
                                    ui.output_mut(|output| output.copied_text = command.into());
                                    toast::success(ui.ctx(), format!("Copied “{command}”"));
                                }
                            });
                        }
                    }
                    ui.add_space(6.0);
                    if ui.add(theme::secondary_button("Check again")).clicked() {
                        self.check_engines(ui.ctx());
                    }
                },
            );
            theme::section(ui, "Privacy", None, |ui| {
                for (title, body) in [
                    ("No account, no upload", "Conversion and editing run locally; nothing leaves this machine unless you download from a link."),
                    ("Originals stay untouched", "New files are written next to a .converted suffix and verified before they are marked ready."),
                ] {
                    ui.horizontal(|ui| {
                        theme::icon(ui, Icon::Shield, 18.0, theme::accent());
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(RichText::new(title).font(theme::semibold(13.5)).color(theme::text()));
                            theme::hint(ui, body);
                        });
                    });
                }
            });
            theme::section(ui, "About", None, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Video Toolkit").font(theme::semibold(13.5)));
                    theme::badge(ui, concat!("v", env!("CARGO_PKG_VERSION")), Tone::Neutral);
                });
                theme::hint(
                    ui,
                    "Local video, audio, image and document conversion, focused editors and a reviewed video Agent. Written in Rust with egui.",
                );
                ui.horizontal(|ui| {
                    ui.hyperlink_to(
                        "Source on GitHub",
                        "https://github.com/Alaneel/video-toolkit",
                    );
                    ui.label(RichText::new("·").color(theme::faint()));
                    ui.hyperlink_to(
                        "Documentation",
                        "https://github.com/Alaneel/video-toolkit/tree/master/docs",
                    );
                    ui.label(RichText::new("·").color(theme::faint()));
                    ui.hyperlink_to(
                        "Releases",
                        "https://github.com/Alaneel/video-toolkit/releases",
                    );
                });
            });
        });
    }

    fn agent(&mut self, ui: &mut egui::Ui) {
        theme::page_header(
            ui,
            None,
            "Video Agent",
            "Describe the cut you want, review it, then export.",
        );
        theme::constrained(ui, theme::FORM_WIDTH, |ui| {
            theme::card().inner_margin(28.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    theme::icon_tile(ui, Icon::Sparkle, theme::accent(), 52.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(
                            RichText::new("An editor that shows its work")
                                .font(theme::bold(19.0))
                                .color(theme::text()),
                        );
                        theme::hint(
                            ui,
                            "The Agent samples moments from your footage, proposes a cut, and lets you adjust every segment before anything is exported.",
                        );
                    });
                });
                ui.add_space(18.0);
                ui.columns(3, |cols| {
                    for (col, (n, title, body)) in cols.iter_mut().zip([
                        ("1", "Explore", "Sampled frames and scenes, side by side."),
                        ("2", "Edit", "Accept, trim or drop each proposed segment."),
                        ("3", "Export", "Render and verify the final video locally."),
                    ]) {
                        theme::well().show(col, |ui| {
                            ui.set_width(ui.available_width());
                            ui.set_min_height(92.0);
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.label(RichText::new(n).font(theme::bold(18.0)).color(theme::accent()));
                            ui.label(RichText::new(title).font(theme::semibold(13.5)).color(theme::text()));
                            ui.add_space(-6.0);
                            ui.label(RichText::new(body).size(12.5).color(theme::muted()));
                            });
                        });
                    }
                });
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(theme::primary_button("Open Video Agent").min_size(vec2(180.0, 40.0)))
                        .clicked()
                    {
                        self.open_agent(ui.ctx());
                    }
                    ui.label(RichText::new("Opens in its own window").size(12.5).color(theme::muted()));
                });
            });
        });
    }

    /// Sidebar footer: engine health, then what the app is doing. It
    /// replaces a status bar, so the latest status is never more than a
    /// glance away. Click it for engine settings.
    fn status_card(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy();
        let status = self.status.lock().unwrap().clone();
        let failed = status.starts_with("Error") || status.starts_with("Cannot");
        let (dot, title) = if busy {
            (theme::accent(), "Working")
        } else if !self.ffmpeg_available {
            (theme::warning(), "FFmpeg missing")
        } else if failed {
            (theme::danger(), "Needs attention")
        } else {
            (theme::success(), "Engines ready")
        };
        let detail = if !busy && !failed && !self.ffmpeg_available {
            "Install it to convert media".to_string()
        } else if status == "Ready" {
            "Everything runs on this device".to_string()
        } else {
            status.clone()
        };
        let response = egui::Frame::none()
            .fill(theme::mix(theme::bg(), theme::text(), 0.035))
            .rounding(theme::RADIUS + 2.0)
            .inner_margin(egui::Margin::symmetric(12.0, 10.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.spacing_mut().interact_size.y = 16.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if busy {
                        ui.add(egui::Spinner::new().size(10.0).color(dot));
                    } else {
                        let (rect, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
                        ui.painter()
                            .circle_filled(rect.center(), 5.5, dot.gamma_multiply(0.2));
                        ui.painter().circle_filled(rect.center(), 3.0, dot);
                    }
                    ui.label(
                        RichText::new(title)
                            .font(theme::semibold(12.5))
                            .color(theme::text()),
                    );
                });
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    ui.add(
                        egui::Label::new(RichText::new(&detail).size(11.5).color(if failed {
                            theme::danger()
                        } else {
                            theme::muted()
                        }))
                        .truncate(true),
                    );
                });
            })
            .response
            .interact(Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if detail == status {
                format!("{status}\nClick for engine settings")
            } else {
                "Open engine settings".to_string()
            });
        if response.clicked() {
            self.active_tab = Tab::Settings;
        }
    }

    fn tool_page(&mut self, ui: &mut egui::Ui) {
        let enabled = !self.convert_tab.is_running() && !self.workflow_tab.is_running();
        egui::ScrollArea::vertical()
            .id_source(("tool_content", std::mem::discriminant(&self.active_tab)))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::none()
                    .inner_margin(egui::Margin {
                        left: 32.0,
                        right: 32.0,
                        top: 28.0,
                        bottom: 32.0,
                    })
                    .show(ui, |ui| {
                        if !enabled {
                            theme::well().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                theme::status_dot(
                                    ui,
                                    theme::accent(),
                                    "A conversion is running. Open its page to follow or cancel it.",
                                );
                            });
                            ui.add_space(14.0);
                        }
                        ui.add_enabled_ui(enabled, |ui| self.tool_page_body(ui));
                    });
            });
    }

    fn tool_page_body(&mut self, ui: &mut egui::Ui) {
        match self.active_tab {
            Tab::Editors => self.editors(ui),
            Tab::Settings => self.settings(ui),
            Tab::Agent => self.agent(ui),
            Tab::Batch => {
                theme::page_header(
                    ui,
                    None,
                    "Batches",
                    "Apply one editing operation to many files at once.",
                );
                theme::constrained(ui, theme::FORM_WIDTH, |ui| self.batch_tab.ui(ui));
            }
            Tab::Profiles => {
                theme::page_header(
                    ui,
                    None,
                    "Profiles",
                    "Saved settings you can reuse in batches.",
                );
                theme::constrained(ui, theme::FORM_WIDTH, |ui| self.profiles_tab.ui(ui));
            }
            Tab::Plugins => {
                theme::page_header(
                    ui,
                    None,
                    "Plugins",
                    "Extend the toolkit with local executables.",
                );
                self.plugins_tab.ui(ui);
            }
            Tab::Convert
            | Tab::Workflows
            | Tab::Clipper
            | Tab::GifConverter
            | Tab::GifTransparency
            | Tab::Splitter
            | Tab::Merger => {}
        }
    }

    /// The editor behind a page, with its title and tagline.
    fn editor_for(&mut self, tab: Tab) -> Option<(&'static str, &'static str, &mut dyn Editor)> {
        Some(match tab {
            Tab::Clipper => (
                "Clip video",
                "Choose the moments you want to keep.",
                &mut self.clipper_tab as &mut dyn Editor,
            ),
            Tab::GifConverter => (
                "Make a GIF",
                "A little motion, ready to share.",
                &mut self.gif_converter_tab,
            ),
            Tab::GifTransparency => (
                "GIF transparency",
                "Give your animation a clean background.",
                &mut self.gif_transparency_tab,
            ),
            Tab::Splitter => (
                "Split video",
                "One wide recording, several new perspectives.",
                &mut self.splitter_tab,
            ),
            Tab::Merger => (
                "Merge media",
                "Bring the picture and soundtrack together.",
                &mut self.merger_tab,
            ),
            _ => return None,
        })
    }

    /// An editor page: the source on the left, settings and the action in
    /// the inspector.
    fn editor_page(&mut self, ui: &mut egui::Ui) {
        let tab = self.active_tab;
        let busy = self.busy();
        let status = self.status.lock().unwrap().clone();
        let status = (self.last_editor == Some(tab) && !status.trim().is_empty()).then_some(status);
        let mut previews = std::mem::take(&mut self.editor_previews);
        let Some((title, description, editor)) = self.editor_for(tab) else {
            self.editor_previews = previews;
            return;
        };
        let response = editor::page(
            ui,
            title,
            description,
            editor,
            &mut previews,
            busy,
            status.as_deref(),
        );
        self.editor_previews = previews;
        if response.ran {
            self.last_editor = Some(tab);
        }
        if response.back {
            self.active_tab = Tab::Editors;
        }
    }
}

impl eframe::App for VideoToolKitApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.system_theme = frame.info().system_theme;
        theme::sync(ctx, self.system_theme);
        self.convert_tab.poll(ctx);
        self.workflow_tab.poll(ctx);
        self.editor_previews.poll(ctx);
        if let Some(capture) = &mut self.capture {
            // Documentation shots wait for thumbnails; a still of an
            // auto-started queue also waits for it to finish.
            let previews_ready = !self.convert_tab.previews_pending();
            let auto_start = crate::capture::Capture::auto_start();
            if auto_start && !self.auto_started && previews_ready && ctx.frame_nr() > 40 {
                self.auto_started = true;
                self.convert_tab.start(ctx.clone());
            }
            let finished = !auto_start || (self.auto_started && !self.convert_tab.is_running());
            capture.update_when(ctx, previews_ready && (capture.is_recording() || finished));
        }
        self.handle_shortcuts(ctx);
        // Pages read drops while they draw; remember who was on screen so a
        // drop elsewhere is routed exactly once, after the page has drawn.
        let page_handles_drops = matches!(self.active_tab, Tab::Convert | Tab::Workflows);
        egui::SidePanel::left("navigation")
            .resizable(false)
            .exact_width(SIDEBAR_WIDTH)
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(theme::bg())
                    .inner_margin(egui::Margin {
                        left: 12.0,
                        right: 10.0,
                        top: 18.0,
                        bottom: 12.0,
                    }),
            )
            .show(ctx, |ui| self.sidebar(ui));
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(theme::bg())
                    .inner_margin(egui::Margin {
                        left: 0.0,
                        right: theme::INSET,
                        top: theme::INSET,
                        bottom: theme::INSET,
                    }),
            )
            .show(ctx, |ui| {
                theme::content_panel(ui, |ui| match self.active_tab {
                    Tab::Convert => self.convert_tab.ui(ui),
                    Tab::Workflows => {
                        if self.workflow_tab.ui(ui) {
                            self.active_tab = Tab::Editors;
                        }
                    }
                    Tab::Clipper
                    | Tab::GifConverter
                    | Tab::GifTransparency
                    | Tab::Splitter
                    | Tab::Merger => self.editor_page(ui),
                    _ => self.tool_page(ui),
                })
            });
        if !page_handles_drops {
            self.route_dropped_files(ctx);
        }
        self.drop_overlay(ctx);
        if let Some((kind, inputs)) = self.convert_tab.take_workflow() {
            self.workflow_tab.open(kind, inputs);
            self.active_tab = Tab::Workflows;
        }
        if let Some(profile) = self.profiles_tab.take_batch_profile() {
            match self.batch_tab.apply_profile(&profile) {
                Ok(()) => {
                    self.active_tab = Tab::Batch;
                    let message = format!("Profile “{}” loaded. Add files to begin.", profile.name);
                    *self.status.lock().unwrap() = message.clone();
                    toast::success(ctx, message);
                }
                Err(error) => toast::error(ctx, format!("Cannot load profile: {error}")),
            }
        }
        if self.palette.is_open() {
            let commands = self.commands();
            if let Some(action) = self.palette.show(ctx, &commands) {
                self.run(ctx, action);
            }
        }
        self.update_title(ctx);
        toast::show(ctx, SIDEBAR_WIDTH, theme::INSET + 6.0);
    }
}

impl VideoToolKitApp {
    /// Show conversion progress in the window title (and so in the Dock,
    /// Mission Control and the taskbar), like HandBrake does.
    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match self.convert_tab.progress() {
            Some((finished, total, fraction)) => format!(
                "{:.0}% · Converting {} of {} — {APP_TITLE}",
                fraction * 100.0,
                (finished + 1).min(total),
                total
            ),
            None if self.workflow_tab.is_running() => format!("Working… — {APP_TITLE}"),
            None => APP_TITLE.to_string(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

fn nav_item(
    ui: &mut egui::Ui,
    symbol: Icon,
    label: &str,
    selected: bool,
    shortcut: Option<&str>,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, selected, label));
    let painter = ui.painter();
    if selected {
        painter.rect_filled(
            rect,
            theme::RADIUS,
            theme::mix(theme::bg(), theme::text(), 0.075),
        );
    } else if response.hovered() {
        painter.rect_filled(
            rect,
            theme::RADIUS,
            theme::mix(theme::bg(), theme::text(), 0.04),
        );
    }
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 21.0, rect.center().y),
        vec2(16.0, 16.0),
    );
    theme::paint_icon(
        painter,
        icon_rect,
        symbol,
        if selected {
            theme::accent()
        } else {
            theme::muted()
        },
    );
    painter.text(
        egui::pos2(rect.left() + 40.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        if selected {
            theme::semibold(13.5)
        } else {
            egui::FontId::proportional(13.5)
        },
        if selected {
            theme::text()
        } else {
            theme::text_2()
        },
    );
    if let (Some(shortcut), true) = (shortcut, response.hovered()) {
        let font = theme::semibold(11.0);
        let width = theme::keys_width(painter, shortcut, font.clone());
        theme::paint_keys(
            painter,
            egui::pos2(rect.right() - 10.0 - width, rect.center().y),
            shortcut,
            font,
            theme::faint(),
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// A library entry: tinted icon, title and one or two lines of detail.
fn tool_card(
    ui: &mut egui::Ui,
    symbol: Icon,
    hue: Color32,
    title: &str,
    description: &str,
) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 84.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, title));
    let hovered = ui.ctx().animate_bool(response.id, response.hovered());
    let painter = ui.painter();
    if hovered > 0.0 {
        theme::paint_shadow(painter, rect, theme::RADIUS_LG);
    }
    painter.rect(
        rect,
        theme::RADIUS_LG,
        theme::surface(),
        Stroke::new(
            1.0_f32,
            theme::mix(theme::line(), theme::line_hover(), hovered),
        ),
    );
    let tile = egui::Rect::from_min_size(rect.min + vec2(16.0, 16.0), vec2(36.0, 36.0));
    theme::paint_icon_tile(painter, tile, symbol, hue);
    let text_left = tile.right() + 14.0;
    let text_width = rect.right() - 36.0 - text_left;
    painter.text(
        egui::pos2(text_left, rect.top() + 17.0),
        egui::Align2::LEFT_TOP,
        title,
        theme::semibold(14.0),
        theme::text(),
    );
    let mut job = egui::text::LayoutJob::simple(
        description.to_owned(),
        egui::FontId::proportional(12.5),
        theme::muted(),
        text_width,
    );
    job.wrap.max_rows = 2;
    let galley = ui.fonts(|fonts| fonts.layout_job(job));
    painter.galley(egui::pos2(text_left, rect.top() + 38.0), galley);
    theme::paint_icon(
        painter,
        egui::Rect::from_center_size(
            egui::pos2(rect.right() - 20.0 + 3.0 * hovered, rect.top() + 26.0),
            vec2(13.0, 13.0),
        ),
        Icon::ChevronRight,
        theme::mix(theme::faint(), theme::text_2(), hovered),
    );
    theme::focus_ring(ui, response.has_focus(), rect, theme::RADIUS_LG);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_hints_cover_workflow_runtime_and_skip_system_tools() {
        assert_eq!(
            install_hint("pandoc"),
            Some("./scripts/setup-file-workflows.sh")
        );
        assert_eq!(
            install_hint("yt-dlp"),
            Some("./scripts/setup-file-workflows.sh")
        );
        assert_eq!(install_hint("curl"), None);
        if cfg!(target_os = "macos") {
            assert_eq!(install_hint("FFmpeg"), Some("brew install ffmpeg"));
        } else {
            assert_eq!(install_hint("FFmpeg"), None);
        }
    }

    #[test]
    fn page_shortcuts_follow_sidebar_order_without_duplicates() {
        for (index, page) in PAGE_SHORTCUTS.iter().enumerate() {
            assert!(PAGE_SHORTCUTS[..index]
                .iter()
                .all(|earlier| earlier != page));
        }
        assert_eq!(PAGE_SHORTCUTS[0], Tab::Convert);
    }
}
