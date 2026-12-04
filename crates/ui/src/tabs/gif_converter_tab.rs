use crate::editor::{self, Editor, SourceSpec};
use crate::preview::Previews;
use crate::theme::{self, Icon};
use eframe::egui::Ui;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use gif_converter::{convert_video_to_gif, optimize_conversion_with_fps};

pub struct GifConverterTab {
    input_file: String,
    output_file: String,
    width: String,
    fps: String,
    max_size: String,
    optimize: bool,
    status: Arc<Mutex<String>>,
    processing: Arc<Mutex<bool>>,
}

impl GifConverterTab {
    pub fn new(status: Arc<Mutex<String>>, processing: Arc<Mutex<bool>>) -> Self {
        Self {
            input_file: String::new(),
            output_file: String::new(),
            width: String::new(),
            fps: String::from("10"),
            max_size: String::from("5.0"),
            optimize: true,
            status,
            processing,
        }
    }
}

impl Editor for GifConverterTab {
    fn source(&mut self, ui: &mut Ui, previews: &mut Previews) {
        let extensions: Vec<String> = ["mp4", "webm", "avi", "mov", "mkv"]
            .iter()
            .map(|e| e.to_string())
            .collect();
        let before = self.input_file.clone();
        if editor::source_card(
            ui,
            previews,
            &mut self.input_file,
            &SourceSpec {
                label: "Video",
                title: "Choose a video to loop",
                hint: "MP4, WebM, AVI, MOV or MKV",
                icon: Icon::Video,
                hue: theme::hue_video(),
                extensions: &extensions,
                slices: None,
            },
        ) && !self.input_file.is_empty()
        {
            // Follow the source unless the output was chosen by hand.
            if self.output_file.is_empty() || self.output_file == suggested_output(&before) {
                self.output_file = suggested_output(&self.input_file);
            }
        }
        ui.add_space(14.0);
        theme::hint(
            ui,
            "Lower frame rates and narrower widths make smaller files. With optimising on, \
             the toolkit tries several settings until the GIF fits the size limit.",
        );
    }

    fn settings(&mut self, ui: &mut Ui) {
        theme::inspector_heading(ui, "Look and size");
        editor::stacked(ui, "Width", |ui| {
            editor::number(
                ui,
                &mut self.width,
                "Auto",
                "px, or Auto for the source width",
            )
        });
        editor::stacked(ui, "Frame rate", |ui| {
            editor::number(ui, &mut self.fps, "10", "frames per second")
        });
        editor::stacked(ui, "Size limit", |ui| {
            editor::number(ui, &mut self.max_size, "5.0", "MB")
        });
        editor::toggle(
            ui,
            &mut self.optimize,
            "Optimise to fit",
            "Try several settings to meet the size limit.",
        );
        editor::gap(ui);
        theme::inspector_heading(ui, "Save as");
        editor::save_as(ui, &mut self.output_file, "gif_output", &["gif"]);
    }

    fn action_label(&self) -> String {
        "Make GIF".to_string()
    }

    fn missing(&self) -> Option<&'static str> {
        if self.input_file.trim().is_empty() {
            Some("Choose a video to start.")
        } else if self.output_file.trim().is_empty() {
            Some("Choose where to save the GIF.")
        } else {
            None
        }
    }

    fn accept_drop(&mut self, paths: &[PathBuf]) -> bool {
        let extensions: Vec<String> = ["mp4", "webm", "avi", "mov", "mkv"]
            .iter()
            .map(|e| e.to_string())
            .collect();
        match editor::matching(paths, &extensions).first() {
            Some(video) => {
                let before =
                    std::mem::replace(&mut self.input_file, video.to_string_lossy().into_owned());
                if self.output_file.is_empty() || self.output_file == suggested_output(&before) {
                    self.output_file = suggested_output(&self.input_file);
                }
                true
            }
            None => false,
        }
    }

    fn run(&mut self) {
        if self.input_file.is_empty() {
            *self.status.lock().unwrap() = "Error: Please select an input video file.".to_string();
            return;
        }

        if self.output_file.is_empty() {
            *self.status.lock().unwrap() = "Error: Please specify an output GIF file.".to_string();
            return;
        }

        // Parse options
        let width = if self.width.is_empty() {
            None
        } else {
            match self.width.parse::<u32>() {
                Ok(w) => Some(w),
                Err(_) => {
                    *self.status.lock().unwrap() =
                        "Error: Width must be a positive integer.".to_string();
                    return;
                }
            }
        };

        let fps = match self.fps.parse::<u32>() {
            Ok(f) => f,
            Err(_) => {
                *self.status.lock().unwrap() = "Error: FPS must be a positive integer.".to_string();
                return;
            }
        };

        let max_size = match self.max_size.parse::<f64>() {
            Ok(s) => s,
            Err(_) => {
                *self.status.lock().unwrap() =
                    "Error: Max size must be a positive number.".to_string();
                return;
            }
        };

        // Start processing in a separate thread
        *self.status.lock().unwrap() = "Converting video to GIF...".to_string();
        *self.processing.lock().unwrap() = true;

        // Clone values for thread
        let input_file = self.input_file.clone();
        let output_file = self.output_file.clone();
        let optimize = self.optimize;
        let status_clone = Arc::clone(&self.status);
        let processing_clone = Arc::clone(&self.processing);

        thread::spawn(move || {
            let result = if optimize {
                optimize_conversion_with_fps(&input_file, &output_file, max_size, width, fps)
            } else {
                convert_video_to_gif(&input_file, &output_file, width, fps, max_size)
            };

            match result {
                Ok(true) => {
                    *status_clone.lock().unwrap() = "Conversion successful!".to_string();
                }
                Ok(false) => {
                    *status_clone.lock().unwrap() =
                        format!("Output file exceeds size limit (> {}MB).", max_size);
                }
                Err(e) => {
                    *status_clone.lock().unwrap() = format!("Error: {}", e);
                }
            }

            *processing_clone.lock().unwrap() = false;
        });
    }
}

/// Default output for `input`: its name with `.gif`, next to it.
fn suggested_output(input: &str) -> String {
    let input_path = Path::new(input);
    match input_path.file_stem() {
        Some(stem) if !input.trim().is_empty() => {
            let mut output_path =
                PathBuf::from(input_path.parent().unwrap_or_else(|| Path::new("")));
            output_path.push(stem);
            output_path.set_extension("gif");
            output_path.to_string_lossy().to_string()
        }
        _ => String::new(),
    }
}
