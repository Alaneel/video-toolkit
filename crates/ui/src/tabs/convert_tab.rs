use crate::preview::{self, Preview, Previews};
use crate::tabs::workflow_tab::studio_for;
use crate::theme::{self, Icon};
use crate::{os, toast};
use eframe::egui::{self, Color32, RichText, Ui};
use file_conversion::{
    output_requests, run_queue, CancelToken, ConversionRequest, JobState, QueueEvent, QueueReport,
    TargetFormat,
};
use file_workflows::WorkflowKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const MAX_INPUTS: usize = 1_000;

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
    workflow_navigation: Option<(WorkflowKind, Vec<PathBuf>)>,
    queue: Vec<QueueEntry>,
    receiver: Option<Receiver<WorkerMessage>>,
    worker: Option<thread::JoinHandle<()>>,
    cancel: Option<CancelToken>,
    notice: Option<String>,
    /// Total size of `inputs`, cached until the list changes.
    input_bytes: Option<u64>,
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
            workflow_navigation: None,
            queue: Vec::new(),
            receiver: None,
            worker: None,
            cancel: None,
            notice: None,
            input_bytes: None,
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
    /// PDFs, subtitles and documents are routed to their studio in Tools.
    pub fn add_paths(&mut self, paths: Vec<PathBuf>) {
        self.add_inputs(paths);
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
        let editable = !self.is_running() && !*self.processing.lock().unwrap();
        if editable {
            let dropped = ui.ctx().input(|input| input.raw.dropped_files.clone());
            self.add_inputs(dropped.into_iter().filter_map(|file| file.path).collect());
        }
        let full = ui.max_rect();
        if self.inputs.is_empty() && self.queue.is_empty() {
            egui::ScrollArea::vertical()
                .id_source("conversion_start")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    page_frame().show(ui, |ui| self.start_page(ui, editable, full.height()));
                });
            return;
        }
        if full.width() >= 820.0 {
            // Files on the left, an inspector pinned to the right edge: the
            // format, destination and Convert button never scroll away.
            let split = full.right() - theme::INSPECTOR_WIDTH;
            let list = egui::Rect::from_min_max(full.min, egui::pos2(split, full.bottom()));
            let side = egui::Rect::from_min_max(egui::pos2(split, full.top()), full.max);
            theme::paint_inspector(ui.painter(), side);
            let mut list_ui = ui.child_ui(list, egui::Layout::top_down(egui::Align::Min));
            page_frame().show(&mut list_ui, |ui| {
                self.list_header(ui, editable);
                let height = ui.available_height().max(FILE_ROW_HEIGHT * 2.0);
                self.file_table(ui, editable, height);
            });
            let mut side_ui = ui.child_ui(side, egui::Layout::top_down(egui::Align::Min));
            self.inspector_column(&mut side_ui, editable);
        } else {
            egui::ScrollArea::vertical()
                .id_source("conversion_narrow")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    page_frame().show(ui, |ui| {
                        self.list_header(ui, editable);
                        let rows = self.inputs.len().clamp(2, 5) as f32;
                        self.file_table(ui, editable, rows * FILE_ROW_HEIGHT + 28.0);
                        ui.add_space(16.0);
                        theme::well().inner_margin(18.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            self.inspector_body(ui, editable);
                            ui.add_space(12.0);
                            self.inspector_footer(ui, editable);
                        });
                    });
                });
        }
    }

    /// The empty page: a large drop stage, then recipes for common jobs.
    fn start_page(&mut self, ui: &mut Ui, editable: bool, panel_height: f32) {
        let mut open_link = false;
        theme::page_header_with(
            ui,
            None,
            "Convert",
            "Video, audio and images in the format you need. Nothing leaves this device.",
            |ui| {
                if ui
                    .add_enabled(
                        editable,
                        theme::secondary_button("From a link").min_size(egui::vec2(0.0, 32.0)),
                    )
                    .on_hover_text("Download a file or video from a link you provide")
                    .clicked()
                {
                    open_link = true;
                }
            },
        );
        if open_link {
            self.workflow_navigation = Some((WorkflowKind::Download, Vec::new()));
        }
        self.notice_ui(ui);
        let stage = (panel_height - 360.0).clamp(260.0, 380.0);
        ui.add_enabled_ui(editable, |ui| self.drop_stage(ui, stage));
        if !editable {
            ui.add_space(8.0);
            theme::hint(
                ui,
                "Another tool is working. You can add files when it finishes.",
            );
        }
        ui.add_space(28.0);
        theme::overline(ui, "Start with a recipe");
        ui.add_space(2.0);
        let recipes = recipes();
        let columns = if ui.available_width() > 760.0 { 3 } else { 2 };
        let mut picked = None;
        ui.add_enabled_ui(editable, |ui| {
            for (row_index, row) in recipes.chunks(columns).enumerate() {
                ui.columns(columns, |cols| {
                    for (index, (col, recipe)) in cols.iter_mut().zip(row).enumerate() {
                        if recipe_tile(col, recipe) {
                            picked = Some(row_index * columns + index);
                        }
                    }
                });
                ui.add_space(2.0);
            }
        });
        match picked.map(|index| recipes[index].action) {
            Some(RecipeAction::Format(format)) => {
                self.format = format;
                self.choose_files();
            }
            Some(RecipeAction::Tool(kind)) => {
                self.workflow_navigation = Some((kind, Vec::new()));
            }
            None => {}
        }
    }

    fn drop_stage(&mut self, ui: &mut Ui, height: f32) {
        let hovered = ui.ctx().input(|input| !input.raw.hovered_files.is_empty());
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height),
            egui::Sense::hover(),
        );
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            theme::RADIUS_LG + 4.0,
            if hovered {
                theme::accent_soft()
            } else {
                theme::sunken()
            },
        );
        theme::dashed_rect(
            painter,
            rect.shrink(0.5),
            theme::RADIUS_LG + 4.0,
            egui::Stroke::new(
                1.2_f32,
                if hovered {
                    theme::accent()
                } else {
                    theme::line_strong()
                },
            ),
        );
        let center = rect.center() - egui::vec2(0.0, 18.0);
        draw_drop_art(painter, center - egui::vec2(0.0, 62.0));
        painter.text(
            center - egui::vec2(0.0, 6.0),
            egui::Align2::CENTER_CENTER,
            if hovered {
                "Release to add your files"
            } else {
                "Drop files or folders to convert"
            },
            theme::semibold(19.0),
            theme::text(),
        );
        painter.text(
            center + egui::vec2(0.0, 20.0),
            egui::Align2::CENTER_CENTER,
            "One file or a whole folder. Subfolders are included.",
            egui::FontId::proportional(13.0),
            theme::muted(),
        );
        let buttons_y = center.y + 64.0;
        if ui
            .put(
                egui::Rect::from_center_size(
                    egui::pos2(center.x - 64.0, buttons_y),
                    egui::vec2(120.0, 36.0),
                ),
                theme::primary_button("Choose files"),
            )
            .on_hover_text(format!("Choose files  {}", theme::shortcut_label("O")))
            .clicked()
        {
            self.choose_files();
        }
        if ui
            .put(
                egui::Rect::from_center_size(
                    egui::pos2(center.x + 64.0, buttons_y),
                    egui::vec2(120.0, 36.0),
                ),
                theme::secondary_button("Add a folder"),
            )
            .clicked()
        {
            self.choose_folder_inputs();
        }
        ui.painter().text(
            egui::pos2(rect.center().x, rect.bottom() - 24.0),
            egui::Align2::CENTER_CENTER,
            "MP4 · MOV · MKV · WEBM · MP3 · WAV · FLAC · JPG · PNG · HEIC · WEBP",
            theme::semibold(10.5),
            theme::faint(),
        );
        ui.advance_cursor_after_rect(rect);
    }

    fn notice_ui(&self, ui: &mut Ui) {
        if let Some(notice) = &self.notice {
            egui::Frame::none()
                .fill(theme::warning_soft())
                .rounding(theme::RADIUS)
                .inner_margin(egui::Margin::symmetric(12.0, 9.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        theme::icon(ui, Icon::Info, 14.0, theme::warning());
                        ui.add(
                            egui::Label::new(
                                RichText::new(notice).size(12.5).color(theme::text_2()),
                            )
                            .wrap(true),
                        );
                    });
                });
            ui.add_space(12.0);
        }
    }

    /// Title, file count and total size, and the list's own actions.
    fn list_header(&mut self, ui: &mut Ui, editable: bool) {
        let bytes = self.input_bytes();
        let count = self.inputs.len();
        let summary = if count == 0 {
            "Your converted files stay listed here until you start over.".to_string()
        } else {
            format!(
                "{} · {} · Drop more anywhere in this window.",
                files_label(count),
                size_label(bytes)
            )
        };
        let (mut add, mut folder, mut clear) = (false, false, false);
        theme::page_header_with(ui, None, "Convert", &summary, |ui| {
            add = ui
                .add_enabled(
                    editable,
                    theme::secondary_button("Add files").min_size(egui::vec2(0.0, 32.0)),
                )
                .on_hover_text(format!("Add files  {}", theme::shortcut_label("O")))
                .clicked();
            folder = ui
                .add_enabled(
                    editable,
                    theme::secondary_button("Add folder").min_size(egui::vec2(0.0, 32.0)),
                )
                .clicked();
            clear = ui
                .add_enabled(
                    editable && count > 0,
                    theme::ghost_button("Clear").min_size(egui::vec2(0.0, 32.0)),
                )
                .on_hover_text("Remove every file from the list")
                .clicked();
        });
        if add {
            self.choose_files();
        }
        if folder {
            self.choose_folder_inputs();
        }
        if clear {
            self.inputs.clear();
            self.inputs_changed();
        }
        self.notice_ui(ui);
    }

    /// Every selected file, one row each. A row is also the file's place in
    /// the queue: its progress, verified result or error replace the
    /// separate queue column earlier versions had.
    fn file_table(&mut self, ui: &mut Ui, editable: bool, height: f32) {
        let width = ui.available_width();
        let (header, _) = ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::hover());
        let painter = ui.painter();
        for (x, align, text) in [
            (header.left() + 8.0, egui::Align2::LEFT_CENTER, "File"),
            (header.right() - 8.0, egui::Align2::RIGHT_CENTER, "Result"),
        ] {
            painter.text(
                egui::pos2(x, header.center().y),
                align,
                text,
                theme::semibold(11.5),
                theme::faint(),
            );
        }
        painter.line_segment(
            [header.left_bottom(), header.right_bottom()],
            egui::Stroke::new(1.0_f32, theme::line()),
        );
        let by_source: std::collections::HashMap<&Path, &QueueEntry> = self
            .queue
            .iter()
            .map(|entry| (entry.source.as_path(), entry))
            .collect();
        let mut remove = None;
        let ctx = ui.ctx().clone();
        let format = self.format;
        let (inputs, previews) = (&self.inputs, &mut self.previews);
        let list_height = (inputs.len() as f32 * FILE_ROW_HEIGHT + 2.0).min(height - 24.0 - 64.0);
        egui::ScrollArea::vertical()
            .id_source("conversion_inputs")
            .auto_shrink([false, true])
            .max_height(list_height.max(FILE_ROW_HEIGHT))
            .show_rows(ui, FILE_ROW_HEIGHT, inputs.len(), |ui, rows| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for index in rows {
                    let path = &inputs[index];
                    let preview = previews.get(&ctx, path);
                    let entry = by_source.get(path.as_path()).copied();
                    if file_row(ui, path, preview, entry, format, editable) {
                        remove = Some(index);
                    }
                }
            });
        if let Some(index) = remove {
            self.inputs.remove(index);
            self.inputs_changed();
        }
        ui.add_space(10.0);
        if add_more_row(ui, editable) {
            self.choose_files();
        }
    }

    /// The inspector: settings scroll, the action footer stays put.
    fn inspector_column(&mut self, ui: &mut Ui, editable: bool) {
        let id = egui::Id::new("conversion_inspector_footer");
        let (body, footer) = theme::inspector_split(ui, id);
        let mut body_ui = ui.child_ui(body, egui::Layout::top_down(egui::Align::Min));
        egui::ScrollArea::vertical()
            .id_source("conversion_inspector")
            .auto_shrink([false, false])
            .show(&mut body_ui, |ui| {
                egui::Frame::none()
                    .inner_margin(egui::Margin::symmetric(20.0, 24.0))
                    .show(ui, |ui| self.inspector_body(ui, editable));
            });
        let mut footer_ui = ui.child_ui(footer, egui::Layout::top_down(egui::Align::Min));
        let used = egui::Frame::none()
            .inner_margin(20.0)
            .show(&mut footer_ui, |ui| self.inspector_footer(ui, editable))
            .response
            .rect
            .height();
        theme::record_footer(ui, id, used);
    }

    /// Output format, destination and the verification promise.
    fn inspector_body(&mut self, ui: &mut Ui, editable: bool) {
        ui.spacing_mut().item_spacing.y = 8.0;
        theme::inspector_heading(ui, "Convert to");
        let kinds: Vec<MediaKind> = self.inputs.iter().map(|path| MediaKind::of(path)).collect();
        let gap = 6.0;
        let tile = egui::vec2(((ui.available_width() - gap * 4.0) / 5.0).floor(), 32.0);
        for (group, formats) in FORMAT_GROUPS {
            let fits = kinds.is_empty() || kinds.iter().any(|kind| kind.accepts(formats[0]));
            ui.label(RichText::new(*group).size(11.5).color(if fits {
                theme::muted()
            } else {
                theme::faint()
            }))
            .on_hover_text(if fits {
                ""
            } else {
                "None of these files can become this kind of file"
            });
            ui.add_space(-4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for format in *formats {
                    let label = format.to_string().to_uppercase();
                    if theme::option_tile(
                        ui,
                        tile,
                        &label,
                        self.format == *format,
                        editable && fits,
                    )
                    .on_hover_text(format_note(*format))
                    .clicked()
                    {
                        self.format = *format;
                    }
                }
            });
        }
        ui.add_space(2.0);
        egui::Frame::none()
            .fill(theme::surface())
            .stroke(egui::Stroke::new(1.0_f32, theme::line()))
            .rounding(theme::RADIUS)
            .inner_margin(egui::Margin::symmetric(12.0, 10.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new(self.format.to_string().to_uppercase())
                        .font(theme::semibold(12.5))
                        .color(theme::text()),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(format_note(self.format))
                            .size(12.0)
                            .color(theme::muted()),
                    )
                    .wrap(true),
                );
            });
        let misfits: Vec<MediaKind> = kinds
            .iter()
            .copied()
            .filter(|kind| !kind.accepts(self.format))
            .collect();
        if let Some(first) = misfits.first() {
            let noun = if misfits.iter().all(|kind| kind == first) {
                first.noun(misfits.len())
            } else if misfits.len() == 1 {
                "file"
            } else {
                "files"
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                theme::icon(ui, Icon::Warning, 13.0, theme::warning());
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "{} {noun} can’t become {}. Pick another format or remove {}.",
                            misfits.len(),
                            self.format.to_string().to_uppercase(),
                            if misfits.len() == 1 { "it" } else { "them" }
                        ))
                        .size(12.0)
                        .color(theme::warning()),
                    )
                    .wrap(true),
                );
            });
        }
        ui.add_space(8.0);
        theme::divider(ui);
        ui.add_space(8.0);
        theme::inspector_heading(ui, "Save to");
        let directory = PathBuf::from(&self.output_directory);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            theme::icon_tile(ui, Icon::Folder, theme::accent(), 30.0);
            // The Change button is 72 points wide and sits flush right.
            let width = (ui.available_width() - 82.0).max(60.0);
            ui.allocate_ui_with_layout(
                egui::vec2(width, 30.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add(
                        egui::Label::new(
                            RichText::new(file_name(&directory))
                                .font(theme::semibold(13.0))
                                .color(theme::text()),
                        )
                        .truncate(true),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                directory
                                    .parent()
                                    .map(theme::display_path)
                                    .unwrap_or_default(),
                            )
                            .size(11.5)
                            .color(theme::muted()),
                        )
                        .truncate(true),
                    )
                    .on_hover_text(&self.output_directory);
                },
            );
            if ui
                .add_enabled_ui(editable, |ui| {
                    ui.add_sized(
                        egui::vec2(ui.available_width().max(72.0), 30.0),
                        theme::small_button("Change"),
                    )
                })
                .inner
                .clicked()
            {
                if let Some(directory) = rfd::FileDialog::new().pick_folder() {
                    self.output_directory = directory.to_string_lossy().into_owned();
                }
            }
        });
        ui.collapsing(
            RichText::new("Edit path").size(12.0).color(theme::muted()),
            |ui| {
                ui.add_enabled_ui(editable, |ui| {
                    theme::wide_input(ui, &mut self.output_directory, "Folder for new files");
                });
            },
        );
        theme::hint(
            ui,
            &format!(
                "Originals stay untouched. New files end in .converted.{} and never replace an existing file.",
                self.format.extension()
            ),
        );
        ui.add_space(8.0);
        theme::divider(ui);
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            theme::icon(ui, Icon::Shield, 15.0, theme::success());
            ui.add(
                egui::Label::new(
                    RichText::new("Every output is verified before it is marked ready.")
                        .size(12.0)
                        .color(theme::text_2()),
                )
                .wrap(true),
            );
        });
    }

    /// The inspector's pinned footer: the Convert button, live progress
    /// while converting, and the result once the queue finishes.
    fn inspector_footer(&mut self, ui: &mut Ui, editable: bool) {
        ui.spacing_mut().item_spacing.y = 8.0;
        let running = self.is_running();
        if running {
            let finished = self
                .queue
                .iter()
                .filter(|entry| is_finished(entry.state))
                .count();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Converting {} of {}",
                        (finished + 1).min(self.queue.len()),
                        self.queue.len()
                    ))
                    .font(theme::semibold(13.0))
                    .color(theme::text()),
                );
                if let Some(left) = self.time_left() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(time_left_label(left))
                                .size(12.0)
                                .color(theme::muted()),
                        );
                    });
                }
            });
            progress_bar(ui, self.done_fraction(), theme::accent());
            let cancelling = self
                .cancel
                .as_ref()
                .map(CancelToken::is_cancelled)
                .unwrap_or(false);
            if ui
                .add_enabled(
                    !cancelling,
                    theme::secondary_button(if cancelling {
                        "Cancelling…"
                    } else {
                        "Cancel"
                    })
                    .min_size(egui::vec2(ui.available_width(), 36.0)),
                )
                .on_hover_text("Stop after the current step. Finished files are kept.")
                .clicked()
            {
                if let Some(cancel) = &self.cancel {
                    cancel.cancel();
                }
                *self.status.lock().unwrap() = "Cancelling conversion queue…".to_string();
            }
            return;
        }
        if !self.queue.is_empty() {
            self.result_card(ui);
        } else {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(files_label(self.inputs.len()))
                        .size(12.5)
                        .color(theme::text_2()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(size_label(self.input_bytes()))
                            .size(12.5)
                            .color(theme::muted()),
                    );
                });
            });
        }
        let can_start = editable && !self.inputs.is_empty();
        let start = ui.add_enabled(
            can_start,
            theme::primary_button(self.start_label())
                .min_size(egui::vec2(ui.available_width(), 40.0)),
        );
        if can_start {
            // Shortcut hint inside the button, as in Linear and Raycast.
            let keys = theme::shortcut_label("\u{21B5}");
            let font = theme::semibold(12.0);
            let width = theme::keys_width(ui.painter(), &keys, font.clone());
            theme::paint_keys(
                ui.painter(),
                start.rect.right_center() - egui::vec2(14.0 + width, 0.0),
                &keys,
                font,
                Color32::WHITE.gamma_multiply(0.7),
            );
        }
        if start.on_hover_text("Start converting").clicked() {
            self.start_queue(ui.ctx().clone());
        }
        if !editable {
            theme::hint(ui, "Another tool is working. Convert when it finishes.");
        }
    }

    /// What the last queue did: outcome, time, size change, and shortcuts.
    fn result_card(&mut self, ui: &mut Ui) {
        let completed: Vec<&QueueEntry> = self
            .queue
            .iter()
            .filter(|entry| matches!(entry.state, JobState::Completed))
            .collect();
        let failed = self
            .queue
            .iter()
            .filter(|entry| matches!(entry.state, JobState::Failed))
            .count();
        let cancelled = self.queue.len() - completed.len() - failed;
        let (before, after) = completed
            .iter()
            .filter_map(|entry| entry.sizes)
            .fold((0, 0), |(a, b), (before, after)| (a + before, b + after));
        let first_output = completed.first().map(|entry| entry.output.clone());
        let mut start_over = false;
        egui::Frame::none()
            .fill(theme::surface())
            .stroke(egui::Stroke::new(1.0_f32, theme::line()))
            .rounding(theme::RADIUS + 2.0)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.spacing_mut().interact_size.y = 18.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (icon, color, text) = if failed > 0 {
                        (
                            Icon::Alert,
                            theme::danger(),
                            format!("{} verified · {failed} failed", completed.len()),
                        )
                    } else if cancelled > 0 {
                        (
                            Icon::Info,
                            theme::muted(),
                            format!("{} verified · {cancelled} cancelled", completed.len()),
                        )
                    } else {
                        (
                            Icon::CheckCircle,
                            theme::success(),
                            format!("{} converted and verified", files_label(completed.len())),
                        )
                    };
                    theme::icon(ui, icon, 15.0, color);
                    ui.label(
                        RichText::new(text)
                            .font(theme::semibold(13.0))
                            .color(theme::text()),
                    );
                    if let Some(took) = self.queue_time {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(elapsed_label(took))
                                    .size(12.0)
                                    .color(theme::muted()),
                            )
                            .on_hover_text("How long the queue took");
                        });
                    }
                });
                if before > 0 {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.add_space(21.0);
                        ui.label(
                            RichText::new(format!(
                                "{} → {}",
                                size_label(before),
                                size_label(after)
                            ))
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
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.add_space(15.0);
                    if let Some(output) = &first_output {
                        if ui
                            .add(theme::small_button(os::reveal_label()))
                            .on_hover_text(output.display().to_string())
                            .clicked()
                        {
                            if let Err(error) = os::reveal(output) {
                                toast::error(
                                    ui.ctx(),
                                    format!("Could not open the folder: {error}"),
                                );
                            }
                        }
                    }
                    if ui
                        .add(theme::small_button("Start over"))
                        .on_hover_text("Clear the list and the results")
                        .clicked()
                    {
                        start_over = true;
                    }
                });
            });
        if start_over {
            self.inputs.clear();
            self.queue.clear();
            self.queue_time = None;
            self.inputs_changed();
        }
    }

    /// Total size of the selected files, cached until the list changes.
    fn input_bytes(&mut self) -> u64 {
        if let Some(bytes) = self.input_bytes {
            return bytes;
        }
        let bytes = self.inputs.iter().filter_map(|path| file_size(path)).sum();
        self.input_bytes = Some(bytes);
        bytes
    }

    /// Call after changing `inputs`: refresh cached facts and thumbnails.
    fn inputs_changed(&mut self) {
        self.input_bytes = None;
        self.forget_unused_previews();
    }

    /// Pick a format that suits the files when the current one suits none
    /// of them, e.g. JPG after dropping iPhone photos.
    fn fit_format(&mut self) {
        let kinds: Vec<MediaKind> = self.inputs.iter().map(|path| MediaKind::of(path)).collect();
        if kinds.is_empty() || kinds.iter().any(|kind| kind.accepts(self.format)) {
            return;
        }
        let count = |wanted: MediaKind| kinds.iter().filter(|kind| **kind == wanted).count();
        // `max_by_key` keeps the last of equals, so ties favour video.
        let most = [MediaKind::Audio, MediaKind::Image, MediaKind::Video]
            .into_iter()
            .max_by_key(|kind| count(*kind))
            .unwrap_or(MediaKind::Video);
        self.format = most.default_format();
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
        self.inputs_changed();
        self.fit_format();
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
}

/// Margins of the Convert page inside the content panel.
fn page_frame() -> egui::Frame {
    egui::Frame::none().inner_margin(egui::Margin {
        left: 32.0,
        right: 28.0,
        top: 28.0,
        bottom: 20.0,
    })
}

/// `1 file`, `3 files`.
fn files_label(count: usize) -> String {
    if count == 1 {
        "1 file".to_string()
    } else {
        format!("{count} files")
    }
}

/// A thin rounded progress bar across the available width.
fn progress_bar(ui: &mut Ui, fraction: f32, color: Color32) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), egui::Sense::hover());
    paint_progress(ui.painter(), rect, fraction, color);
}

fn paint_progress(painter: &egui::Painter, rect: egui::Rect, fraction: f32, color: Color32) {
    let rounding = rect.height() / 2.0;
    painter.rect_filled(rect, rounding, theme::hover());
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        let mut filled = rect;
        filled.set_width((rect.width() * fraction).max(rect.height()));
        painter.rect_filled(filled, rounding, color);
    }
}

/// What kind of media a file is, judged from its extension.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MediaKind {
    Video,
    Audio,
    Image,
}

impl MediaKind {
    fn of(path: &Path) -> Self {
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
            MediaKind::Image
        } else if ["mp3", "m4a", "aac", "wav", "flac", "ogg", "aif", "aiff"]
            .contains(&extension.as_str())
        {
            MediaKind::Audio
        } else {
            MediaKind::Video
        }
    }

    /// Whether the engine can turn this kind of file into `format`: images
    /// only become images, audio only audio, and video anything but an image.
    fn accepts(self, format: TargetFormat) -> bool {
        match self {
            MediaKind::Image => format.is_image(),
            MediaKind::Audio => format.is_audio(),
            MediaKind::Video => !format.is_image(),
        }
    }

    fn default_format(self) -> TargetFormat {
        match self {
            MediaKind::Video => TargetFormat::Mp4,
            MediaKind::Audio => TargetFormat::Mp3,
            MediaKind::Image => TargetFormat::Jpg,
        }
    }

    fn noun(self, count: usize) -> &'static str {
        match (self, count == 1) {
            (MediaKind::Video, true) => "video",
            (MediaKind::Video, false) => "videos",
            (MediaKind::Audio, true) => "audio file",
            (MediaKind::Audio, false) => "audio files",
            (MediaKind::Image, true) => "image",
            (MediaKind::Image, false) => "images",
        }
    }
}

/// Output formats as the inspector groups them.
const FORMAT_GROUPS: &[(&str, &[TargetFormat])] = &[
    (
        "Video",
        &[
            TargetFormat::Mp4,
            TargetFormat::Mkv,
            TargetFormat::Mov,
            TargetFormat::Webm,
        ],
    ),
    (
        "Audio",
        &[
            TargetFormat::Mp3,
            TargetFormat::M4a,
            TargetFormat::Wav,
            TargetFormat::Flac,
            TargetFormat::Ogg,
        ],
    ),
    (
        "Image",
        &[
            TargetFormat::Png,
            TargetFormat::Jpg,
            TargetFormat::Webp,
            TargetFormat::Tiff,
        ],
    ),
];

/// One line on what each format produces, matching the engine's settings.
fn format_note(format: TargetFormat) -> &'static str {
    match format {
        TargetFormat::Mp4 => "H.264 video with AAC audio. Plays almost everywhere.",
        TargetFormat::Mkv => "H.264 and AAC in a Matroska file, popular with media players.",
        TargetFormat::Mov => "H.264 and AAC in a QuickTime file for Apple apps.",
        TargetFormat::Webm => "VP9 video with Opus audio, made for the web.",
        TargetFormat::Mp3 => "High-quality variable bitrate MP3 that plays anywhere.",
        TargetFormat::M4a => "AAC audio at 192 kbps, as used by Apple Music.",
        TargetFormat::Wav => "Uncompressed 16-bit audio for editing.",
        TargetFormat::Flac => "Lossless audio at about half the size of WAV.",
        TargetFormat::Ogg => "Vorbis audio, an open format for games and the web.",
        TargetFormat::Png => "Lossless image that keeps transparency.",
        TargetFormat::Jpg => "Small photo files. Transparency becomes white.",
        TargetFormat::Webp => "Modern web image, usually smaller than JPG.",
        TargetFormat::Tiff => "Lossless image for print and editing.",
    }
}

#[derive(Clone, Copy)]
enum RecipeAction {
    Format(TargetFormat),
    Tool(WorkflowKind),
}

struct Recipe {
    icon: Icon,
    hue: Color32,
    title: &'static str,
    detail: &'static str,
    action: RecipeAction,
}

/// Common jobs on the empty Convert page. Hues are read when drawn so they
/// follow the light or dark palette.
fn recipes() -> [Recipe; 6] {
    [
        Recipe {
            icon: Icon::Video,
            hue: theme::hue_video(),
            title: "Video to MP4",
            detail: "Plays on every phone, TV and browser",
            action: RecipeAction::Format(TargetFormat::Mp4),
        },
        Recipe {
            icon: Icon::Audio,
            hue: theme::hue_audio(),
            title: "Extract audio as MP3",
            detail: "Keep just the soundtrack of a video",
            action: RecipeAction::Format(TargetFormat::Mp3),
        },
        Recipe {
            icon: Icon::Image,
            hue: theme::hue_image(),
            title: "iPhone photos to JPG",
            detail: "Turn HEIC pictures into JPG",
            action: RecipeAction::Format(TargetFormat::Jpg),
        },
        Recipe {
            icon: Icon::Video,
            hue: theme::hue_download(),
            title: "Video for the web",
            detail: "Small VP9 WebM files for sites",
            action: RecipeAction::Format(TargetFormat::Webm),
        },
        Recipe {
            icon: Icon::Pdf,
            hue: theme::hue_pdf(),
            title: "Merge PDFs",
            detail: "Combine files in the order you choose",
            action: RecipeAction::Tool(WorkflowKind::PdfMerge),
        },
        Recipe {
            icon: Icon::Subtitles,
            hue: theme::hue_subtitle(),
            title: "Convert subtitles",
            detail: "SRT, VTT, ASS and more",
            action: RecipeAction::Tool(WorkflowKind::SubtitleConvert),
        },
    ]
}

/// A recipe on the empty page. Returns true when clicked.
fn recipe_tile(ui: &mut Ui, recipe: &Recipe) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 62.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, recipe.title));
    let hovered = ui
        .ctx()
        .animate_bool(response.id, response.hovered() && ui.is_enabled());
    let painter = ui.painter();
    painter.rect(
        rect,
        theme::RADIUS_LG,
        theme::mix(theme::surface(), theme::sunken(), hovered),
        egui::Stroke::new(
            1.0_f32,
            theme::mix(theme::line(), theme::line_hover(), hovered),
        ),
    );
    let tile = egui::Rect::from_min_size(rect.min + egui::vec2(14.0, 15.0), egui::vec2(32.0, 32.0));
    theme::paint_icon_tile(painter, tile, recipe.icon, recipe.hue);
    let left = tile.right() + 12.0;
    let width = rect.right() - 34.0 - left;
    for (y, text, font, color) in [
        (
            rect.top() + 14.0,
            recipe.title,
            theme::semibold(13.5),
            theme::text(),
        ),
        (
            rect.top() + 33.0,
            recipe.detail,
            egui::FontId::proportional(12.0),
            theme::muted(),
        ),
    ] {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
        job.wrap.max_width = width;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = ui.fonts(|fonts| fonts.layout_job(job));
        painter.galley(egui::pos2(left, y), galley);
    }
    theme::paint_icon(
        painter,
        egui::Rect::from_center_size(
            egui::pos2(rect.right() - 18.0 + 2.0 * hovered, rect.center().y),
            egui::vec2(12.0, 12.0),
        ),
        Icon::ChevronRight,
        theme::mix(theme::faint(), theme::text_2(), hovered),
    );
    theme::focus_ring(ui, response.has_focus(), rect, theme::RADIUS_LG);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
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
    match MediaKind::of(path) {
        MediaKind::Image => (Icon::Image, theme::hue_image()),
        MediaKind::Audio => (Icon::Audio, theme::hue_audio()),
        MediaKind::Video => (Icon::Video, theme::hue_video()),
    }
}

/// Height of one row in the file table (`show_rows` relies on it).
const FILE_ROW_HEIGHT: f32 = 60.0;
/// Width of the result column at the right of each row.
const STATUS_WIDTH: f32 = 196.0;

/// One file: thumbnail, name and facts, then where it stands. Before a run
/// that is the planned format; during one, its progress; afterwards, the
/// verified size change or the error. Returns true when the row asks to be
/// removed.
fn file_row(
    ui: &mut Ui,
    path: &Path,
    preview: &Preview,
    entry: Option<&QueueEntry>,
    format: TargetFormat,
    editable: bool,
) -> bool {
    let width = ui.available_width();
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(width, FILE_ROW_HEIGHT), egui::Sense::hover());
    let hovered = ui.rect_contains_pointer(rect);
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(
            rect.shrink2(egui::vec2(0.0, 2.0)),
            theme::RADIUS,
            theme::sunken(),
        );
    }
    painter.line_segment(
        [
            rect.left_bottom() + egui::vec2(8.0, -0.5),
            rect.right_bottom() + egui::vec2(-8.0, -0.5),
        ],
        egui::Stroke::new(1.0_f32, theme::line().gamma_multiply(0.7)),
    );
    let thumb = egui::Rect::from_min_size(
        rect.min + egui::vec2(8.0, (FILE_ROW_HEIGHT - 40.0) / 2.0),
        egui::vec2(56.0, 40.0),
    );
    paint_thumbnail(ui, thumb, path, preview, 6.0);

    let state = entry.map(|entry| entry.state);
    let status = egui::Rect::from_min_max(
        egui::pos2(rect.right() - STATUS_WIDTH - 8.0, rect.top()),
        egui::pos2(rect.right() - 8.0, rect.bottom()),
    );
    let text = egui::Rect::from_min_max(
        egui::pos2(thumb.right() + 14.0, rect.top() + 11.0),
        egui::pos2(status.left() - 16.0, rect.bottom() - 8.0),
    );
    // Child layouts place widgets inside the row without moving the list's
    // cursor (`ui.put` would), and get per-file ids.
    let mut labels =
        ui.child_ui_with_id_source(text, egui::Layout::top_down(egui::Align::Min), (path, 0));
    labels.spacing_mut().item_spacing.y = 2.0;
    labels
        .add(
            egui::Label::new(
                RichText::new(file_name(path))
                    .font(theme::semibold(13.5))
                    .color(theme::text()),
            )
            .truncate(true),
        )
        .on_hover_text(path.display().to_string());
    let (detail, color, tooltip) = match (state, entry) {
        (Some(JobState::Failed), Some(entry)) => (
            shorten(&entry.message, 160),
            theme::danger(),
            Some(entry.message.clone()),
        ),
        (Some(JobState::Running | JobState::Validating), Some(entry))
            if !entry.message.is_empty() =>
        {
            (format!("{}…", entry.message), theme::accent(), None)
        }
        (Some(JobState::Completed), Some(entry)) => (
            format!("Saved as {}", file_name(&entry.output)),
            theme::muted(),
            Some(format!("Verified output: {}", entry.output.display())),
        ),
        _ => {
            let mut facts = vec![extension_label(path)];
            facts.extend(preview.summary().and_then(preview::summary_label));
            facts.push(human_size(path));
            (facts.join(" · "), theme::muted(), None)
        }
    };
    let response =
        labels.add(egui::Label::new(RichText::new(detail).size(12.0).color(color)).truncate(true));
    if let Some(tooltip) = tooltip {
        response.on_hover_text(tooltip);
    }

    let painter = ui.painter().clone();
    let painter = &painter;
    let y = status.center().y;
    let right = status.right();
    let mut removed = false;
    match (state, entry) {
        (Some(JobState::Running | JobState::Validating), Some(entry)) => {
            let percent = format!("{:.0}%", entry.progress * 100.0);
            painter.text(
                egui::pos2(right, y),
                egui::Align2::RIGHT_CENTER,
                &percent,
                theme::semibold(12.0),
                theme::text_2(),
            );
            let bar = egui::Rect::from_min_max(
                egui::pos2(status.left(), y - 3.0),
                egui::pos2(right - 40.0, y + 3.0),
            );
            paint_progress(painter, bar, entry.progress, theme::accent());
            ui.ctx().request_repaint();
        }
        (Some(JobState::Queued), _) => {
            let galley = painter.layout_no_wrap(
                "Waiting".into(),
                egui::FontId::proportional(12.5),
                theme::muted(),
            );
            let at = egui::pos2(right - galley.size().x, y - galley.size().y / 2.0);
            theme::paint_icon(
                painter,
                egui::Rect::from_center_size(
                    at + egui::vec2(-10.0, galley.size().y / 2.0),
                    egui::vec2(12.0, 12.0),
                ),
                Icon::Clock,
                theme::faint(),
            );
            painter.galley(at, galley);
        }
        (Some(JobState::Completed), Some(entry)) => {
            // Shortcuts appear on hover, as in Finder's and Linear's lists.
            if hovered {
                let actions = egui::Rect::from_min_max(
                    egui::pos2(right - 64.0, y - 14.0),
                    egui::pos2(right, y + 14.0),
                );
                let mut buttons = ui.child_ui_with_id_source(
                    actions,
                    egui::Layout::right_to_left(egui::Align::Center),
                    (path, 1),
                );
                buttons.spacing_mut().item_spacing.x = 4.0;
                if buttons
                    .add(theme::IconButton::new(Icon::External))
                    .on_hover_text("Open with the default app")
                    .clicked()
                {
                    if let Err(error) = os::open(&entry.output) {
                        toast::error(ui.ctx(), format!("Could not open the file: {error}"));
                    }
                }
                if buttons
                    .add(theme::IconButton::new(Icon::Folder))
                    .on_hover_text(os::reveal_label())
                    .clicked()
                {
                    if let Err(error) = os::reveal(&entry.output) {
                        toast::error(ui.ctx(), format!("Could not open the folder: {error}"));
                    }
                }
            } else {
                theme::paint_icon(
                    painter,
                    egui::Rect::from_center_size(
                        egui::pos2(right - 8.0, y),
                        egui::vec2(15.0, 15.0),
                    ),
                    Icon::CheckCircle,
                    theme::success(),
                );
            }
            let text_right = right - if hovered { 72.0 } else { 26.0 };
            if let Some((before, after)) = entry.sizes {
                let change = size_change(before, after).unwrap_or_default();
                let galley = painter.layout_no_wrap(
                    change,
                    theme::semibold(12.5),
                    size_change_color(before, after),
                );
                let change_width = galley.size().x;
                painter.galley(
                    egui::pos2(text_right - change_width, y - galley.size().y / 2.0),
                    galley,
                );
                painter.text(
                    egui::pos2(text_right - change_width - 8.0, y),
                    egui::Align2::RIGHT_CENTER,
                    size_label(after),
                    egui::FontId::proportional(12.5),
                    theme::text_2(),
                );
            } else {
                painter.text(
                    egui::pos2(text_right, y),
                    egui::Align2::RIGHT_CENTER,
                    "Verified",
                    theme::semibold(12.5),
                    theme::success(),
                );
            }
        }
        (Some(JobState::Failed), _) => {
            painter.text(
                egui::pos2(right - 22.0, y),
                egui::Align2::RIGHT_CENTER,
                "Failed",
                theme::semibold(12.5),
                theme::danger(),
            );
            theme::paint_icon(
                painter,
                egui::Rect::from_center_size(egui::pos2(right - 8.0, y), egui::vec2(14.0, 14.0)),
                Icon::Alert,
                theme::danger(),
            );
        }
        (Some(_), _) => {
            painter.text(
                egui::pos2(right, y),
                egui::Align2::RIGHT_CENTER,
                "Cancelled",
                egui::FontId::proportional(12.5),
                theme::muted(),
            );
        }
        (None, _) => {
            // Not converted yet: show where it is headed, and let it go.
            let fits = MediaKind::of(path).accepts(format);
            let label = format.to_string().to_uppercase();
            let galley = painter.layout_no_wrap(
                label,
                theme::semibold(11.5),
                if fits {
                    theme::text_2()
                } else {
                    theme::warning()
                },
            );
            let pill_right = right - 36.0;
            let pill = egui::Rect::from_min_max(
                egui::pos2(pill_right - galley.size().x - 16.0, y - 11.0),
                egui::pos2(pill_right, y + 11.0),
            );
            painter.rect(
                pill,
                11.0,
                if fits {
                    theme::surface()
                } else {
                    theme::warning_soft()
                },
                egui::Stroke::new(
                    1.0_f32,
                    if fits {
                        theme::line()
                    } else {
                        theme::warning_soft()
                    },
                ),
            );
            painter.galley(
                egui::pos2(pill.left() + 8.0, y - galley.size().y / 2.0),
                galley,
            );
            theme::paint_icon(
                painter,
                egui::Rect::from_center_size(
                    egui::pos2(pill.left() - 14.0, y),
                    egui::vec2(12.0, 12.0),
                ),
                Icon::Arrow,
                theme::faint(),
            );
            if hovered && editable {
                let button = egui::Rect::from_center_size(
                    egui::pos2(right - 12.0, y),
                    egui::vec2(28.0, 28.0),
                );
                removed = ui
                    .child_ui_with_id_source(
                        button,
                        egui::Layout::top_down(egui::Align::Min),
                        (path, 2),
                    )
                    .add(theme::IconButton::new(Icon::Close))
                    .on_hover_text("Remove from the list")
                    .clicked();
            }
        }
    }
    removed
}

/// A quiet dashed row under the list: another way in for more files.
fn add_more_row(ui: &mut Ui, editable: bool) -> bool {
    let sense = if editable {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.0), sense);
    let hovered = response.hovered() && editable;
    let dropping = editable && ui.ctx().input(|input| !input.raw.hovered_files.is_empty());
    let painter = ui.painter();
    if hovered || dropping {
        painter.rect_filled(rect, theme::RADIUS, theme::sunken());
    }
    theme::dashed_rect(
        painter,
        rect.shrink(0.5),
        theme::RADIUS,
        egui::Stroke::new(
            1.0_f32,
            if dropping {
                theme::accent()
            } else if hovered {
                theme::line_hover()
            } else {
                theme::line_strong()
            },
        ),
    );
    let color = if hovered {
        theme::text_2()
    } else {
        theme::muted()
    };
    let galley = painter.layout_no_wrap(
        "Add more files, or drop them anywhere".into(),
        egui::FontId::proportional(12.5),
        color,
    );
    let width = galley.size().x + 20.0;
    let left = rect.center().x - width / 2.0;
    theme::paint_icon(
        painter,
        egui::Rect::from_center_size(
            egui::pos2(left + 6.0, rect.center().y),
            egui::vec2(12.0, 12.0),
        ),
        Icon::Add,
        color,
    );
    painter.galley(
        egui::pos2(left + 20.0, rect.center().y - galley.size().y / 2.0),
        galley,
    );
    if editable {
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("Add files  {}", theme::shortcut_label("O")))
            .clicked()
    } else {
        false
    }
}

/// A file's thumbnail, or its type icon while the preview loads.
fn paint_thumbnail(ui: &Ui, rect: egui::Rect, path: &Path, preview: &Preview, rounding: f32) {
    let (icon, hue) = file_kind(path);
    preview::paint(ui, rect, preview, icon, hue, rounding);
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
