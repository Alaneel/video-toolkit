use crate::editor::{self, Editor, SourceSpec};
use crate::preview::Previews;
use crate::theme::{self, Icon};
use eframe::egui::{self, Ui};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use common::{resolve_video_output, VideoFormat};
use merger::merge_audio_video;

#[derive(PartialEq)]
pub enum AudioSource {
    File,
    Extract,
}

pub struct MergerTab {
    video_file: String,
    audio_source: AudioSource,
    audio_file: String,
    audio_extract_file: String,
    output_file: String,
    use_shortest: bool,
    copy_codec: bool,
    status: Arc<Mutex<String>>,
    processing: Arc<Mutex<bool>>,
}

impl MergerTab {
    pub fn new(status: Arc<Mutex<String>>, processing: Arc<Mutex<bool>>) -> Self {
        Self {
            video_file: String::new(),
            audio_source: AudioSource::File,
            audio_file: String::new(),
            audio_extract_file: String::new(),
            output_file: String::new(),
            use_shortest: true,
            copy_codec: false,
            status,
            processing,
        }
    }

    fn suggest_output(&mut self) {
        let input_path = Path::new(&self.video_file);
        if let Some(stem) = input_path.file_stem() {
            let mut output_path =
                PathBuf::from(input_path.parent().unwrap_or_else(|| Path::new("")));
            output_path.push(format!("{}_merged", stem.to_string_lossy()));
            output_path.set_extension("mp4");
            self.output_file = output_path.to_string_lossy().to_string();
        }
    }
}

impl Editor for MergerTab {
    fn source(&mut self, ui: &mut Ui, previews: &mut Previews) {
        let video_extensions: Vec<String> = VideoFormat::all()
            .iter()
            .map(|format| format.extension().to_string())
            .collect();
        if editor::source_card(
            ui,
            previews,
            &mut self.video_file,
            &SourceSpec {
                label: "Picture",
                title: "Choose the video to keep",
                hint: "Its picture is kept; its sound is replaced",
                icon: Icon::Video,
                hue: theme::hue_video(),
                extensions: &video_extensions,
                slices: None,
            },
        ) && self.output_file.is_empty()
        {
            self.suggest_output();
        }
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            theme::overline(ui, "Soundtrack");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let current = if self.audio_source == AudioSource::File {
                    0
                } else {
                    1
                };
                if let Some(picked) = theme::segmented(ui, current, &["Audio file", "From a video"])
                {
                    self.audio_source = if picked == 0 {
                        AudioSource::File
                    } else {
                        AudioSource::Extract
                    };
                }
            });
        });
        match self.audio_source {
            AudioSource::File => {
                let audio: Vec<String> = ["aac", "mp3", "wav", "m4a"]
                    .iter()
                    .map(|e| e.to_string())
                    .collect();
                editor::source_card(
                    ui,
                    previews,
                    &mut self.audio_file,
                    &SourceSpec {
                        label: "",
                        title: "Choose the new soundtrack",
                        hint: "AAC, MP3, WAV or M4A",
                        icon: Icon::Audio,
                        hue: theme::hue_audio(),
                        extensions: &audio,
                        slices: None,
                    },
                );
            }
            AudioSource::Extract => {
                editor::source_card(
                    ui,
                    previews,
                    &mut self.audio_extract_file,
                    &SourceSpec {
                        label: "",
                        title: "Choose a video to take audio from",
                        hint: "Only its audio is used",
                        icon: Icon::Audio,
                        hue: theme::hue_audio(),
                        extensions: &video_extensions,
                        slices: None,
                    },
                );
            }
        }
    }

    fn settings(&mut self, ui: &mut Ui) {
        theme::inspector_heading(ui, "Timing and quality");
        editor::toggle(
            ui,
            &mut self.use_shortest,
            "Stop at the shorter input",
            "Otherwise the result runs as long as the longer one.",
        );
        editor::toggle(
            ui,
            &mut self.copy_codec,
            "Copy streams",
            "Faster, without re-encoding, when the formats allow it.",
        );
        editor::gap(ui);
        theme::inspector_heading(ui, "Save as");
        let formats = VideoFormat::all();
        let extensions: Vec<&str> = formats.iter().map(VideoFormat::extension).collect();
        editor::save_as(ui, &mut self.output_file, "merger_output", &extensions);
        theme::hint(
            ui,
            "The format follows the file extension; no extension means MP4.",
        );
    }

    fn action_label(&self) -> String {
        "Merge picture and sound".to_string()
    }

    fn missing(&self) -> Option<&'static str> {
        let audio = match self.audio_source {
            AudioSource::File => &self.audio_file,
            AudioSource::Extract => &self.audio_extract_file,
        };
        if self.video_file.trim().is_empty() {
            Some("Choose the video to keep.")
        } else if audio.trim().is_empty() {
            Some("Choose the soundtrack.")
        } else if self.output_file.trim().is_empty() {
            Some("Choose where to save the result.")
        } else {
            None
        }
    }

    fn accept_drop(&mut self, paths: &[PathBuf]) -> bool {
        let videos: Vec<String> = VideoFormat::all()
            .iter()
            .map(|format| format.extension().to_string())
            .collect();
        let audio: Vec<String> = ["aac", "mp3", "wav", "m4a"]
            .iter()
            .map(|e| e.to_string())
            .collect();
        let mut used = false;
        if let Some(video) = editor::matching(paths, &videos).first() {
            self.video_file = video.to_string_lossy().into_owned();
            if self.output_file.is_empty() {
                self.suggest_output();
            }
            used = true;
        }
        if let Some(track) = editor::matching(paths, &audio).first() {
            self.audio_source = AudioSource::File;
            self.audio_file = track.to_string_lossy().into_owned();
            used = true;
        }
        used
    }

    fn run(&mut self) {
        if self.video_file.is_empty() {
            *self.status.lock().unwrap() = "Error: Please select an input video file.".to_string();
            return;
        }

        let audio_source_valid = match self.audio_source {
            AudioSource::File => !self.audio_file.is_empty(),
            AudioSource::Extract => !self.audio_extract_file.is_empty(),
        };

        if !audio_source_valid {
            *self.status.lock().unwrap() = "Error: Please select an audio source.".to_string();
            return;
        }

        if self.output_file.is_empty() {
            *self.status.lock().unwrap() = "Error: Please specify an output file.".to_string();
            return;
        }

        match resolve_video_output(Path::new(&self.output_file), None) {
            Ok((output, _)) => {
                self.output_file = output.to_string_lossy().to_string();
            }
            Err(error) => {
                *self.status.lock().unwrap() = format!("Error: {}", error);
                return;
            }
        }

        // Start processing in a separate thread
        *self.status.lock().unwrap() = "Merging audio and video...".to_string();
        *self.processing.lock().unwrap() = true;

        // Clone values for thread
        let video_file = self.video_file.clone();
        let audio_source = match self.audio_source {
            AudioSource::File => self.audio_file.clone(),
            AudioSource::Extract => self.audio_extract_file.clone(),
        };
        let output_file = self.output_file.clone();
        let use_shortest = self.use_shortest;
        let copy_codec = self.copy_codec;
        let status_clone = Arc::clone(&self.status);
        let processing_clone = Arc::clone(&self.processing);

        thread::spawn(move || {
            let result = merge_audio_video(
                &video_file,
                &audio_source,
                &output_file,
                use_shortest,
                copy_codec,
            );

            match result {
                Ok(_) => {
                    *status_clone.lock().unwrap() = format!(
                        "Successfully merged audio and video. Output: {}",
                        output_file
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
