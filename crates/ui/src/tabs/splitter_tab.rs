use crate::editor::{self, Editor, SourceSpec};
use crate::preview::Previews;
use crate::theme::{self, Icon};
use eframe::egui::{self, Ui};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use common::VideoFormat;
use splitter::split_video_with_format;

pub struct SplitterTab {
    input_file: String,
    output_dir: String,
    prefix: String,
    encode_options: String,
    output_format: VideoFormat,
    force: bool,
    status: Arc<Mutex<String>>,
    processing: Arc<Mutex<bool>>,
}

impl SplitterTab {
    pub fn new(status: Arc<Mutex<String>>, processing: Arc<Mutex<bool>>) -> Self {
        Self {
            input_file: String::new(),
            output_dir: String::from("output_slices"),
            prefix: String::from("slice"),
            encode_options: String::new(),
            output_format: VideoFormat::MP4,
            force: false,
            status,
            processing,
        }
    }
}

impl Editor for SplitterTab {
    fn source(&mut self, ui: &mut Ui, previews: &mut Previews) {
        let extensions = common::get_supported_formats("splitter");
        editor::source_card(
            ui,
            previews,
            &mut self.input_file,
            &SourceSpec {
                label: "Video",
                title: "Choose a wide recording",
                hint: "Made for 1920×1080",
                icon: Icon::Grid,
                hue: theme::hue_download(),
                extensions: &extensions,
                slices: Some(5),
            },
        );
        ui.add_space(14.0);
        theme::hint(
            ui,
            "The picture is cut into five equal, full-height vertical slices, each saved as its own video.",
        );
    }

    fn settings(&mut self, ui: &mut Ui) {
        theme::inspector_heading(ui, "Format");
        editor::video_formats(ui, &mut self.output_format);
        editor::toggle(
            ui,
            &mut self.force,
            "Allow other sizes",
            "Split videos that are not 1920×1080 too.",
        );
        editor::gap(ui);
        editor::stacked(ui, "File name prefix", |ui| {
            theme::wide_input(ui, &mut self.prefix, "slice");
        });
        egui::CollapsingHeader::new(
            egui::RichText::new("FFmpeg options")
                .size(12.0)
                .color(theme::muted()),
        )
        .id_source("splitter_advanced")
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.encode_options)
                    .margin(egui::vec2(10.0, 7.0))
                    .font(egui::TextStyle::Monospace)
                    .hint_text("-c:v libx264 -crf 20")
                    .desired_width(f32::INFINITY),
            );
        });
        editor::gap(ui);
        theme::inspector_heading(ui, "Save to");
        editor::folder(ui, &mut self.output_dir, "splitter_output");
    }

    fn action_label(&self) -> String {
        "Split into 5 videos".to_string()
    }

    fn missing(&self) -> Option<&'static str> {
        self.input_file
            .trim()
            .is_empty()
            .then_some("Choose a video to start.")
    }

    fn accept_drop(&mut self, paths: &[PathBuf]) -> bool {
        match editor::matching(paths, &common::get_supported_formats("splitter")).first() {
            Some(video) => {
                self.input_file = video.to_string_lossy().into_owned();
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

        // Start processing in a separate thread
        *self.status.lock().unwrap() = "Processing video split...".to_string();
        *self.processing.lock().unwrap() = true;

        // Clone values for thread
        let input_file = self.input_file.clone();
        let output_dir = self.output_dir.clone();
        let prefix = self.prefix.clone();
        let encode_options = if self.encode_options.is_empty() {
            None
        } else {
            Some(self.encode_options.clone())
        };
        let force = self.force;
        let output_format = self.output_format;
        let status_clone = Arc::clone(&self.status);
        let processing_clone = Arc::clone(&self.processing);

        thread::spawn(move || {
            let result = split_video_with_format(
                &input_file,
                &output_dir,
                &prefix,
                encode_options.as_deref(),
                force,
                output_format,
            );

            match result {
                Ok(true) => {
                    *status_clone.lock().unwrap() = format!(
                        "Successfully split video into 5 slices. Files saved in: {}",
                        output_dir
                    );
                }
                Ok(false) => {
                    *status_clone.lock().unwrap() = "Completed with some errors.".to_string();
                }
                Err(e) => {
                    *status_clone.lock().unwrap() = format!("Error: {}", e);
                }
            }

            *processing_clone.lock().unwrap() = false;
        });
    }
}
