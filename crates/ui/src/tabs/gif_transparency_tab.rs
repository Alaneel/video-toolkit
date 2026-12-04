use crate::editor::{self, Editor};
use crate::preview::{self, Previews};
use crate::theme::{self, Icon};
use eframe::egui::{self, RichText, Ui};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use gif_transparency::{batch_process_gifs, process_directory};

pub struct GifTransparencyTab {
    input_paths: Vec<PathBuf>,
    directory_mode: bool,
    directory_path: String,
    recursive: bool,
    create_backup: bool,
    status: Arc<Mutex<String>>,
    processing: Arc<Mutex<bool>>,
}

impl GifTransparencyTab {
    pub fn new(status: Arc<Mutex<String>>, processing: Arc<Mutex<bool>>) -> Self {
        Self {
            input_paths: Vec::new(),
            directory_mode: true, // Default to directory mode
            directory_path: String::new(),
            recursive: true,
            create_backup: true,
            status,
            processing,
        }
    }

    /// GIFs directly inside the chosen folder, for the card's summary.
    fn folder_gif_count(&self) -> Option<usize> {
        let entries = std::fs::read_dir(self.directory_path.trim()).ok()?;
        Some(
            entries
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry
                        .path()
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("gif"))
                })
                .count(),
        )
    }
}

impl Editor for GifTransparencyTab {
    fn source(&mut self, ui: &mut Ui, previews: &mut Previews) {
        ui.horizontal(|ui| {
            theme::overline(ui, "GIFs");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mode = if self.directory_mode { 0 } else { 1 };
                if let Some(picked) = theme::segmented(ui, mode, &["A folder", "Individual files"])
                {
                    self.directory_mode = picked == 0;
                }
            });
        });
        if self.directory_mode {
            let empty = self.directory_path.trim().is_empty();
            let card = theme::card().inner_margin(16.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    theme::icon_tile(ui, Icon::Folder, theme::hue_image(), 44.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let folder = std::path::PathBuf::from(self.directory_path.trim());
                        let title = if empty {
                            "Choose a folder of GIFs".to_string()
                        } else {
                            folder
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| self.directory_path.clone())
                        };
                        ui.label(
                            RichText::new(title)
                                .font(theme::semibold(15.0))
                                .color(theme::text()),
                        );
                        let detail = if empty {
                            "Every GIF inside is processed, or drop a folder here.".to_string()
                        } else {
                            match self.folder_gif_count() {
                                Some(1) => format!(
                                    "1 GIF at the top level · {}",
                                    theme::display_path(&folder)
                                ),
                                Some(count) => format!(
                                    "{count} GIFs at the top level · {}",
                                    theme::display_path(&folder)
                                ),
                                None => "Folder not found".to_string(),
                            }
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(detail).size(12.5).color(theme::muted()),
                            )
                            .truncate(true),
                        );
                    });
                });
            });
            let _ = card;
            ui.horizontal(|ui| {
                if ui
                    .add(theme::small_button(if empty {
                        "Choose folder…"
                    } else {
                        "Change folder…"
                    }))
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        self.directory_path = path.to_string_lossy().to_string();
                    }
                }
            });
        } else {
            let mut to_remove = None;
            if self.input_paths.is_empty() {
                theme::well().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add_space(10.0);
                    theme::empty_state(
                        ui,
                        Icon::Image,
                        "No GIFs yet",
                        "Add GIF files, or drop them on this window.",
                    );
                    ui.add_space(10.0);
                });
            }
            let ctx = ui.ctx().clone();
            for (index, path) in self.input_paths.iter().enumerate() {
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 52.0),
                    egui::Sense::hover(),
                );
                let hovered = ui.rect_contains_pointer(rect);
                if hovered {
                    ui.painter()
                        .rect_filled(rect, theme::RADIUS, theme::sunken());
                }
                let thumb = egui::Rect::from_min_size(
                    rect.min + egui::vec2(8.0, 8.0),
                    egui::vec2(50.0, 36.0),
                );
                preview::paint(
                    ui,
                    thumb,
                    previews.get(&ctx, path),
                    Icon::Image,
                    theme::hue_image(),
                    6.0,
                );
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let preview = previews.get(&ctx, path);
                let mut facts: Vec<String> = preview
                    .summary()
                    .and_then(preview::summary_label)
                    .into_iter()
                    .collect();
                if let Ok(metadata) = std::fs::metadata(path) {
                    facts.push(editor::size_label(metadata.len()));
                }
                ui.painter().text(
                    egui::pos2(thumb.right() + 12.0, rect.center().y - 1.0),
                    egui::Align2::LEFT_BOTTOM,
                    name,
                    theme::semibold(13.0),
                    theme::text(),
                );
                ui.painter().text(
                    egui::pos2(thumb.right() + 12.0, rect.center().y + 2.0),
                    egui::Align2::LEFT_TOP,
                    facts.join(" · "),
                    egui::FontId::proportional(12.0),
                    theme::muted(),
                );
                let button = egui::Rect::from_center_size(
                    egui::pos2(rect.right() - 20.0, rect.center().y),
                    egui::vec2(28.0, 28.0),
                );
                if ui
                    .child_ui_with_id_source(
                        button,
                        egui::Layout::top_down(egui::Align::Min),
                        index,
                    )
                    .add(theme::IconButton::new(Icon::Close))
                    .on_hover_text("Remove")
                    .clicked()
                {
                    to_remove = Some(index);
                }
            }
            if let Some(index) = to_remove {
                self.input_paths.remove(index);
            }
            if ui.add(theme::small_button("+ Add GIF files…")).clicked() {
                if let Some(paths) = rfd::FileDialog::new()
                    .add_filter("GIF Files", &["gif"])
                    .pick_files()
                {
                    for path in paths {
                        if !self.input_paths.contains(&path) {
                            self.input_paths.push(path);
                        }
                    }
                }
            }
        }
        ui.add_space(10.0);
        theme::hint(
            ui,
            "Each frame’s background color becomes transparent. Originals are kept as backups unless you turn that off.",
        );
    }

    fn settings(&mut self, ui: &mut Ui) {
        theme::inspector_heading(ui, "Options");
        editor::toggle(
            ui,
            &mut self.recursive,
            "Include subfolders",
            "Look for GIFs in folders inside the chosen one too.",
        );
        editor::toggle(
            ui,
            &mut self.create_backup,
            "Keep a backup",
            "Save a copy of each original before changing it.",
        );
    }

    fn action_label(&self) -> String {
        if self.directory_mode {
            "Process folder".to_string()
        } else {
            match self.input_paths.len() {
                0 | 1 => "Process GIF".to_string(),
                count => format!("Process {count} GIFs"),
            }
        }
    }

    fn missing(&self) -> Option<&'static str> {
        if self.directory_mode && self.directory_path.trim().is_empty() {
            Some("Choose a folder of GIFs to start.")
        } else if !self.directory_mode && self.input_paths.is_empty() {
            Some("Add at least one GIF to start.")
        } else {
            None
        }
    }

    fn accept_drop(&mut self, paths: &[std::path::PathBuf]) -> bool {
        if let Some(folder) = paths.iter().find(|path| path.is_dir()) {
            self.directory_mode = true;
            self.directory_path = folder.to_string_lossy().into_owned();
            return true;
        }
        let gifs = editor::matching(paths, &["gif".to_string()]);
        if gifs.is_empty() {
            return false;
        }
        self.directory_mode = false;
        for gif in gifs {
            if !self.input_paths.contains(&gif) {
                self.input_paths.push(gif);
            }
        }
        true
    }

    fn run(&mut self) {
        // Validate inputs
        if self.directory_mode && self.directory_path.is_empty() {
            *self.status.lock().unwrap() = "Error: Please select a directory.".to_string();
            return;
        }

        if !self.directory_mode && self.input_paths.is_empty() {
            *self.status.lock().unwrap() =
                "Error: Please select at least one GIF file.".to_string();
            return;
        }

        // Start processing in a separate thread
        *self.status.lock().unwrap() = "Processing GIF files for transparency...".to_string();
        *self.processing.lock().unwrap() = true;

        // Clone values for thread
        let directory_mode = self.directory_mode;
        let directory_path = self.directory_path.clone();
        let input_paths = self.input_paths.clone();
        let recursive = self.recursive;
        let create_backup = self.create_backup;
        let status_clone = Arc::clone(&self.status);
        let processing_clone = Arc::clone(&self.processing);

        thread::spawn(move || {
            let result = if directory_mode {
                process_directory(&directory_path, recursive, create_backup)
            } else {
                batch_process_gifs(&input_paths, recursive, create_backup)
            };

            match result {
                Ok((success_count, total_count)) => {
                    *status_clone.lock().unwrap() = format!(
                        "Successfully processed {}/{} GIF files",
                        success_count, total_count
                    );
                }
                Err(e) => {
                    *status_clone.lock().unwrap() = format!("Error: {}", e);
                }
            }

            *processing_clone.lock().unwrap() = false;
        });
    }
}
