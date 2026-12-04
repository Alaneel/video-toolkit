use crate::editor::{self, Editor, SourceSpec};
use crate::preview::Previews;
use crate::theme::{self, Icon};
use eframe::egui::{self, RichText, Ui};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use clipper::clip_video_with_format;
use common::{validate_time_range, VideoFormat};

pub struct ClipperTab {
    input_file: String,
    output_dir: String,
    time_ranges: Vec<String>,
    copy_codec: bool,
    output_format: VideoFormat,
    suffix: String,
    status: Arc<Mutex<String>>,
    processing: Arc<Mutex<bool>>,
}

impl ClipperTab {
    pub fn new(status: Arc<Mutex<String>>, processing: Arc<Mutex<bool>>) -> Self {
        Self {
            input_file: String::new(),
            output_dir: String::from("output_clips"),
            time_ranges: vec![String::new()],
            copy_codec: false,
            output_format: VideoFormat::MP4,
            suffix: String::new(),
            status,
            processing,
        }
    }

    fn valid_ranges(&self) -> usize {
        self.time_ranges
            .iter()
            .filter(|range| validate_time_range(range).is_some())
            .count()
    }
}

impl Editor for ClipperTab {
    fn source(&mut self, ui: &mut Ui, previews: &mut Previews) {
        let extensions = common::get_supported_formats("clipper");
        editor::source_card(
            ui,
            previews,
            &mut self.input_file,
            &SourceSpec {
                label: "Video",
                title: "Choose a video to cut",
                hint: "MP4, MOV, MKV, WebM and more",
                icon: Icon::Video,
                hue: theme::hue_video(),
                extensions: &extensions,
                slices: None,
            },
        );
        ui.add_space(22.0);
        ui.horizontal(|ui| {
            theme::overline(ui, "Clips");
            if let Some(length) = editor::duration(previews, &self.input_file) {
                ui.label(
                    RichText::new(format!(
                        "· the video is {} long",
                        crate::preview::duration_label(length)
                    ))
                    .size(11.5)
                    .color(theme::faint()),
                );
            }
        });
        let mut remove = None;
        let count = self.time_ranges.len();
        for (index, range) in self.time_ranges.iter_mut().enumerate() {
            let valid = range.trim().is_empty() || validate_time_range(range).is_some();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (badge, _) =
                    ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(badge.center(), 13.0, theme::accent_soft());
                ui.painter().text(
                    badge.center(),
                    egui::Align2::CENTER_CENTER,
                    (index + 1).to_string(),
                    theme::semibold(12.0),
                    theme::accent(),
                );
                let response = ui.add(
                    egui::TextEdit::singleline(range)
                        .margin(egui::vec2(10.0, 7.0))
                        .hint_text("00:00:00-00:00:10")
                        .font(egui::TextStyle::Monospace)
                        .desired_width((ui.available_width() - 44.0).max(120.0)),
                );
                if !valid {
                    ui.painter().rect_stroke(
                        response.rect,
                        theme::RADIUS,
                        egui::Stroke::new(1.5_f32, theme::danger()),
                    );
                }
                if ui
                    .add_enabled(count > 1, theme::IconButton::new(Icon::Close))
                    .on_hover_text("Remove this clip")
                    .clicked()
                {
                    remove = Some(index);
                }
            });
        }
        if let Some(index) = remove {
            self.time_ranges.remove(index);
        }
        ui.horizontal(|ui| {
            ui.add_space(36.0);
            if ui.add(theme::small_button("+ Add clip")).clicked() {
                self.time_ranges.push(String::new());
            }
        });
        ui.add_space(4.0);
        theme::hint(
            ui,
            "Each range becomes its own file. Write them as start-end, for example 00:01:00-00:02:00.",
        );
    }

    fn settings(&mut self, ui: &mut Ui) {
        theme::inspector_heading(ui, "Format");
        editor::video_formats(ui, &mut self.output_format);
        editor::toggle(
            ui,
            &mut self.copy_codec,
            "Copy without re-encoding",
            "Much faster, but cuts land on the nearest keyframe.",
        );
        editor::gap(ui);
        editor::stacked(ui, "File name suffix", |ui| {
            theme::wide_input(ui, &mut self.suffix, "Optional, e.g. _clip");
        });
        editor::gap(ui);
        theme::inspector_heading(ui, "Save to");
        editor::folder(ui, &mut self.output_dir, "clipper_output");
    }

    fn action_label(&self) -> String {
        match self.valid_ranges() {
            0 | 1 => "Extract clip".to_string(),
            count => format!("Extract {count} clips"),
        }
    }

    fn missing(&self) -> Option<&'static str> {
        if self.input_file.trim().is_empty() {
            Some("Choose a video to start.")
        } else if self.valid_ranges() == 0 {
            Some("Add at least one time range, such as 00:00:05-00:00:12.")
        } else {
            None
        }
    }

    fn accept_drop(&mut self, paths: &[PathBuf]) -> bool {
        let videos = editor::matching(paths, &common::get_supported_formats("clipper"));
        match videos.first() {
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

        // Parse time ranges
        let mut parsed_ranges = Vec::new();
        let mut invalid_found = false;

        for range in &self.time_ranges {
            if range.trim().is_empty() {
                continue;
            }

            if let Some(parsed) = validate_time_range(range) {
                parsed_ranges.push(parsed);
            } else {
                *self.status.lock().unwrap() =
                    format!("Error: Invalid time range format: '{}'", range);
                invalid_found = true;
                break;
            }
        }

        if invalid_found || parsed_ranges.is_empty() {
            *self.status.lock().unwrap() = "Error: No valid time ranges provided.".to_string();
            return;
        }

        // Start processing in a separate thread
        *self.status.lock().unwrap() = "Processing video clips...".to_string();
        *self.processing.lock().unwrap() = true;

        // Clone values for thread
        let input_file = self.input_file.clone();
        let output_dir = self.output_dir.clone();
        let copy_codec = self.copy_codec;
        let output_format = self.output_format;
        let suffix = if self.suffix.is_empty() {
            None
        } else {
            Some(self.suffix.clone())
        };
        let status_clone = Arc::clone(&self.status);
        let processing_clone = Arc::clone(&self.processing);

        thread::spawn(move || {
            let result = clip_video_with_format(
                &input_file,
                &parsed_ranges,
                &output_dir,
                copy_codec,
                suffix.as_deref(),
                output_format,
            );

            match result {
                Ok(true) => {
                    *status_clone.lock().unwrap() = format!(
                        "Successfully extracted all {} clip(s).",
                        parsed_ranges.len()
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
