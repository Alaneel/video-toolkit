use crate::preview::{self, Preview, Previews};
use crate::tabs::workflow_tab::{studio_for, Studio};
use crate::theme::{self, Icon, Tone};
use crate::{os, toast};
use eframe::egui::{self, Color32, RichText, Ui};
use file_conversion::{
    dependencies, output_requests, run_queue, CancelToken, ConversionRequest, DependencyStatus,
    JobState, QueueEvent, QueueReport, TargetFormat,
};
use file_workflows::WorkflowKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Icon, hue, title, detail, and what picking the card does.
type QuickCard<'a> = (
    Icon,
    Color32,
    &'a str,
    &'a str,
    Option<TargetFormat>,
    Option<WorkflowKind>,
);

const MAX_INPUTS: usize = 1_000;

#[derive(Clone, Copy, PartialEq)]
enum MediaFilter {
    All,
    Video,
    Audio,
    Image,
}

struct Workflow {
    title: &'static str,
    detail: &'static str,
    format: TargetFormat,
    category: MediaFilter,
}

const WORKFLOWS: &[Workflow] = &[
    Workflow {
        title: "Convert video",
        detail: "MP4, MKV, MOV and WebM",
        format: TargetFormat::Mp4,
        category: MediaFilter::Video,
    },
    Workflow {
        title: "MP4 → MP3",
        detail: "Keep just the sound from a video",
        format: TargetFormat::Mp3,
        category: MediaFilter::Audio,
    },
    Workflow {
        title: "HEIC to JPG",
        detail: "Convert iPhone photos to JPG",
        format: TargetFormat::Jpg,
        category: MediaFilter::Image,
    },
];

struct QueueEntry {
    input: PathBuf,
    /// The path as selected, which keys its preview.
    source: PathBuf,
    output: PathBuf,
    state: JobState,
    progress: f32,
    message: String,
    /// Input and output bytes, once the output is verified.
    sizes: Option<(u64, u64)>,
}

enum WorkerMessage {
    Event(QueueEvent),
    Finished(QueueReport),
    Panicked,
}

/// The GUI owns the editable form; a worker receives an immutable job snapshot.
pub struct ConvertTab {
    inputs: Vec<PathBuf>,
    output_directory: String,
    format: TargetFormat,
    workflow_search: String,
    media_filter: MediaFilter,
    workflow_navigation: Option<(WorkflowKind, Vec<PathBuf>)>,
    queue: Vec<QueueEntry>,
    receiver: Option<Receiver<WorkerMessage>>,
    worker: Option<thread::JoinHandle<()>>,
    cancel: Option<CancelToken>,
    dependency_status: Vec<DependencyStatus>,
    notice: Option<String>,
    /// Set by `/`; the search field takes focus on the next frame.
    focus_search: bool,
    previews: Previews,
    /// When the running queue started, for the time-left estimate.
    queue_started: Option<Instant>,
    /// How long the last finished queue took.
    queue_time: Option<Duration>,
    status: Arc<Mutex<String>>,
    processing: Arc<Mutex<bool>>,
}

impl ConvertTab {
    pub fn new(status: Arc<Mutex<String>>, processing: Arc<Mutex<bool>>) -> Self {
        Self {
            inputs: Vec::new(),
            output_directory: std::env::current_dir()
                .ok()
                .filter(|path| path.parent().is_some())
                .or_else(|| {
                    std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Downloads"))
                })
                .unwrap_or_else(std::env::temp_dir)
                .join("converted_media")
                .to_string_lossy()
                .into_owned(),
            format: TargetFormat::Mp4,
            workflow_search: String::new(),
            media_filter: MediaFilter::All,
            workflow_navigation: None,
            queue: Vec::new(),
            receiver: None,
            worker: None,
            cancel: None,
            dependency_status: dependencies(),
            notice: None,
            focus_search: false,
            previews: Previews::default(),
            queue_started: None,
            queue_time: None,
            status,
            processing,
        }
    }

    pub fn is_running(&self) -> bool {
        self.receiver.is_some()
    }

    /// Add files or folders, e.g. dropped on another page or passed to `open`.
    /// PDFs, subtitles and documents are routed to their File tools studio.
    pub fn add_paths(&mut self, paths: Vec<PathBuf>) {
        self.add_inputs(paths);
    }

    /// Focus the tool search on the next frame.
    pub fn focus_search(&mut self) {
        self.focus_search = true;
    }

    /// Start converting the selected files, as the Convert button does.
    pub fn start(&mut self, ctx: egui::Context) {
        if !self.inputs.is_empty() && !self.is_running() {
            self.start_queue(ctx);
        }
    }

    /// Open the system file picker, as the Add files button does.
    pub fn pick_files(&mut self) {
        self.choose_files();
    }

    /// Open the system folder picker, as the Add folder button does.
    pub fn pick_folder(&mut self) {
        self.choose_folder_inputs();
    }

    /// Choose the output format, as a Quick start card does.
    pub fn set_format(&mut self, format: TargetFormat) {
        self.format = format;
    }

    /// `Convert 3 files to MP4`: what the start button and ⌘↵ do.
    pub fn start_label(&self) -> String {
        let files = if self.inputs.len() == 1 {
            "1 file".to_string()
        } else {
            format!("{} files", self.inputs.len())
        };
        format!(
            "Convert {files} to {}",
            self.format.to_string().to_uppercase()
        )
    }

    /// Whether ⌘↵ would start a conversion now.
    pub fn can_start(&self) -> bool {
        !self.inputs.is_empty() && !self.is_running() && !*self.processing.lock().unwrap()
    }

    /// Whether thumbnails for visible files are still being made.
    pub fn previews_pending(&self) -> bool {
        self.previews.pending()
    }

    /// Finished and total jobs plus overall progress, while converting.
    pub fn progress(&self) -> Option<(usize, usize, f32)> {
        if !self.is_running() || self.queue.is_empty() {
            return None;
        }
        let finished = self
            .queue
            .iter()
            .filter(|entry| is_finished(entry.state))
            .count();
        Some((finished, self.queue.len(), self.done_fraction()))
    }

    /// Share of the queue's work done, counting the running job's progress.
    fn done_fraction(&self) -> f32 {
        let done: f32 = self
            .queue
            .iter()
            .map(|entry| match entry.state {
                JobState::Queued => 0.0,
                JobState::Running | JobState::Validating => entry.progress,
                _ => 1.0,
            })
            .sum();
        done / self.queue.len().max(1) as f32
    }

    /// Time left, extrapolated from the work done so far. `None` until there
    /// is enough signal for an honest estimate.
    fn time_left(&self) -> Option<Duration> {
        let elapsed = self.queue_started?.elapsed();
        estimate_remaining(elapsed, self.done_fraction())
    }

    pub fn take_workflow(&mut self) -> Option<(WorkflowKind, Vec<PathBuf>)> {
        self.workflow_navigation.take()
    }

    /// Drain updates even while another tab is visible.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.previews.poll(ctx);
        while let Some(receiver) = self.receiver.as_ref() {
            let next = receiver.try_recv();
            match next {
                Ok(WorkerMessage::Event(event)) => {
                    if let Some(entry) = self.queue.get_mut(event.index) {
                        entry.state = event.state;
                        entry.progress = if event.progress.is_finite() {
                            event.progress.clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        entry.message = event.message;
                    }
                }
                Ok(WorkerMessage::Finished(report)) => {
                    for result in &report.jobs {
                        if let Some(entry) = self.queue.get_mut(result.index) {
                            entry.state = result.state;
                            entry.output = result.output.clone();
                            if matches!(result.state, JobState::Completed) {
                                entry.progress = 1.0;
                                entry.message = "Output verified".to_string();
                                entry.sizes = file_size(&entry.input).zip(file_size(&entry.output));
                            } else if let Some(error) = &result.error {
                                entry.message = error.clone();
                            }
                        }
                    }
                    let completed = report
                        .jobs
                        .iter()
                        .filter(|job| matches!(job.state, JobState::Completed))
                        .count();
                    let cancelled = report
                        .jobs
                        .iter()
                        .filter(|job| matches!(job.state, JobState::Cancelled))
                        .count();
                    let failed = report.jobs.len().saturating_sub(completed + cancelled);
                    *self.status.lock().unwrap() = format!(
                        "Conversion queue finished: {completed} verified, {cancelled} cancelled, {failed} failed."
                    );
                    self.queue_time = self.queue_started.take().map(|started| started.elapsed());
                    self.announce(ctx, completed, cancelled, failed);
                    self.receiver = None;
                    self.cancel = None;
                    if let Some(worker) = self.worker.take() {
                        let _ = worker.join();
                    }
                    break;
                }
                Ok(WorkerMessage::Panicked) | Err(TryRecvError::Disconnected) => {
                    for entry in &mut self.queue {
                        if matches!(
                            entry.state,
                            JobState::Queued | JobState::Running | JobState::Validating
                        ) {
                            entry.state = JobState::Failed;
                            entry.message =
                                "The conversion worker stopped unexpectedly".to_string();
                        }
                    }
                    self.notice = Some("The conversion worker stopped unexpectedly".to_string());
                    *self.status.lock().unwrap() = self.notice.clone().unwrap();
                    toast::error(ctx, "The conversion worker stopped unexpectedly.");
                    self.queue_started = None;
                    *self.processing.lock().unwrap() = false;
                    self.receiver = None;
                    self.cancel = None;
                    if let Some(worker) = self.worker.take() {
                        let _ = worker.join();
                    }
                    break;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        if self.is_running() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// Toast for a finished queue, with a shortcut to the first output, and
    /// a Dock bounce if the window is in the background.
    fn announce(&self, ctx: &egui::Context, completed: usize, cancelled: usize, failed: usize) {
        let done: Vec<&QueueEntry> = self
            .queue
            .iter()
            .filter(|entry| matches!(entry.state, JobState::Completed))
            .collect();
        let single = (done.len() == 1).then(|| file_name(&done[0].input));
        let format = done
            .first()
            .map(|entry| extension_label(&entry.output))
            .unwrap_or_default();
        let (kind, text) = queue_summary(completed, cancelled, failed, single.as_deref(), &format);
        match done.first() {
            Some(entry) => toast::with_reveal(ctx, kind, text, entry.output.clone()),
            None => toast::notify(ctx, kind, text),
        }
        toast::request_attention(ctx);
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical()
            .id_source("conversion_page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::none()
                    .inner_margin(egui::Margin {
                        left: 40.0,
                        right: 32.0,
                        top: 32.0,
                        bottom: 32.0,
                    })
                    .show(ui, |ui| self.page_ui(ui));
            });
    }

    fn page_ui(&mut self, ui: &mut Ui) {
        let available = ui.available_width();
        let editable = !self.is_running() && !*self.processing.lock().unwrap();
        if editable {
            let dropped = ui.ctx().input(|input| input.raw.dropped_files.clone());
            self.add_inputs(dropped.into_iter().filter_map(|file| file.path).collect());
        }
        if available >= 760.0 {
            let queue_width = (available * 0.3).clamp(260.0, 320.0);
            let gap = 28.0;
            let workspace_width = available - queue_width - gap;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    egui::vec2(workspace_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.set_width(workspace_width);
                        self.workspace_ui(ui, editable);
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(queue_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.set_width(queue_width);
                        self.queue_ui(ui);
                    },
                );
            });
        } else {
            self.workspace_ui(ui, editable);
            ui.add_space(18.0);
            self.queue_ui(ui);
        }
    }

    fn workspace_ui(&mut self, ui: &mut Ui, editable: bool) {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
        theme::page_header(
            ui,
            None,
            "Convert",
            "Search for a tool, drop your files, or start from a link.",
        );
        ui.add_enabled_ui(editable, |ui| {
            self.workflows_ui(ui);
            ui.add_space(22.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Source")
                        .font(theme::semibold(15.0))
                        .color(theme::text()),
                );
                ui.add_space((ui.available_width() - 254.0).max(0.0));
                if theme::segmented(ui, 0, &["From files", "From a link"]) == Some(1) {
                    self.workflow_navigation = Some((WorkflowKind::Download, Vec::new()));
                }
            });
            ui.add_space(6.0);
            if self.inputs.is_empty() {
                self.drop_zone_ui(ui);
            } else {
                self.files_ui(ui);
            }
            if self.inputs.is_empty() {
                return;
            }
            ui.add_space(14.0);
            self.output_ui(ui);
            ui.add_space(14.0);
            let action = if self.is_running() {
                "Converting files…".to_string()
            } else {
                self.start_label()
            };
            let start = theme::wide_primary(ui, !self.inputs.is_empty(), action);
            // Shortcut hint inside the button, as in Linear and Raycast.
            let keys = theme::shortcut_label("\u{21B5}");
            let font = theme::semibold(12.0);
            let width = theme::keys_width(ui.painter(), &keys, font.clone());
            theme::paint_keys(
                ui.painter(),
                start.rect.right_center() - egui::vec2(16.0 + width, 0.0),
                &keys,
                font,
                Color32::WHITE.gamma_multiply(0.7),
            );
            if start.on_hover_text("Start converting").clicked() {
                self.start_queue(ui.ctx().clone());
            }
        });
        if !editable && !self.is_running() {
            ui.add_space(8.0);
            theme::hint(
                ui,
                "Another tool is working. Your files are ready when it finishes.",
            );
        }
        if let Some(notice) = &self.notice {
            ui.add_space(10.0);
            theme::well().show(ui, |ui| {
                ui.set_width(ui.available_width());
                theme::hint(ui, notice);
            });
        }
        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            for text in [
                "Folders include subfolders",
                "Originals stay unchanged",
                "Every output is verified",
            ] {
                theme::icon_label(ui, Icon::Check, theme::success(), text);
            }
        });
        ui.add_space(8.0);
        ui.collapsing(
            RichText::new("Advanced settings")
                .font(theme::semibold(13.0))
                .color(theme::text_2()),
            |ui| {
                ui.add_enabled_ui(editable, |ui| {
                    theme::field(ui, "Output path", |ui| {
                        theme::wide_input(ui, &mut self.output_directory, "Folder for new files");
                    });
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Local conversion tools")
                        .font(theme::semibold(13.0))
                        .color(theme::text()),
                );
                for dependency in &self.dependency_status {
                    let location = dependency
                        .path
                        .as_ref()
                        .map(|path| theme::display_path(path))
                        .unwrap_or_else(|| "Not installed".to_string());
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{} · {}", dependency.name, location))
                                .size(12.0)
                                .color(theme::muted()),
                        )
                        .wrap(true),
                    );
                }
                if ui.add(quiet_button("Check tools again")).clicked() {
                    self.dependency_status = dependencies();
                }
                theme::hint(
                    ui,
                    "Images use the first frame. JPEG replaces transparency with white.",
                );
            },
        );
    }

    fn workflows_ui(&mut self, ui: &mut Ui) {
        let focused_id = egui::Id::new("conversion_search_focused");
        let focused = ui
            .ctx()
            .data(|data| data.get_temp::<bool>(focused_id))
            .unwrap_or(false);
        let search = egui::Frame::none()
            .fill(theme::surface())
            .stroke(egui::Stroke::new(
                1.0_f32,
                if focused {
                    theme::accent()
                } else {
                    theme::line_strong()
                },
            ))
            .rounding(theme::RADIUS_LG)
            .inner_margin(egui::Margin::symmetric(14.0, 11.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    theme::icon(ui, Icon::Search, 17.0, theme::muted());
                    let width = (ui.available_width()
                        - if self.workflow_search.is_empty() {
                            60.0
                        } else {
                            64.0
                        })
                    .max(80.0);
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.workflow_search)
                            .frame(false)
                            .desired_width(width)
                            .font(egui::FontId::proportional(15.0))
                            .hint_text(
                                RichText::new("Try “merge PDFs”, “subtitles”, “HEIC to JPG”…")
                                    .color(theme::faint()),
                            ),
                    );
                    if std::mem::take(&mut self.focus_search) {
                        response.request_focus();
                    }
                    if !self.workflow_search.is_empty() {
                        if ui.add(quiet_button("Clear")).clicked() {
                            self.workflow_search.clear();
                        }
                    } else if !response.has_focus() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            theme::kbd(ui, "/").on_hover_text("Press / to search tools");
                        });
                    }
                    response.has_focus()
                })
                .inner
            });
        let has_focus = search.inner;
        ui.ctx()
            .data_mut(|data| data.insert_temp(focused_id, has_focus));
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(5.0, 8.0);
            for (label, filter) in [
                ("All", MediaFilter::All),
                ("Video", MediaFilter::Video),
                ("Audio", MediaFilter::Audio),
                ("Images", MediaFilter::Image),
            ] {
                if theme::chip(ui, label, self.media_filter == filter, None).clicked() {
                    self.media_filter = filter;
                }
            }
            let (rect, _) = ui.allocate_exact_size(egui::vec2(9.0, 30.0), egui::Sense::hover());
            ui.painter().line_segment(
                [
                    egui::pos2(rect.center().x, rect.top() + 7.0),
                    egui::pos2(rect.center().x, rect.bottom() - 7.0),
                ],
                egui::Stroke::new(1.0_f32, theme::line()),
            );
            for studio in [Studio::Pdf, Studio::Subtitles, Studio::Documents] {
                if theme::chip(ui, studio.title(), false, Some(studio.color()))
                    .on_hover_text(studio.blurb())
                    .clicked()
                {
                    self.workflow_navigation = Some((studio.default_kind(), Vec::new()));
                }
            }
        });
        ui.add_space(16.0);
        ui.label(
            RichText::new("Quick start")
                .font(theme::semibold(15.0))
                .color(theme::text()),
        );
        ui.add_space(4.0);
        let search = self.workflow_search.trim().to_lowercase();
        let mut cards: Vec<QuickCard> = Vec::new();
        for workflow in WORKFLOWS {
            let matches_category =
                self.media_filter == MediaFilter::All || self.media_filter == workflow.category;
            let searchable = format!("{} {} {}", workflow.title, workflow.detail, workflow.format)
                .to_lowercase();
            if !matches_category || !searchable.contains(&search) {
                continue;
            }
            let (icon, hue) = match workflow.category {
                MediaFilter::Audio => (Icon::Audio, theme::hue_audio()),
                MediaFilter::Image => (Icon::Image, theme::hue_image()),
                _ => (Icon::Video, theme::hue_video()),
            };
            cards.push((
                icon,
                hue,
                workflow.title,
                workflow.detail,
                Some(workflow.format),
                None,
            ));
        }
        let tools = file_workflows::tools();
        if self.media_filter == MediaFilter::All {
            for tool in &tools {
                let haystack =
                    format!("{} {} {}", tool.title, tool.category, tool.description).to_lowercase();
                if (!search.is_empty() && haystack.contains(&search))
                    || (search.is_empty() && tool.kind == WorkflowKind::PdfMerge)
                {
                    let studio = studio_for(tool.kind);
                    cards.push((
                        studio.icon(),
                        studio.color(),
                        tool.title.as_str(),
                        tool.description.as_str(),
                        None,
                        Some(tool.kind),
                    ));
                }
            }
        }
        if cards.is_empty() {
            theme::hint(
                ui,
                "No matching workflows. Try another search or choose a format below.",
            );
            return;
        }
        // About 240 px per card keeps titles and details on one line each.
        let columns = ((ui.available_width() + 8.0) / 240.0)
            .floor()
            .clamp(1.0, 4.0) as usize;
        let mut navigate = None;
        for row in cards.chunks(columns) {
            ui.columns(columns, |cols| {
                for (col, (icon, hue, title, detail, format, kind)) in cols.iter_mut().zip(row) {
                    let selected = format.is_some_and(|format| format == self.format);
                    if quick_card(col, *icon, *hue, title, detail, selected) {
                        if let Some(format) = format {
                            self.format = *format;
                        }
                        if let Some(kind) = kind {
                            navigate = Some(*kind);
                        }
                    }
                }
            });
        }
        if let Some(kind) = navigate {
            self.workflow_navigation = Some((kind, Vec::new()));
        }
    }

    fn drop_zone_ui(&mut self, ui: &mut Ui) {
        let hovered = ui.ctx().input(|input| !input.raw.hovered_files.is_empty());
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), 248.0),
            egui::Sense::hover(),
        );
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            theme::RADIUS_LG,
            if hovered {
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
                if hovered {
                    theme::accent()
                } else {
                    theme::line_strong()
                },
            ),
        );
        draw_drop_art(painter, egui::pos2(rect.center().x, rect.top() + 54.0));
        painter.text(
            egui::pos2(rect.center().x, rect.top() + 104.0),
            egui::Align2::CENTER_CENTER,
            if hovered {
                "Release to add your files"
            } else {
                "Drop files or folders here"
            },
            theme::semibold(17.0),
            theme::text(),
        );
        painter.text(
            egui::pos2(rect.center().x, rect.top() + 128.0),
            egui::Align2::CENTER_CENTER,
            "Video, audio and images — one file or a whole folder.",
            egui::FontId::proportional(13.0),
            theme::muted(),
        );
        let button_y = rect.top() + 176.0;
        if ui
            .put(
                egui::Rect::from_center_size(
                    egui::pos2(rect.center().x - 64.0, button_y),
                    egui::vec2(120.0, 36.0),
                ),
                theme::primary_button("Add files"),
            )
            .clicked()
        {
            self.choose_files();
        }
        if ui
            .put(
                egui::Rect::from_center_size(
                    egui::pos2(rect.center().x + 64.0, button_y),
                    egui::vec2(120.0, 36.0),
                ),
                theme::secondary_button("Add folder"),
            )
            .clicked()
        {
            self.choose_folder_inputs();
        }
        ui.painter().text(
            egui::pos2(rect.center().x, rect.bottom() - 22.0),
            egui::Align2::CENTER_CENTER,
            "MP4 · MOV · MKV · MP3 · WAV · JPG · PNG · HEIC · WEBP",
            theme::semibold(10.5),
            theme::faint(),
        );
        ui.advance_cursor_after_rect(rect);
    }

    fn files_ui(&mut self, ui: &mut Ui) {
        theme::card().inner_margin(16.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Your files")
                        .font(theme::semibold(14.0))
                        .color(theme::text()),
                );
                theme::badge(ui, &self.inputs.len().to_string(), Tone::Accent);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(quiet_button("Clear")).clicked() {
                        self.inputs.clear();
                        self.forget_unused_previews();
                    }
                    if ui.add(quiet_button("Add folder")).clicked() {
                        self.choose_folder_inputs();
                    }
                    if ui.add(quiet_button("Add files")).clicked() {
                        self.choose_files();
                    }
                });
            });
            ui.add_space(6.0);
            let mut remove = None;
            let rows = self.inputs.len().min(4) as f32;
            let ctx = ui.ctx().clone();
            let (inputs, previews) = (&self.inputs, &mut self.previews);
            egui::ScrollArea::vertical()
                .id_source("conversion_inputs")
                // Explicit: the page column is laid out with no fixed height,
                // so the list must not size itself from the space left over.
                .max_height(rows * (FILE_ROW_HEIGHT + 6.0))
                .min_scrolled_height(rows * (FILE_ROW_HEIGHT + 6.0))
                .show_rows(ui, FILE_ROW_HEIGHT, inputs.len(), |ui, rows| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for index in rows {
                        let preview = previews.get(&ctx, &inputs[index]);
                        if file_row(ui, &inputs[index], preview) {
                            remove = Some(index);
                        }
                    }
                });
            if let Some(index) = remove {
                self.inputs.remove(index);
                self.forget_unused_previews();
            }
            theme::hint(ui, "Drop more files or folders anywhere in this window.");
        });
    }

    /// Free thumbnails no longer shown in the file list or the queue.
    fn forget_unused_previews(&mut self) {
        let shown: std::collections::HashSet<&Path> = self
            .inputs
            .iter()
            .map(PathBuf::as_path)
            .chain(self.queue.iter().map(|entry| entry.source.as_path()))
            .collect();
        self.previews.retain(|path| shown.contains(path));
    }

    fn output_ui(&mut self, ui: &mut Ui) {
        theme::card().inner_margin(16.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Convert to")
                        .font(theme::semibold(14.0))
                        .color(theme::text()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_source("conversion_target_format")
                        .width(120.0)
                        .selected_text(
                            RichText::new(self.format.to_string().to_uppercase())
                                .font(theme::semibold(13.5))
                                .color(theme::accent()),
                        )
                        .show_ui(ui, |ui| {
                            for format in TargetFormat::all() {
                                if ui
                                    .selectable_value(
                                        &mut self.format,
                                        *format,
                                        format.to_string().to_uppercase(),
                                    )
                                    .clicked()
                                {
                                    ui.memory_mut(|memory| memory.close_popup());
                                }
                            }
                        });
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                theme::icon(ui, Icon::Folder, 17.0, theme::muted());
                let directory = PathBuf::from(&self.output_directory);
                let short_name = file_name(&directory);
                let label_width = (ui.available_width() - 84.0).max(60.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(label_width, 26.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_width(label_width);
                        ui.add(
                            egui::Label::new(
                                RichText::new(short_name).size(13.5).color(theme::text()),
                            )
                            .truncate(true),
                        )
                        .on_hover_text(&self.output_directory);
                    },
                );
                if ui.add(quiet_button("Choose…")).clicked() {
                    if let Some(directory) = rfd::FileDialog::new().pick_folder() {
                        self.output_directory = directory.to_string_lossy().into_owned();
                    }
                }
            });
            theme::hint(
                ui,
                "New files get a .converted suffix. Existing files are never overwritten.",
            );
        });
    }

    fn choose_files(&mut self) {
        let mut extensions = SUPPORTED_EXTENSIONS.to_vec();
        extensions.extend([
            "pdf", "srt", "vtt", "ass", "ssa", "sbv", "sub", "smi", "lrc", "txt", "md", "markdown",
            "html", "htm", "docx", "rtf", "odt", "epub",
        ]);
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("Supported files", &extensions)
            .pick_files()
        {
            self.add_inputs(paths);
        }
    }

    fn choose_folder_inputs(&mut self) {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            self.add_inputs(vec![folder]);
        }
    }

    fn add_inputs(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if paths.iter().all(|p| p.is_file()) {
            if let Some(kind) = paths.first().and_then(|p| workflow_input(p)) {
                if paths.iter().all(|p| {
                    workflow_input(p)
                        .is_some_and(|candidate| studio_for(candidate) == studio_for(kind))
                }) {
                    let kind = if kind == WorkflowKind::PdfSplit && paths.len() > 1 {
                        WorkflowKind::PdfMerge
                    } else {
                        kind
                    };
                    self.workflow_navigation = Some((kind, paths));
                    return;
                }
            }
        }
        let original_count = self.inputs.len();
        let mut workflow_candidates = Vec::new();
        let mut pending = paths.into_iter().rev().collect::<Vec<_>>();
        let mut rejected = 0;
        let mut visited = 0;
        let mut capped = false;
        while let Some(path) = pending.pop() {
            if self.inputs.len() >= MAX_INPUTS || visited >= 20_000 {
                capped = true;
                break;
            }
            visited += 1;
            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                rejected += 1;
                continue;
            };
            if metadata.file_type().is_symlink() {
                rejected += 1;
                continue;
            }
            if metadata.is_dir() {
                match std::fs::read_dir(&path) {
                    Ok(entries) => {
                        let mut children = entries
                            .take(20_001)
                            .filter_map(Result::ok)
                            .map(|entry| entry.path())
                            .collect::<Vec<_>>();
                        if children.len() > 20_000 {
                            children.truncate(20_000);
                            capped = true;
                        }
                        children.sort();
                        pending.extend(children.into_iter().rev());
                    }
                    Err(_) => rejected += 1,
                }
            } else if metadata.is_file() && supported_input(&path) {
                if !self.inputs.contains(&path) {
                    self.inputs.push(path);
                }
            } else {
                if metadata.is_file()
                    && workflow_input(&path).is_some()
                    && workflow_candidates.len() < MAX_INPUTS
                {
                    workflow_candidates.push(path);
                }
                rejected += 1;
            }
        }
        if original_count == 0 && self.inputs.is_empty() && !workflow_candidates.is_empty() {
            let kind = workflow_input(&workflow_candidates[0]).unwrap();
            if workflow_candidates.iter().all(|p| {
                workflow_input(p).is_some_and(|candidate| studio_for(candidate) == studio_for(kind))
            }) {
                let kind = if kind == WorkflowKind::PdfSplit && workflow_candidates.len() > 1 {
                    WorkflowKind::PdfMerge
                } else {
                    kind
                };
                self.workflow_navigation = Some((kind, workflow_candidates));
                self.notice = None;
                return;
            }
        }
        if capped {
            self.notice = Some("Folder import reached its limit. A queue can contain up to 1,000 files; choose smaller folders to add the rest.".to_string());
        } else if rejected > 0 {
            self.notice = Some(format!(
                "Skipped {rejected} unsupported, linked or unavailable items."
            ));
        } else {
            self.notice = None;
        }
    }

    fn start_queue(&mut self, ctx: egui::Context) {
        if self.is_running() || *self.processing.lock().unwrap() {
            self.notice = Some("Wait for the active task to finish first.".to_string());
            return;
        }
        if self.inputs.is_empty() || self.output_directory.trim().is_empty() {
            self.notice = Some("Choose input files and an output folder first.".to_string());
            return;
        }
        let requests = match output_requests(
            &self.inputs,
            &PathBuf::from(&self.output_directory),
            self.format,
        ) {
            Ok(requests) => requests,
            Err(error) => {
                self.notice = Some(format!("Cannot start conversion: {:#}", error));
                return;
            }
        };

        // Claim the same task gate used by existing tabs, before starting work.
        {
            let mut processing = self.processing.lock().unwrap();
            if *processing {
                self.notice = Some("Wait for the active task to finish first.".to_string());
                return;
            }
            *processing = true;
        }
        self.queue = requests
            .iter()
            .zip(&self.inputs)
            .map(|(request, source)| QueueEntry::new(request, source))
            .collect();
        self.queue_started = Some(Instant::now());
        self.queue_time = None;
        self.notice = None;
        *self.status.lock().unwrap() = format!("Converting {} files…", requests.len());
        let cancel = CancelToken::default();
        self.cancel = Some(cancel.clone());
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        let processing = Arc::clone(&self.processing);
        self.worker = Some(thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_queue(&requests, &cancel, |event| {
                    let _ = sender.send(WorkerMessage::Event(event));
                    ctx.request_repaint();
                })
            }));
            *processing.lock().unwrap() = false;
            let message = match result {
                Ok(report) => WorkerMessage::Finished(report),
                Err(_) => WorkerMessage::Panicked,
            };
            let _ = sender.send(message);
            ctx.request_repaint();
        }));
    }

    fn queue_ui(&mut self, ui: &mut Ui) {
        let running = self.is_running();
        let ctx = ui.ctx().clone();
        let mut cleared = false;
        egui::Frame::none()
            .fill(theme::sunken())
            .stroke(egui::Stroke::new(1.0_f32, theme::line()))
            .rounding(theme::RADIUS_LG)
            .inner_margin(18.0)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                ui.set_min_height(560.0);
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Queue")
                            .font(theme::semibold(15.0))
                            .color(theme::text()),
                    );
                    if !self.queue.is_empty() {
                        theme::badge(ui, &self.queue.len().to_string(), Tone::Neutral);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !running
                            && !self.queue.is_empty()
                            && ui.add(quiet_button("Clear")).clicked()
                        {
                            self.queue.clear();
                            self.queue_time = None;
                            cleared = true;
                        }
                    });
                });
                ui.add_space(4.0);
                if self.queue.is_empty() {
                    ui.add_space(140.0);
                    theme::empty_state(
                        ui,
                        Icon::Queue,
                        "Nothing converting yet",
                        "Files you convert appear here.",
                    );
                    ui.add_space(140.0);
                } else {
                    self.queue_summary_ui(ui, running);
                    if running {
                        let cancelling = self
                            .cancel
                            .as_ref()
                            .map(CancelToken::is_cancelled)
                            .unwrap_or(false);
                        let label = if cancelling {
                            "Cancelling…"
                        } else {
                            "Cancel queue"
                        };
                        if ui
                            .add_enabled(
                                !cancelling,
                                theme::danger_button(label)
                                    .min_size(egui::vec2(ui.available_width(), 32.0)),
                            )
                            .clicked()
                        {
                            if let Some(cancel) = &self.cancel {
                                cancel.cancel();
                            }
                            *self.status.lock().unwrap() =
                                "Cancelling conversion queue…".to_string();
                        }
                        ui.add_space(6.0);
                    }
                    let (queue, previews) = (&self.queue, &mut self.previews);
                    egui::ScrollArea::vertical()
                        .id_source("conversion_queue_cards")
                        .max_height(480.0)
                        .min_scrolled_height(480.0)
                        .show(ui, |ui| {
                            for (index, entry) in queue.iter().enumerate() {
                                // Only cards on screen ask for a thumbnail, so
                                // a long queue does not compete with its own
                                // conversions.
                                let on_screen = ui.is_rect_visible(egui::Rect::from_min_size(
                                    ui.cursor().min,
                                    egui::vec2(ui.available_width(), 160.0),
                                ));
                                ui.push_id(index, |ui| {
                                    let preview = if on_screen {
                                        previews.get(&ctx, &entry.source)
                                    } else {
                                        previews.peek(&entry.source)
                                    };
                                    queue_card(ui, entry, preview);
                                });
                                ui.add_space(6.0);
                            }
                        });
                }
                ui.add_space(8.0);
                theme::icon_label(
                    ui,
                    Icon::Shield,
                    theme::success(),
                    "Verified before marked ready",
                );
            });
        if cleared {
            self.forget_unused_previews();
        }
    }

    /// Progress, time left (or time taken) and the overall size change.
    fn queue_summary_ui(&self, ui: &mut Ui, running: bool) {
        let finished = self
            .queue
            .iter()
            .filter(|entry| is_finished(entry.state))
            .count();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{finished} of {} done", self.queue.len()))
                    .size(12.0)
                    .color(theme::muted()),
            );
            let timing = if running {
                self.time_left().map(time_left_label)
            } else {
                self.queue_time
                    .map(|took| format!("Took {}", elapsed_label(took)))
            };
            if let Some(timing) = timing {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(RichText::new(timing).size(12.0).color(theme::muted()));
                    theme::icon(ui, Icon::Clock, 12.0, theme::faint());
                });
            }
        });
        ui.add(
            egui::ProgressBar::new(self.done_fraction())
                .desired_height(4.0)
                .fill(if running {
                    theme::accent()
                } else {
                    theme::success()
                }),
        );
        let (before, after) = self
            .queue
            .iter()
            .filter_map(|entry| entry.sizes)
            .fold((0, 0), |(a, b), (before, after)| (a + before, b + after));
        if !running && before > 0 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    RichText::new(format!("{} → {}", size_label(before), size_label(after)))
                        .size(12.0)
                        .color(theme::text_2()),
                );
                if let Some(change) = size_change(before, after) {
                    ui.label(
                        RichText::new(change)
                            .font(theme::semibold(12.0))
                            .color(size_change_color(before, after)),
                    );
                }
            });
        }
        ui.add_space(6.0);
    }
}

/// One job: preview, formats, state and, once verified, its outputs.
fn queue_card(ui: &mut Ui, entry: &QueueEntry, preview: &Preview) {
    theme::card()
        .inner_margin(12.0)
        .rounding(theme::RADIUS + 2.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (thumb, _) =
                    ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                paint_thumbnail(ui, thumb, &entry.source, preview, 8.0);
                let width = ui.available_width().max(40.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(width, 34.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.set_width(width);
                        ui.add(
                            egui::Label::new(
                                RichText::new(file_name(&entry.input))
                                    .font(theme::semibold(12.5))
                                    .color(theme::text()),
                            )
                            .truncate(true),
                        )
                        .on_hover_text(entry.input.display().to_string());
                        ui.label(
                            RichText::new(format!(
                                "{} → {}",
                                extension_label(&entry.input),
                                extension_label(&entry.output)
                            ))
                            .size(11.0)
                            .color(theme::muted()),
                        );
                    },
                );
            });
            ui.add_space(2.0);
            let active = matches!(entry.state, JobState::Running | JobState::Validating);
            let tone = match entry.state {
                JobState::Completed => Tone::Success,
                JobState::Failed => Tone::Danger,
                JobState::Running | JobState::Validating => Tone::Accent,
                _ => Tone::Neutral,
            };
            let state = if active {
                format!(
                    "{} · {:.0}%",
                    state_label(&entry.state),
                    entry.progress * 100.0
                )
            } else {
                state_label(&entry.state).to_string()
            };
            ui.horizontal(|ui| {
                theme::badge(ui, &state, tone);
                if let Some((before, after)) = entry.sizes {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(
                        RichText::new(format!("{} → {}", size_label(before), size_label(after)))
                            .size(11.0)
                            .color(theme::muted()),
                    )
                    .on_hover_text("Size before and after");
                    if let Some(change) = size_change(before, after) {
                        ui.label(
                            RichText::new(change)
                                .font(theme::semibold(11.0))
                                .color(size_change_color(before, after)),
                        );
                    }
                }
            });
            if active {
                ui.add(
                    egui::ProgressBar::new(entry.progress)
                        .desired_height(4.0)
                        .fill(theme::accent())
                        .animate(true),
                );
            }
            if matches!(entry.state, JobState::Failed) && !entry.message.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(shorten(&entry.message, 120))
                            .size(11.5)
                            .color(theme::danger()),
                    )
                    .wrap(true),
                )
                .on_hover_text(&entry.message);
            }
            if matches!(entry.state, JobState::Completed) {
                ui.add(
                    egui::Label::new(
                        RichText::new(file_name(&entry.output))
                            .size(11.5)
                            .color(theme::muted()),
                    )
                    .truncate(true),
                )
                .on_hover_text(format!("Verified output: {}", entry.output.display()));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ui.add(quiet_button(os::reveal_label())).clicked() {
                        if let Err(error) = os::reveal(&entry.output) {
                            toast::error(ui.ctx(), format!("Could not open the folder: {error}"));
                        }
                    }
                    if ui
                        .add(theme::IconButton::new(Icon::External))
                        .on_hover_text("Open with the default app")
                        .clicked()
                    {
                        if let Err(error) = os::open(&entry.output) {
                            toast::error(ui.ctx(), format!("Could not open the file: {error}"));
                        }
                    }
                    if ui
                        .add(theme::IconButton::new(Icon::Copy))
                        .on_hover_text("Copy the file path")
                        .clicked()
                    {
                        ui.output_mut(|output| {
                            output.copied_text = entry.output.display().to_string()
                        });
                        toast::success(ui.ctx(), "Path copied");
                    }
                });
            }
        });
}

/// Green when the output is smaller, muted when it grew.
fn size_change_color(before: u64, after: u64) -> Color32 {
    if after < before {
        theme::success()
    } else {
        theme::muted()
    }
}

impl Drop for ConvertTab {
    fn drop(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.cancel();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl QueueEntry {
    fn new(request: &ConversionRequest, source: &Path) -> Self {
        Self {
            input: request.input.clone(),
            source: source.to_path_buf(),
            output: request.output.clone(),
            state: JobState::Queued,
            progress: 0.0,
            message: "Waiting".to_string(),
            sizes: None,
        }
    }
}

fn is_finished(state: JobState) -> bool {
    matches!(
        state,
        JobState::Completed | JobState::Failed | JobState::Cancelled
    )
}

/// Toast tone and text for a finished queue. `single` names the input when
/// exactly one file was converted.
fn queue_summary(
    completed: usize,
    cancelled: usize,
    failed: usize,
    single: Option<&str>,
    format: &str,
) -> (toast::Kind, String) {
    let files = |count: usize| {
        if count == 1 {
            "1 file".to_string()
        } else {
            format!("{count} files")
        }
    };
    if completed == 0 {
        return if failed > 0 {
            (
                toast::Kind::Error,
                format!(
                    "{} could not be converted. The queue has details.",
                    files(failed)
                ),
            )
        } else {
            (toast::Kind::Info, "Conversion cancelled".to_string())
        };
    }
    let converted = match (completed, single) {
        (1, Some(name)) => format!("Converted {name} to {format}"),
        _ => format!("Converted {} to {format}", files(completed)),
    };
    if failed == 0 && cancelled == 0 {
        return (toast::Kind::Success, converted);
    }
    let mut parts = vec![converted];
    if failed > 0 {
        parts.push(format!("{failed} failed"));
    }
    if cancelled > 0 {
        parts.push(format!("{cancelled} cancelled"));
    }
    (toast::Kind::Warning, parts.join(" · "))
}

/// Remaining time from elapsed time and the share of work done. Needs a few
/// seconds and some progress first, so early guesses do not jump around.
fn estimate_remaining(elapsed: Duration, done: f32) -> Option<Duration> {
    if elapsed < Duration::from_secs(2) || !(0.02..1.0).contains(&done) {
        return None;
    }
    let total = elapsed.as_secs_f64() / done as f64;
    Some(Duration::from_secs_f64(
        (total - elapsed.as_secs_f64()).max(0.0),
    ))
}

/// `A few seconds left`, `About 40 s left`, `About 3 min left`.
fn time_left_label(remaining: Duration) -> String {
    let seconds = remaining.as_secs_f64();
    if seconds < 10.0 {
        "A few seconds left".to_string()
    } else if seconds < 60.0 {
        format!("About {} s left", ((seconds / 5.0).round() * 5.0) as u64)
    } else if seconds < 3600.0 {
        format!(
            "About {} min left",
            (seconds / 60.0).round().max(1.0) as u64
        )
    } else {
        let minutes = (seconds / 60.0).round() as u64;
        format!("About {} h {} min left", minutes / 60, minutes % 60)
    }
}

/// `12 s`, `3 min 5 s`, `1 h 2 min`.
fn elapsed_label(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs_f64().round() as u64;
    match seconds {
        0..=59 => format!("{} s", seconds.max(1)),
        60..=3599 if seconds.is_multiple_of(60) => format!("{} min", seconds / 60),
        60..=3599 => format!("{} min {} s", seconds / 60, seconds % 60),
        _ => format!("{} h {} min", seconds / 3600, seconds / 60 % 60),
    }
}

fn file_size(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|metadata| metadata.len())
}

/// Decimal units, as Finder and Explorer show file sizes.
fn size_label(bytes: u64) -> String {
    let value = bytes as f64;
    if value >= 1_000_000_000.0 {
        format!("{:.1} GB", value / 1_000_000_000.0)
    } else if value >= 1_000_000.0 {
        format!("{:.1} MB", value / 1_000_000.0)
    } else if value >= 1_000.0 {
        format!("{:.1} KB", value / 1_000.0)
    } else {
        format!("{bytes} B")
    }
}

/// Percentage change from `before` to `after`, e.g. `−45%` or `+12%`.
fn size_change(before: u64, after: u64) -> Option<String> {
    if before == 0 {
        return None;
    }
    let change = (after as f64 - before as f64) / before as f64 * 100.0;
    Some(match change.round() as i64 {
        0 => "±0%".to_string(),
        n if n < 0 => format!("\u{2212}{}%", -n),
        n => format!("+{n}%"),
    })
}

fn state_label(state: &JobState) -> &'static str {
    match state {
        JobState::Queued => "Queued",
        JobState::Running => "Converting",
        JobState::Validating => "Validating output",
        JobState::Completed => "Verified",
        JobState::Failed => "Failed",
        JobState::Cancelled => "Cancelled",
    }
}

const SUPPORTED_EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "mov", "webm", "avi", "flv", "wmv", "ts", "m4v", "mpeg", "mpg", "vob", "ogv",
    "mp3", "m4a", "aac", "wav", "flac", "ogg", "aif", "aiff", "png", "jpg", "jpeg", "webp", "tif",
    "tiff", "gif", "bmp", "heic", "heif",
];

fn supported_input(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            SUPPORTED_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
}

fn workflow_input(path: &Path) -> Option<WorkflowKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "pdf" => WorkflowKind::PdfSplit,
        "srt" | "vtt" | "ass" | "ssa" | "sbv" | "sub" | "smi" | "lrc" => {
            WorkflowKind::SubtitleConvert
        }
        "txt" | "md" | "markdown" | "html" | "htm" | "docx" | "rtf" | "odt" | "epub" => {
            WorkflowKind::DocumentConvert
        }
        _ => return None,
    })
}

fn quiet_button(text: &str) -> egui::Button<'static> {
    theme::small_button(text)
}

/// Selectable shortcut card on the Convert page.
fn quick_card(
    ui: &mut Ui,
    icon: Icon,
    hue: Color32,
    title: &str,
    detail: &str,
    selected: bool,
) -> bool {
    let id = ui.next_auto_id();
    let hovered = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(id))
        .unwrap_or(false);
    let (fill, stroke) = if selected {
        (
            theme::surface(),
            egui::Stroke::new(1.5_f32, theme::accent()),
        )
    } else if hovered {
        (
            theme::sunken(),
            egui::Stroke::new(1.0_f32, theme::line_strong()),
        )
    } else {
        (theme::surface(), egui::Stroke::new(1.0_f32, theme::line()))
    };
    let response = egui::Frame::none()
        .fill(fill)
        .stroke(stroke)
        .rounding(theme::RADIUS + 2.0)
        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                theme::icon_tile(ui, icon, hue, 34.0);
                let width = (ui.available_width() - 26.0).max(40.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(width, 34.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.set_width(width);
                        ui.add(
                            egui::Label::new(
                                RichText::new(title)
                                    .font(theme::semibold(13.5))
                                    .color(theme::text()),
                            )
                            .truncate(true),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(detail).size(12.0).color(theme::muted()),
                            )
                            .truncate(true),
                        );
                    },
                );
                if selected {
                    theme::icon(ui, Icon::Check, 14.0, theme::accent());
                }
            });
        })
        .response
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.ctx()
        .data_mut(|data| data.insert_temp(id, response.hovered()));
    response.clicked()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn extension_label(path: &Path) -> String {
    path.extension()
        .map(|extension| extension.to_string_lossy().to_uppercase())
        .unwrap_or_else(|| "FILE".to_string())
}

fn human_size(path: &Path) -> String {
    file_size(path)
        .map(size_label)
        .unwrap_or_else(|| "Unavailable".to_string())
}

fn file_kind(path: &Path) -> (Icon, Color32) {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if [
        "png", "jpg", "jpeg", "webp", "tif", "tiff", "gif", "bmp", "heic", "heif",
    ]
    .contains(&extension.as_str())
    {
        (Icon::Image, theme::hue_image())
    } else if ["mp3", "m4a", "aac", "wav", "flac", "ogg", "aif", "aiff"]
        .contains(&extension.as_str())
    {
        (Icon::Audio, theme::hue_audio())
    } else {
        (Icon::Video, theme::hue_video())
    }
}

/// Height of one row in the selected-files list (`show_rows` relies on it).
const FILE_ROW_HEIGHT: f32 = 52.0;

/// One selected input: thumbnail, name, media facts and a remove button.
/// Returns true when the row asks to be removed.
fn file_row(ui: &mut Ui, path: &Path, preview: &Preview) -> bool {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, FILE_ROW_HEIGHT), egui::Sense::hover());
    ui.painter().rect_filled(
        rect,
        theme::RADIUS,
        if response.hovered() {
            theme::hover()
        } else {
            theme::sunken()
        },
    );
    let thumb = egui::Rect::from_min_size(
        rect.min + egui::vec2(10.0, (FILE_ROW_HEIGHT - 32.0) / 2.0),
        egui::vec2(44.0, 32.0),
    );
    paint_thumbnail(ui, thumb, path, preview, 6.0);
    let text = egui::Rect::from_min_max(
        egui::pos2(thumb.right() + 12.0, rect.top() + 8.0),
        egui::pos2(rect.right() - 46.0, rect.bottom() - 6.0),
    );
    // Child layouts place widgets inside the row without moving the list's
    // cursor (`ui.put` would), and get per-file ids.
    let mut labels =
        ui.child_ui_with_id_source(text, egui::Layout::top_down(egui::Align::Min), (path, 0));
    labels.spacing_mut().item_spacing.y = 1.0;
    labels
        .add(
            egui::Label::new(
                RichText::new(file_name(path))
                    .font(theme::semibold(13.0))
                    .color(theme::text()),
            )
            .truncate(true),
        )
        .on_hover_text(path.display().to_string());
    let mut facts = vec![extension_label(path)];
    facts.extend(preview.summary().and_then(preview::summary_label));
    facts.push(human_size(path));
    labels.add(
        egui::Label::new(
            RichText::new(facts.join(" · "))
                .size(11.5)
                .color(theme::muted()),
        )
        .truncate(true),
    );
    let button = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 24.0, rect.center().y),
        egui::vec2(28.0, 28.0),
    );
    ui.child_ui_with_id_source(button, egui::Layout::top_down(egui::Align::Min), (path, 1))
        .add(theme::IconButton::new(Icon::Close))
        .on_hover_text("Remove from the list")
        .clicked()
}

/// A file's thumbnail, centre-cropped to `rect`, or its type icon on a tinted
/// tile while the preview loads or when there is none.
fn paint_thumbnail(ui: &Ui, rect: egui::Rect, path: &Path, preview: &Preview, rounding: f32) {
    if let Some(texture) = preview.thumbnail() {
        let [width, height] = texture.size().map(|side| side.max(1) as f32);
        // Thumbnails are made for 44×32; crop the sides for other shapes.
        let visible = (rect.aspect_ratio() * height / width).min(1.0);
        let uv = egui::Rect::from_min_max(
            egui::pos2((1.0 - visible) / 2.0, 0.0),
            egui::pos2((1.0 + visible) / 2.0, 1.0),
        );
        egui::Image::from_texture(texture)
            .uv(uv)
            .rounding(rounding)
            .paint_at(ui, rect);
        ui.painter().rect_stroke(
            rect,
            rounding,
            egui::Stroke::new(1.0_f32, theme::line().gamma_multiply(0.8)),
        );
    } else {
        let (icon, hue) = file_kind(path);
        ui.painter().rect_filled(rect, rounding, theme::wash(hue));
        let glyph = (rect.height() * 0.5).min(16.0);
        theme::paint_icon(
            ui.painter(),
            egui::Rect::from_center_size(rect.center(), egui::vec2(glyph, glyph)),
            icon,
            hue,
        );
    }
}

fn shorten(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max_chars).collect::<String>())
    }
}

fn draw_drop_art(painter: &egui::Painter, center: egui::Pos2) {
    for (offset, lift, kind, color) in [
        (-46.0, 6.0, Icon::Video, theme::hue_video()),
        (0.0, 0.0, Icon::Image, theme::hue_image()),
        (46.0, 6.0, Icon::Audio, theme::hue_audio()),
    ] {
        let tile =
            egui::Rect::from_center_size(center + egui::vec2(offset, lift), egui::vec2(40.0, 40.0));
        theme::paint_shadow(painter, tile, 11.0);
        painter.rect(
            tile,
            11.0,
            theme::surface(),
            egui::Stroke::new(1.0_f32, theme::line()),
        );
        theme::paint_icon(painter, tile.shrink(11.0), kind, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ImportDirectory(PathBuf);

    impl ImportDirectory {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "video-toolkit-import-{}-{nonce}-{sequence}",
                std::process::id()
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn file(&self, relative: &str) -> PathBuf {
            let path = self.0.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"import fixture; conversion is not started").unwrap();
            path
        }
    }

    impl Drop for ImportDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tab() -> ConvertTab {
        ConvertTab::new(
            Arc::new(Mutex::new("Ready".to_string())),
            Arc::new(Mutex::new(false)),
        )
    }

    #[test]
    fn existing_tool_prevents_conversion_start() {
        let mut tab = tab();
        *tab.processing.lock().unwrap() = true;
        tab.start_queue(egui::Context::default());
        assert!(!tab.is_running());
        assert!(*tab.processing.lock().unwrap());
        assert!(tab.queue.is_empty());
        assert!(tab.notice.as_ref().unwrap().contains("active task"));
    }

    #[test]
    fn invalid_form_does_not_claim_task_gate() {
        let mut tab = tab();
        tab.start_queue(egui::Context::default());
        assert!(!tab.is_running());
        assert!(!*tab.processing.lock().unwrap());
        assert!(tab.queue.is_empty());
        assert!(tab.notice.as_ref().unwrap().contains("input files"));
    }

    #[test]
    fn dropping_tab_requests_worker_cancellation() {
        let mut tab = tab();
        let cancel = CancelToken::default();
        tab.cancel = Some(cancel.clone());
        drop(tab);
        assert!(cancel.is_cancelled());
    }

    #[test]
    fn unexpected_worker_exit_marks_pending_jobs_failed_and_releases_gate() {
        let mut tab = tab();
        let (sender, receiver) = mpsc::channel();
        tab.receiver = Some(receiver);
        tab.queue = vec![QueueEntry {
            input: PathBuf::from("input.mp4"),
            source: PathBuf::from("input.mp4"),
            output: PathBuf::from("output.mp4"),
            state: JobState::Running,
            progress: 0.5,
            message: String::new(),
            sizes: None,
        }];
        *tab.processing.lock().unwrap() = true;
        drop(sender);
        tab.poll(&egui::Context::default());
        assert!(!tab.is_running());
        assert!(!*tab.processing.lock().unwrap());
        assert!(matches!(tab.queue[0].state, JobState::Failed));
        assert!(tab.queue[0].message.contains("unexpectedly"));
    }

    #[test]
    fn finished_queues_are_summarised_by_outcome() {
        let (kind, text) = queue_summary(3, 0, 0, None, "MP4");
        assert_eq!(
            (kind, text.as_str()),
            (toast::Kind::Success, "Converted 3 files to MP4")
        );
        let (_, text) = queue_summary(1, 0, 0, Some("clip.mov"), "MP3");
        assert_eq!(text, "Converted clip.mov to MP3");
        let (kind, text) = queue_summary(2, 1, 1, None, "MP4");
        assert_eq!(kind, toast::Kind::Warning);
        assert_eq!(text, "Converted 2 files to MP4 · 1 failed · 1 cancelled");
        let (kind, text) = queue_summary(0, 0, 2, None, "MP4");
        assert_eq!(kind, toast::Kind::Error);
        assert!(text.starts_with("2 files could not be converted"));
        assert_eq!(queue_summary(0, 3, 0, None, "MP4").0, toast::Kind::Info);
    }

    #[test]
    fn time_left_waits_for_signal_then_extrapolates() {
        let secs = Duration::from_secs;
        assert_eq!(estimate_remaining(secs(1), 0.5), None, "too early");
        assert_eq!(estimate_remaining(secs(30), 0.01), None, "too little done");
        assert_eq!(estimate_remaining(secs(30), 1.0), None, "already done");
        assert_eq!(estimate_remaining(secs(10), 0.25), Some(secs(30)));
        assert_eq!(time_left_label(secs(4)), "A few seconds left");
        assert_eq!(time_left_label(secs(43)), "About 45 s left");
        assert_eq!(time_left_label(secs(170)), "About 3 min left");
        assert_eq!(
            time_left_label(secs(3 * 3600 + 900)),
            "About 3 h 15 min left"
        );
        assert_eq!(elapsed_label(Duration::from_millis(300)), "1 s");
        assert_eq!(elapsed_label(secs(185)), "3 min 5 s");
        assert_eq!(elapsed_label(secs(120)), "2 min");
        assert_eq!(elapsed_label(secs(3720)), "1 h 2 min");
    }

    #[test]
    fn sizes_use_decimal_units_and_signed_change() {
        assert_eq!(size_label(999), "999 B");
        assert_eq!(size_label(2_250_000), "2.2 MB");
        assert_eq!(size_label(3_100_000_000), "3.1 GB");
        assert_eq!(size_change(1_000, 550).unwrap(), "\u{2212}45%");
        assert_eq!(size_change(1_000, 1_120).unwrap(), "+12%");
        assert_eq!(size_change(1_000, 1_001).unwrap(), "±0%");
        assert_eq!(size_change(0, 10), None);
    }

    #[test]
    fn progress_counts_the_running_job_partially() {
        let mut tab = tab();
        let entry = |state, progress| QueueEntry {
            input: PathBuf::from("in.mp4"),
            source: PathBuf::from("in.mp4"),
            output: PathBuf::from("out.mp4"),
            state,
            progress,
            message: String::new(),
            sizes: None,
        };
        tab.queue = vec![
            entry(JobState::Completed, 1.0),
            entry(JobState::Running, 0.5),
            entry(JobState::Queued, 0.0),
            entry(JobState::Failed, 0.2),
        ];
        assert!((tab.done_fraction() - 2.5 / 4.0).abs() < 1e-6);
        assert_eq!(tab.progress(), None, "no progress without a running worker");
    }

    #[test]
    fn folder_import_descends_into_nested_folders_and_skips_unsupported_files() {
        let directory = ImportDirectory::new();
        let video = directory.file("clip.MP4");
        let image = directory.file("nested/图片 source.HEIC");
        let audio = directory.file("nested/deeper/sound.mp3");
        directory.file("notes.txt");
        directory.file("nested/deeper/document.pdf");
        let mut tab = tab();

        tab.add_inputs(vec![directory.0.clone()]);

        let imported: std::collections::HashSet<_> = tab.inputs.iter().cloned().collect();
        assert_eq!(
            imported,
            std::collections::HashSet::from([video, image, audio])
        );
        assert_eq!(tab.inputs.len(), 3);
        assert!(tab.notice.as_ref().unwrap().contains("Skipped 2"));
        assert!(!tab.is_running());
        assert!(!*tab.processing.lock().unwrap());
    }

    #[test]
    fn reimporting_a_folder_and_its_selected_files_does_not_duplicate_inputs() {
        let directory = ImportDirectory::new();
        let first = directory.file("first.png");
        let second = directory.file("nested/second.webp");
        let mut tab = tab();
        tab.add_inputs(vec![first.clone(), directory.0.clone(), second.clone()]);
        assert_eq!(tab.inputs.len(), 2);

        tab.add_inputs(vec![directory.0.clone(), first.clone(), second.clone()]);

        assert_eq!(tab.inputs.len(), 2);
        assert!(tab.inputs.contains(&first));
        assert!(tab.inputs.contains(&second));
        assert!(tab.notice.is_none());
    }

    #[test]
    fn an_existing_full_selection_rejects_more_imports_without_changing_it() {
        let directory = ImportDirectory::new();
        let additional = directory.file("one more.png");
        let mut tab = tab();
        tab.inputs = (0..MAX_INPUTS)
            .map(|index| PathBuf::from(format!("already-selected-{index}.png")))
            .collect();
        let original = tab.inputs.clone();

        tab.add_inputs(vec![additional.clone()]);

        assert_eq!(tab.inputs, original);
        assert!(!tab.inputs.contains(&additional));
        assert!(tab.notice.as_ref().unwrap().contains("1,000 files"));
        assert!(!tab.is_running());
    }

    #[cfg(unix)]
    #[test]
    fn folder_import_skips_linked_files_linked_directories_and_recursive_links() {
        let directory = ImportDirectory::new();
        let outside = ImportDirectory::new();
        let local = directory.file("local.png");
        let external = outside.file("outside.png");
        std::os::unix::fs::symlink(&external, directory.0.join("linked.png")).unwrap();
        std::os::unix::fs::symlink(&outside.0, directory.0.join("linked folder")).unwrap();
        std::os::unix::fs::symlink(&directory.0, directory.0.join("recursive folder")).unwrap();
        let mut tab = tab();

        tab.add_inputs(vec![directory.0.clone()]);

        assert_eq!(tab.inputs, vec![local]);
        assert!(tab.notice.as_ref().unwrap().contains("Skipped 3"));
        assert_eq!(
            std::fs::read(&external).unwrap(),
            b"import fixture; conversion is not started"
        );
        assert!(!tab.is_running());
    }
}
