//! The shared frame for the focused editors (Clip video, Make a GIF, GIF
//! transparency, Split video, Merge media).
//!
//! Every editor has the same shape as Convert and the File tools studios:
//! the source on the left, shown as a card with a real thumbnail; settings in
//! an inspector on the right; and the action pinned to the inspector's foot,
//! with that editor's latest result right under it.
use crate::os;
use crate::preview::{self, Preview, Previews};
use crate::theme::{self, Icon};
use eframe::egui::{self, vec2, Color32, RichText, Ui};
use std::path::{Path, PathBuf};

/// What an editor page provides to the shared frame.
pub trait Editor {
    /// The source files, and anything else that belongs with them (such as
    /// the clip ranges), drawn in the main column.
    fn source(&mut self, ui: &mut Ui, previews: &mut Previews);
    /// Options, drawn in the inspector.
    fn settings(&mut self, ui: &mut Ui);
    /// The action button's label, e.g. `Extract 2 clips`.
    fn action_label(&self) -> String;
    /// Why the action cannot run yet, or `None` when it can.
    fn missing(&self) -> Option<&'static str>;
    /// Start the job. Validation errors go to the shared status.
    fn run(&mut self);
    /// Take files dropped on the page. Returns false to let Convert have them.
    fn accept_drop(&mut self, paths: &[PathBuf]) -> bool;
}

/// What happened on an editor page this frame.
#[derive(Default)]
pub struct PageResponse {
    /// The "Tools" breadcrumb was clicked.
    pub back: bool,
    /// The action button was clicked.
    pub ran: bool,
}

/// Draw an editor page. `status` is the latest status when this editor ran
/// last; it shows under the action button.
pub fn page(
    ui: &mut Ui,
    title: &str,
    description: &str,
    editor: &mut dyn Editor,
    previews: &mut Previews,
    busy: bool,
    status: Option<&str>,
) -> PageResponse {
    let mut response = PageResponse::default();
    let full = ui.max_rect();
    if full.width() >= 820.0 {
        let split = full.right() - theme::INSPECTOR_WIDTH;
        let main = egui::Rect::from_min_max(full.min, egui::pos2(split, full.bottom()));
        let side = egui::Rect::from_min_max(egui::pos2(split, full.top()), full.max);
        theme::paint_inspector(ui.painter(), side);
        let mut main_ui = ui.child_ui(main, egui::Layout::top_down(egui::Align::Min));
        egui::ScrollArea::vertical()
            .id_source(("editor_main", title))
            .auto_shrink([false, false])
            .show(&mut main_ui, |ui| {
                page_frame().show(ui, |ui| {
                    response.back = theme::page_header(ui, Some("Tools"), title, description);
                    ui.add_enabled_ui(!busy, |ui| editor.source(ui, previews));
                });
            });
        let mut side_ui = ui.child_ui(side, egui::Layout::top_down(egui::Align::Min));
        let id = egui::Id::new(("editor_footer", title));
        let (body, footer) = theme::inspector_split(&side_ui, id);
        let mut body_ui = side_ui.child_ui(body, egui::Layout::top_down(egui::Align::Min));
        egui::ScrollArea::vertical()
            .id_source(("editor_inspector", title))
            .auto_shrink([false, false])
            .show(&mut body_ui, |ui| {
                egui::Frame::none()
                    .inner_margin(egui::Margin::symmetric(20.0, 24.0))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.add_enabled_ui(!busy, |ui| editor.settings(ui));
                    });
            });
        let mut footer_ui = side_ui.child_ui(footer, egui::Layout::top_down(egui::Align::Min));
        let used = egui::Frame::none()
            .inner_margin(20.0)
            .show(&mut footer_ui, |ui| {
                response.ran = action_footer(ui, editor, busy, status);
            })
            .response
            .rect
            .height();
        theme::record_footer(&side_ui, id, used);
    } else {
        egui::ScrollArea::vertical()
            .id_source(("editor_narrow", title))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                page_frame().show(ui, |ui| {
                    response.back = theme::page_header(ui, Some("Tools"), title, description);
                    ui.add_enabled_ui(!busy, |ui| editor.source(ui, previews));
                    ui.add_space(16.0);
                    theme::well().inner_margin(18.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.add_enabled_ui(!busy, |ui| editor.settings(ui));
                        ui.add_space(12.0);
                        response.ran = action_footer(ui, editor, busy, status);
                    });
                });
            });
    }
    response
}

fn page_frame() -> egui::Frame {
    egui::Frame::none().inner_margin(egui::Margin {
        left: 32.0,
        right: 28.0,
        top: 28.0,
        bottom: 28.0,
    })
}

/// The pinned action: the button, then why it is disabled, what is running,
/// or how the last run went. Returns true when the button was clicked.
fn action_footer(ui: &mut Ui, editor: &mut dyn Editor, busy: bool, status: Option<&str>) -> bool {
    ui.spacing_mut().item_spacing.y = 8.0;
    if busy {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(13.0).color(theme::accent()));
            ui.label(
                RichText::new(status.unwrap_or("Another task is running…"))
                    .font(theme::semibold(13.0))
                    .color(theme::text()),
            );
        });
        return false;
    }
    let missing = editor.missing();
    let clicked = ui
        .add_enabled(
            missing.is_none(),
            theme::primary_button(editor.action_label()).min_size(vec2(ui.available_width(), 40.0)),
        )
        .clicked();
    if clicked {
        editor.run();
    }
    if let Some(missing) = missing {
        theme::hint(ui, missing);
    } else if let Some(status) = status {
        let failed = status.starts_with("Error") || status.contains("errors");
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (icon, color) = if failed {
                (Icon::Alert, theme::danger())
            } else {
                (Icon::CheckCircle, theme::success())
            };
            theme::icon(ui, icon, 14.0, color);
            ui.add(
                egui::Label::new(RichText::new(status).size(12.0).color(if failed {
                    theme::danger()
                } else {
                    theme::text_2()
                }))
                .wrap(true),
            );
        });
    }
    clicked
}

/// How a source card describes what it wants.
pub struct SourceSpec<'a> {
    /// Small caption over the card: `Video`, `Soundtrack`.
    pub label: &'a str,
    /// Title of the empty card: `Choose a video`.
    pub title: &'a str,
    /// What fits, under the title: `MP4, MOV, MKV and more`.
    pub hint: &'a str,
    pub icon: Icon,
    pub hue: Color32,
    /// Extensions offered by the file picker.
    pub extensions: &'a [String],
    /// Draw this many equal vertical slices over the thumbnail.
    pub slices: Option<usize>,
}

/// A source file as a card. Empty, it is a drop target with a Choose button;
/// filled, it shows the thumbnail, name and media facts with Replace and
/// reveal buttons. Returns true when the path changed.
pub fn source_card(
    ui: &mut Ui,
    previews: &mut Previews,
    path: &mut String,
    spec: &SourceSpec,
) -> bool {
    let mut changed = false;
    if !spec.label.is_empty() {
        theme::overline(ui, spec.label);
    }
    let hovering = ui.is_enabled() && ui.ctx().input(|input| !input.raw.hovered_files.is_empty());
    let width = ui.available_width();
    if path.trim().is_empty() {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 196.0), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            theme::RADIUS_LG,
            if hovering {
                theme::accent_soft()
            } else {
                theme::sunken()
            },
        );
        theme::dashed_rect(
            painter,
            rect.shrink(0.5),
            theme::RADIUS_LG,
            egui::Stroke::new(
                1.2_f32,
                if hovering {
                    theme::accent()
                } else {
                    theme::line_strong()
                },
            ),
        );
        let tile =
            egui::Rect::from_center_size(rect.center_top() + vec2(0.0, 48.0), vec2(40.0, 40.0));
        theme::paint_shadow(painter, tile, 11.0);
        painter.rect(
            tile,
            11.0,
            theme::surface(),
            egui::Stroke::new(1.0_f32, theme::line()),
        );
        theme::paint_icon(painter, tile.shrink(11.0), spec.icon, spec.hue);
        painter.text(
            rect.center_top() + vec2(0.0, 90.0),
            egui::Align2::CENTER_CENTER,
            spec.title,
            theme::semibold(15.0),
            theme::text(),
        );
        painter.text(
            rect.center_top() + vec2(0.0, 112.0),
            egui::Align2::CENTER_CENTER,
            format!("{} · or drop it here", spec.hint),
            egui::FontId::proportional(12.5),
            theme::muted(),
        );
        let button =
            egui::Rect::from_center_size(rect.center_top() + vec2(0.0, 152.0), vec2(132.0, 34.0));
        if ui
            .put(button, theme::secondary_button("Choose file…"))
            .clicked()
        {
            changed |= pick(path, spec.extensions);
        }
        return changed;
    }

    let file = PathBuf::from(path.trim());
    let preview = previews.get(ui.ctx(), &file);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 156.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        theme::RADIUS_LG,
        theme::surface(),
        egui::Stroke::new(
            if hovering { 1.5_f32 } else { 1.0_f32 },
            if hovering {
                theme::accent()
            } else {
                theme::line()
            },
        ),
    );
    let thumb = egui::Rect::from_min_size(rect.min + vec2(12.0, 12.0), vec2(235.0, 132.0));
    preview::paint(ui, thumb, preview, spec.icon, spec.hue, theme::RADIUS);
    if let (Some(slices), Some(_)) = (spec.slices, preview.thumbnail()) {
        paint_slices(ui.painter(), thumb, slices);
    }
    let text = egui::Rect::from_min_max(
        egui::pos2(thumb.right() + 18.0, rect.top() + 18.0),
        egui::pos2(rect.right() - 16.0, rect.bottom() - 14.0),
    );
    let mut info = ui.child_ui(text, egui::Layout::top_down(egui::Align::Min));
    info.spacing_mut().item_spacing.y = 3.0;
    info.add(
        egui::Label::new(
            RichText::new(file_label(&file))
                .font(theme::semibold(16.0))
                .color(theme::text()),
        )
        .truncate(true),
    )
    .on_hover_text(file.display().to_string());
    info.label(
        RichText::new(facts(&file, preview))
            .size(12.5)
            .color(theme::muted()),
    );
    info.add(
        egui::Label::new(
            RichText::new(file.parent().map(theme::display_path).unwrap_or_default())
                .size(11.5)
                .color(theme::faint()),
        )
        .truncate(true),
    );
    info.add_space(10.0);
    info.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if ui.add(theme::small_button("Replace…")).clicked() {
            changed |= pick(path, spec.extensions);
        }
        if ui.add(theme::small_button(os::reveal_label())).clicked() {
            if let Err(error) = os::reveal(&file) {
                crate::toast::error(ui.ctx(), format!("Could not open the folder: {error}"));
            }
        }
        if ui
            .add(theme::IconButton::new(Icon::Close))
            .on_hover_text("Clear")
            .clicked()
        {
            path.clear();
            changed = true;
        }
    });
    changed
}

/// Dashed guides showing how the picture will be cut into slices.
fn paint_slices(painter: &egui::Painter, rect: egui::Rect, slices: usize) {
    let stroke = egui::Stroke::new(1.5_f32, Color32::WHITE.gamma_multiply(0.85));
    for index in 1..slices {
        let x = rect.left() + rect.width() * index as f32 / slices as f32;
        painter.extend(egui::Shape::dashed_line(
            &[
                egui::pos2(x, rect.top() + 4.0),
                egui::pos2(x, rect.bottom() - 4.0),
            ],
            stroke,
            5.0,
            4.0,
        ));
    }
    for index in 0..slices {
        let center = egui::pos2(
            rect.left() + rect.width() * (index as f32 + 0.5) / slices as f32,
            rect.bottom() - 14.0,
        );
        painter.circle_filled(center, 8.0, Color32::from_black_alpha(140));
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            (index + 1).to_string(),
            theme::semibold(10.5),
            Color32::WHITE,
        );
    }
}

fn pick(path: &mut String, extensions: &[String]) -> bool {
    let mut dialog = rfd::FileDialog::new();
    if !extensions.is_empty() {
        dialog = dialog.add_filter("Supported files", extensions);
    }
    match dialog.pick_file() {
        Some(file) => {
            *path = file.to_string_lossy().into_owned();
            true
        }
        None => false,
    }
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// `MOV · 1280×720 · 0:04 · 35.8 MB`, or why the file cannot be read.
fn facts(path: &Path, preview: &Preview) -> String {
    let Ok(metadata) = std::fs::metadata(path) else {
        return "File not found".to_string();
    };
    let mut parts = vec![path
        .extension()
        .map(|extension| extension.to_string_lossy().to_uppercase())
        .unwrap_or_else(|| "FILE".into())];
    parts.extend(preview.summary().and_then(preview::summary_label));
    parts.push(size_label(metadata.len()));
    parts.join(" · ")
}

pub fn size_label(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < units.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", units[unit])
    }
}

/// The video length the preview found, in seconds.
pub fn duration(previews: &Previews, path: &str) -> Option<f64> {
    previews
        .peek(Path::new(path.trim()))
        .summary()
        .and_then(|summary| summary.duration)
}

/// A label above a full-width control, for the narrow inspector.
pub fn stacked<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.label(RichText::new(label).size(12.5).color(theme::text_2()));
    ui.add_space(-4.0);
    add(ui)
}

/// A short number field with a unit after it. `hint` shows when empty.
pub fn number(ui: &mut Ui, value: &mut String, hint: &str, unit: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add(
            egui::TextEdit::singleline(value)
                .margin(vec2(10.0, 7.0))
                .hint_text(RichText::new(hint).color(theme::faint()))
                .desired_width(96.0),
        );
        // Truncate rather than widen the inspector.
        ui.add(
            egui::Label::new(RichText::new(unit).size(12.0).color(theme::muted())).truncate(true),
        );
    });
}

/// Video formats as tiles, four to a row.
pub fn video_formats(ui: &mut Ui, current: &mut common::VideoFormat) {
    let formats = common::VideoFormat::all();
    let gap = 6.0;
    let tile = vec2(((ui.available_width() - gap * 3.0) / 4.0).floor(), 30.0);
    for row in formats.chunks(4) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for format in row {
                let label = format.extension().to_uppercase();
                if theme::option_tile(ui, tile, &label, current == format, ui.is_enabled())
                    .clicked()
                {
                    *current = *format;
                }
            }
        });
        ui.add_space(-2.0);
    }
}

/// A destination folder: icon, name, parent and a Change button, with the
/// full path editable underneath on request.
pub fn folder(ui: &mut Ui, path: &mut String, id: &str) {
    destination(ui, path, id, Icon::Folder, || {
        rfd::FileDialog::new().pick_folder()
    });
}

/// A destination file chosen with a save dialog for `extensions`.
pub fn save_as(ui: &mut Ui, path: &mut String, id: &str, extensions: &[&str]) {
    let extensions: Vec<String> = extensions.iter().map(|e| e.to_string()).collect();
    destination(ui, path, id, Icon::Document, move || {
        rfd::FileDialog::new()
            .add_filter("Output", &extensions)
            .save_file()
    });
}

fn destination(
    ui: &mut Ui,
    path: &mut String,
    id: &str,
    icon: Icon,
    choose: impl FnOnce() -> Option<PathBuf>,
) {
    let current = PathBuf::from(path.trim());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        theme::icon_tile(ui, icon, theme::accent(), 30.0);
        // The button sits flush with the inspector's right edge.
        let button = theme::small_button("Change");
        let button_width = 72.0;
        let width = (ui.available_width() - button_width - 10.0).max(60.0);
        ui.allocate_ui_with_layout(
            vec2(width, 30.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                let (name, place) = if path.trim().is_empty() {
                    ("Chosen from the source".to_string(), String::new())
                } else {
                    (
                        file_label(&current),
                        current
                            .parent()
                            .filter(|parent| !parent.as_os_str().is_empty())
                            .map(theme::display_path)
                            .unwrap_or_else(|| "Next to where the app runs".into()),
                    )
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(name)
                            .font(theme::semibold(13.0))
                            .color(theme::text()),
                    )
                    .truncate(true),
                );
                ui.add(
                    egui::Label::new(RichText::new(place).size(11.5).color(theme::muted()))
                        .truncate(true),
                )
                .on_hover_text(path.as_str());
            },
        );
        if ui
            .add_sized(vec2(ui.available_width().max(button_width), 30.0), button)
            .clicked()
        {
            if let Some(chosen) = choose() {
                *path = chosen.to_string_lossy().into_owned();
            }
        }
    });
    egui::CollapsingHeader::new(RichText::new("Edit path").size(12.0).color(theme::muted()))
        .id_source(("edit_path", id))
        .show(ui, |ui| {
            theme::wide_input(ui, path, "Path");
        });
}

/// One checkbox with an explanation underneath.
pub fn toggle(ui: &mut Ui, value: &mut bool, label: &str, detail: &str) {
    theme::checkbox(ui, value, label);
    ui.horizontal(|ui| {
        ui.add_space(26.0);
        ui.add(egui::Label::new(RichText::new(detail).size(11.5).color(theme::muted())).wrap(true));
    });
}

/// Inspector group divider with breathing room.
pub fn gap(ui: &mut Ui) {
    ui.add_space(6.0);
    theme::divider(ui);
    ui.add_space(6.0);
}

/// Files that match one of `extensions` (lower case, without the dot).
pub fn matching(paths: &[PathBuf], extensions: &[String]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|path| {
            path.extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    extensions
                        .iter()
                        .any(|wanted| wanted.eq_ignore_ascii_case(extension))
                })
        })
        .cloned()
        .collect()
}
