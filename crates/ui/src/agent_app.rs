//! A local, human-in-the-loop desktop surface for the bounded Video Agent.
//!
//! Long-running inspection, model calls and media work stay off the egui thread.
//! The task on disk is authoritative; a dirty edit is never treated as approved.
use eframe::egui::{self, RichText};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};
use video_agent::transcript::{
    self, ModelSpec, ModelState, TimestampGranularity, TranscriptStatus,
};
use video_agent::{
    AudioPolicy, CancelToken, Clip, EditPlan, Limits, OpenAiVision, Task, TaskStatus, Transcript,
    VisionProvider, WhisperCli, Workspace,
};

use crate::theme::{self, Icon, Tone};
use video_agent::text_cut::{self, FrameGrid};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Page {
    Sources,
    Observe,
    Edit,
    Result,
}

enum JobResult {
    Task(PathBuf, Box<Task>),
    Preview {
        path: PathBuf,
        source_id: String,
        time_ms: u64,
        task: Box<Task>,
    },
    Player(Child, String),
    ModelReady(String),
    SmartFeedback {
        path: PathBuf,
        task: Box<Task>,
        report: Option<Box<video_agent::smart_feedback::SmartReport>>,
        explicitly_adopted: bool,
    },
    Error {
        message: String,
        retained: Option<Box<Task>>,
    },
}

struct Job {
    label: String,
    started: Instant,
    cancel: CancelToken,
    receiver: Receiver<JobResult>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// The Agent is a separate native app, leaving the legacy toolkit unchanged.
pub struct VideoAgentApp {
    task_dir: Option<PathBuf>,
    task: Option<Task>,
    draft: Option<EditPlan>,
    dirty: bool,
    page: Page,
    inputs: Vec<PathBuf>,
    input_text: String,
    parent: String,
    resume_path: String,
    intent: String,
    target_seconds: u64,
    limits: Limits,
    consent: bool,
    job: Option<Job>,
    error: Option<String>,
    notice: String,
    textures: HashMap<PathBuf, std::result::Result<egui::TextureHandle, String>>,
    source_index: usize,
    preview_seconds: f64,
    preview_path: Option<PathBuf>,
    preview_caption: String,
    player: Option<Child>,
    provider_ready: bool,
    provider_model: String,
    provider_error: Option<String>,
    smart_upload_consent: bool,
    smart_report: Option<video_agent::smart_feedback::SmartReport>,
    capture: Option<crate::capture::Capture>,
    speech_model: &'static str,
    speech_language: String,
    download_consent: bool,
    download_progress: Arc<AtomicU64>,
    whisper_found: bool,
    transcripts: Vec<Transcript>,
    transcript_error: Option<String>,
    /// Clip whose transcript is open for cutting by text.
    text_cut_clip: Option<String>,
    /// Selected words (inclusive) in that clip's source transcript.
    word_selection: Option<(usize, usize)>,
    /// Frame grids probed per source digest, so a source is probed once.
    frame_grids: HashMap<String, Result<FrameGrid, String>>,
    text_cut_message: Option<String>,
}

/// What the user did in a clip's transcript panel.
enum TextAction {
    Select { word: usize, extend: bool },
    Keep { first: usize, last: usize },
    Delete { first: usize, last: usize },
    Clear,
}

impl VideoAgentApp {
    pub fn new(workspace: Option<PathBuf>) -> Self {
        let mut app = Self {
            task_dir: None,
            task: None,
            draft: None,
            dirty: false,
            page: Page::Sources,
            inputs: Vec::new(),
            input_text: String::new(),
            parent: String::new(),
            resume_path: String::new(),
            intent: String::new(),
            target_seconds: 30,
            limits: Limits::default(),
            consent: false,
            job: None,
            error: None,
            notice: "Choose local footage. Nothing is uploaded until you explicitly consent."
                .into(),
            textures: HashMap::new(),
            source_index: 0,
            preview_seconds: 0.0,
            preview_path: None,
            preview_caption: String::new(),
            player: None,
            provider_ready: false,
            provider_model: String::new(),
            provider_error: None,
            smart_upload_consent: false,
            smart_report: None,
            capture: crate::capture::Capture::from_env(),
            speech_model: transcript::DEFAULT_MODEL_ID,
            speech_language: "auto".into(),
            download_consent: false,
            download_progress: Arc::new(AtomicU64::new(0)),
            whisper_found: false,
            transcripts: Vec::new(),
            transcript_error: None,
            text_cut_clip: None,
            word_selection: None,
            frame_grids: HashMap::new(),
            text_cut_message: None,
        };
        app.refresh_provider();
        if let Some(path) = workspace {
            app.resume_path = theme::display_path(&path);
            app.open_workspace(path);
        }
        app
    }

    fn start_job<F>(&mut self, label: &str, work: F)
    where
        F: FnOnce(CancelToken) -> std::result::Result<JobResult, String> + Send + 'static,
    {
        if self.job.is_some() {
            return;
        }
        self.error = None;
        self.stop_player();
        let cancel = CancelToken::default();
        let thread_cancel = cancel.clone();
        let (sender, receiver) = mpsc::channel();
        let retained_path = self.task_dir.clone();
        let thread = std::thread::spawn(move || {
            let result = match work(thread_cancel) {
                Ok(result) => result,
                Err(message) => {
                    // Fingerprint checks can be expensive; failure recovery also stays on this worker.
                    let retained = retained_path
                        .and_then(|path| Workspace::snapshot(&path).ok())
                        .map(Box::new);
                    JobResult::Error { message, retained }
                }
            };
            // Child does not kill the process on drop. If the app closed, do not leak ffplay.
            if let Err(mpsc::SendError(JobResult::Player(mut child, _))) = sender.send(result) {
                let _ = child.kill();
                let _ = child.wait();
            }
        });
        self.job = Some(Job {
            label: label.into(),
            started: Instant::now(),
            cancel,
            receiver,
            thread: Some(thread),
        });
    }

    fn workspace_job<F>(&mut self, label: &str, work: F)
    where
        F: FnOnce(Workspace, CancelToken) -> video_agent::Result<Task> + Send + 'static,
    {
        let Some(path) = self.task_dir.clone() else {
            self.error = Some("Create or open a task first.".into());
            return;
        };
        self.start_job(label, move |cancel| {
            let workspace =
                Workspace::open_with_cancel(&path, &cancel).map_err(|e| e.to_string())?;
            let task = work(workspace, cancel).map_err(|e| e.to_string())?;
            Ok(JobResult::Task(path, Box::new(task)))
        });
    }

    fn open_workspace(&mut self, path: PathBuf) {
        self.start_job(
            "Reopening saved task and validating inputs",
            move |cancel| {
                let workspace =
                    Workspace::open_with_cancel(&path, &cancel).map_err(|e| e.to_string())?;
                let task = workspace
                    .load_with_cancel(&cancel)
                    .map_err(|e| e.to_string())?;
                Ok(JobResult::Task(
                    workspace.task_dir().to_path_buf(),
                    Box::new(task),
                ))
            },
        );
    }

    fn accept_task(&mut self, path: PathBuf, task: Task) {
        if self.task_dir.as_ref() != Some(&path) {
            self.textures.clear();
            self.preview_path = None;
            self.source_index = 0;
            self.preview_seconds = 0.0;
            self.smart_upload_consent = false;
            self.smart_report = None;
        }
        self.resume_path = theme::display_path(&path);
        self.task_dir = Some(path);
        self.intent = task.intent.clone();
        self.target_seconds = task.target_duration_ms / 1000;
        self.limits = task.limits.clone();
        self.refresh_provider();
        self.consent = task.cloud_consent;
        self.draft = task.plan.clone();
        self.dirty = false;
        self.page = if has_current_verified_export(&task) {
            Page::Result
        } else if task.plan.is_some() {
            Page::Edit
        } else {
            Page::Observe
        };
        self.notice = format!("Task {} · {}", task.id, task_status_label(&task));
        self.load_transcripts(&task);
        self.task = Some(task);
    }

    /// Small content-addressed files; read here so the panel never re-reads per frame.
    fn load_transcripts(&mut self, task: &Task) {
        if let Some(engine) = task.transcription.as_ref().map(|t| &t.engine) {
            if let Ok(spec) = ModelSpec::find(&engine.model_id) {
                self.speech_model = spec.id;
            }
            self.speech_language = engine.language.clone();
        }
        let (transcripts, error) = match self.task_dir.as_deref().map(Workspace::read_transcripts) {
            Some(Ok(transcripts)) => (transcripts, None),
            Some(Err(error)) => (Vec::new(), Some(error.to_string())),
            None => (Vec::new(), None),
        };
        self.transcripts = transcripts;
        self.transcript_error = error;
    }

    fn poll_job(&mut self, ctx: &egui::Context) {
        let result = self.job.as_ref().and_then(|job| match job.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(JobResult::Error { message: "Background worker ended unexpectedly. Reopen the task to inspect retained stages.".into(), retained: None })
            }
            Err(mpsc::TryRecvError::Empty) => None,
        });
        if let Some(result) = result {
            self.job = None;
            match result {
                JobResult::Task(path, task) => self.accept_task(path, *task),
                JobResult::Preview {
                    path,
                    source_id,
                    time_ms,
                    task,
                } => {
                    self.preview_path = Some(path);
                    self.preview_caption = format!(
                        "Human-only preview · requested seek {source_id} @ {} (nearest decoded frame)",
                        timecode(time_ms)
                    );
                    self.task = Some(*task);
                    self.notice =
                        "Local preview frame ready. This frame is not sent to a model.".into();
                }
                JobResult::Player(child, message) => {
                    self.player = Some(child);
                    self.notice = message;
                }
                JobResult::ModelReady(message) => {
                    self.download_consent = false;
                    self.notice = message;
                }
                JobResult::SmartFeedback {
                    path,
                    task,
                    report,
                    explicitly_adopted,
                } => {
                    if self.task_dir.as_ref() == Some(&path) && self.dirty {
                        // Refreshing historical status must never discard unsaved human edits.
                        self.task = Some(*task);
                    } else {
                        self.accept_task(path, *task);
                    }
                    self.smart_report = report.map(|report| *report);
                    self.notice = if explicitly_adopted {
                        "Explicit adoption completed. Check the saved revision and its approval state before exporting."
                    } else {
                        "AI feedback records loaded. Candidates remain separate from your saved plan and still require human review."
                    }.into();
                }
                JobResult::Error { message, retained } => {
                    self.error = Some(message);
                    self.notice = "Operation stopped. Review the error; completed task stages remain available.".into();
                    if let Some(task) = retained {
                        self.consent = task.cloud_consent;
                        if !self.dirty {
                            self.draft = task.plan.clone();
                        }
                        self.load_transcripts(&task);
                        self.task = Some(*task);
                    }
                }
            }
        }
        if let Some(player) = self.player.as_mut() {
            match player.try_wait() {
                Ok(Some(status)) => {
                    self.player = None;
                    if !status.success() {
                        self.error = Some("The preview player exited with an error. Check that ffplay is installed and a display/audio device is available.".into());
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    self.player = None;
                    self.error = Some(format!("Could not inspect preview player: {error}"));
                }
            }
        }
        if self.job.is_some() || self.player.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn stop_player(&mut self) {
        if let Some(mut player) = self.player.take() {
            let _ = player.kill();
            let _ = player.wait();
        }
    }

    fn refresh_provider(&mut self) {
        self.whisper_found = transcript::find_whisper_cli().is_ok();
        match OpenAiVision::from_env(&self.limits) {
            Ok(provider) => {
                self.provider_ready = provider.ready();
                self.provider_model = provider.identity().1;
                self.provider_error = None;
            }
            Err(error) => {
                self.provider_ready = false;
                self.provider_model = "configuration error".into();
                self.provider_error = Some(error.to_string());
            }
        }
    }

    fn can_run_task(&self) -> bool {
        self.job.is_none()
            && self
                .task
                .as_ref()
                .is_some_and(|task| has_execution_budget(&task.usage, &task.limits))
    }

    fn play_clip(&mut self, clip: Clip) {
        let Some(path) = self.task_dir.clone() else {
            return;
        };
        // Preview the draft as it stands, saved or not: the render uses the
        // same framing, captions, audio and encoder as export.
        let (audio, output) = self
            .draft
            .as_ref()
            .map(|plan| (plan.audio_policy, plan.output.clone()))
            .unwrap_or((AudioPolicy::PreserveWithSilence, Default::default()));
        self.start_job("Rendering the clip as it will export", move |cancel| {
            let workspace =
                Workspace::open_with_cancel(&path, &cancel).map_err(|e| e.to_string())?;
            workspace
                .spawn_draft_preview(&clip, audio, &output, &cancel)
                .map(|child| {
                    JobResult::Player(
                        child,
                        "Playing the clip exactly as it will export: framing, captions and audio."
                            .into(),
                    )
                })
                .map_err(|e| e.to_string())
        });
    }

    fn smart_feedback_panel(&mut self, ui: &mut egui::Ui) {
        let Some(task) = self.task.clone() else {
            return;
        };
        if task.plan.is_none() {
            return;
        }
        let max_rounds = smart_round_limit(&task, self.smart_report.as_ref());
        ui.add_space(10.0);
        egui::CollapsingHeader::new("AI preview feedback · optional, separate consent")
            .default_open(true)
            .show(ui, |ui| {
                ui.label("Render → inspect sparse preview images → suggest a bounded revision. This does not change, approve or export your saved plan.");
                ui.label(RichText::new("Uploads: rendered-preview JPEGs, bounded source JPEG samples, your intent, current plan and objective checks. No audio or full video. Sparse vision can miss actions and timing; its verdict is not human acceptance.").small().color(theme::warning()));
                ui.label(RichText::new(format!(
                    "Run bound: {max_rounds} rounds. New runs default to 2; a loaded run keeps its original bound (1–3). Uses remaining task model/token/cost/time budgets and persistent preview attempts. Calls used: {} / {} · estimated cost used: ${:.4}.",
                    task.usage.model_calls, task.limits.max_model_calls,
                    task.usage.estimated_cost_usd
                )).small().color(theme::muted()));
                ui.add_enabled_ui(self.job.is_none(), |ui| {
                    theme::checkbox(ui,
                        &mut self.smart_upload_consent,
                        "I separately allow these preview images and task details to be sent to the configured model",
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(
                        smart_run_allowed(&task, self.dirty, self.job.is_some(), self.smart_upload_consent),
                        egui::Button::new(format!("Run / resume AI feedback · up to {max_rounds} rounds")),
                    ).clicked() {
                        if let Some(path) = self.task_dir.clone() {
                            let consent = self.smart_upload_consent;
                            self.start_job("Rendering and reviewing bounded AI previews", move |cancel| {
                                let task = Workspace::snapshot(&path).map_err(|_| "Task metadata is unavailable; no feedback request was sent.".to_owned())?;
                                let provider = OpenAiVision::from_env(&task.limits).map_err(|_| "The private model configuration is unavailable. Check it locally; no credential is displayed.".to_owned())?;
                                let report = video_agent::smart_feedback::run(&path, &provider, max_rounds, consent, &cancel)
                                    .map_err(|_| "AI feedback stopped. Reload its saved status to inspect retained progress; no candidate was approved or exported.".to_owned())?;
                                let task = Workspace::snapshot(&path).map_err(|_| "Feedback was saved, but task metadata could not be reloaded.".to_owned())?;
                                Ok(JobResult::SmartFeedback { path, task: Box::new(task), report: Some(Box::new(report)), explicitly_adopted: false })
                            });
                        }
                    }
                    if ui.add_enabled(self.job.is_none(), egui::Button::new("Load saved feedback status")).clicked() {
                        if let Some(path) = self.task_dir.clone() {
                            self.start_job("Reading saved AI feedback, without model calls", move |_cancel| {
                                let report = video_agent::smart_feedback::status(&path).map_err(|_| "Saved feedback is unavailable or invalid. No model was called.".to_owned())?;
                                let task = Workspace::snapshot(&path).map_err(|_| "Task metadata is unavailable.".to_owned())?;
                                Ok(JobResult::SmartFeedback { path, task: Box::new(task), report: report.map(Box::new), explicitly_adopted: false })
                            });
                        }
                    }
                });
                if self.dirty {
                    ui.colored_label(theme::warning(), "Save or discard your human edits before starting feedback or adopting a candidate. Loading status will preserve unsaved edits.");
                }
                if task.samples.is_empty() {
                    ui.colored_label(theme::warning(), "Generate the local storyboard on Observed frames first. Feedback is disabled until source samples exist; no preview or model attempt is started here.");
                }
                // Own the snapshot while buttons may start a job and mutably borrow the app.
                let report = self.smart_report.take();
                if let Some(report) = report.as_ref() {
                    ui.label(RichText::new(format!("Saved run {} · phase {} · {} / {} rounds", report.run_id, report.phase, report.rounds.len(), report.max_rounds)).strong());
                    ui.label(RichText::new(format!("Base plan: {}", report.base_plan_digest)).small().color(theme::muted()));
                    if let Some(reason) = &report.stopped_reason {
                        ui.label(format!("Stop reason: {reason}"));
                    }
                    let current_matches = report.matches_current_plan && task.plan.as_ref().is_some_and(|plan| {
                        video_agent::workflow::plan_digest(&task, plan).is_ok_and(|digest| digest == report.base_plan_digest)
                    });
                    if !current_matches {
                        ui.colored_label(theme::warning(), "This is historical feedback for a different saved plan. It is not fresh media verification or permission to adopt/export.");
                    }
                    for round in &report.rounds {
                        egui::CollapsingHeader::new(format!("Round {} · objective checks {}", round.round, if round.preview.quality.objective_pass { "passed" } else { "need attention" }))
                            .id_source(("smart-feedback-round", &report.run_id, round.round))
                            .show(ui, |ui| {
                                ui.label(format!("Preview {} · {:.2}s planned · {:.2}s observed", round.preview.bundle_id, round.preview.quality.plan_duration_ms as f64 / 1000.0, round.preview.quality.observed_duration_ms as f64 / 1000.0));
                                for check in &round.preview.quality.checks {
                                    ui.label(format!("{} · {} · {}", if check.passed { "PASS" } else { "CHECK" }, check.name, check.detail));
                                }
                                if let Some(review) = &round.review {
                                    let real_review = round.model_call_id.as_ref().is_some_and(|id| task.model_calls.iter().any(|call| {
                                        &call.call_id == id && call.backend == "openai_responses"
                                            && call.prompt_version == video_agent::review::PROMPT_VERSION
                                            && call.provider_response_id.is_some()
                                    }));
                                    if !real_review {
                                        ui.colored_label(theme::warning(), "SIMULATED / NON-PRODUCTION REVIEW · This is not evidence of an actual model assessment.");
                                    }
                                    ui.label(RichText::new("Model review of sparse images — not a human score").color(theme::warning()));
                                    let verdict = match review.verdict {
                                        video_agent::review::ReviewVerdict::Accept => "The sampled images support this cut; human review still required",
                                        video_agent::review::ReviewVerdict::Revise => "The model suggests a bounded replacement cut",
                                        video_agent::review::ReviewVerdict::Uncertain => "The sampled images are insufficient for a reliable decision",
                                    };
                                    ui.label(RichText::new(verdict).strong());
                                    ui.label(&review.summary);
                                    for issue in &review.issues {
                                        ui.label(format!("{} · {}: {}", issue.clip_id, issue.kind, issue.detail));
                                        ui.label(RichText::new(format!("Observed evidence: {}", issue.evidence_ids.join(", "))).small().color(theme::muted()));
                                    }
                                    if !review.revised_clips.is_empty() {
                                        ui.label("Suggested source intervals (not yet adopted):");
                                        for clip in &review.revised_clips {
                                            ui.label(format!("{} · {} → {} · {}", clip.source_id, timecode(clip.start_ms), timecode(clip.end_ms), clip.reason));
                                            ui.label(RichText::new(format!("Uncertainty: {}", clip.uncertainty)).small().color(theme::warning()));
                                        }
                                    }
                                } else {
                                    ui.label("No persisted model review for this round. A preview alone is not a semantic assessment.");
                                }
                            });
                    }
                    if report.selected_plan.is_some() {
                        if current_matches {
                            ui.colored_label(theme::accent(), "A reviewed candidate is available. Adoption is optional and does not confirm it for export.");
                        } else {
                            ui.colored_label(theme::muted(), "Historical selection only. This run cannot be adopted against the current saved plan.");
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(self.can_run_task() && current_matches && !report.rounds.is_empty(), egui::Button::new("Re-check & play latest AI preview")).clicked() {
                            if let Some(path) = self.task_dir.clone() {
                                self.start_job("Rechecking and playing saved AI preview", move |cancel| {
                                    let child = video_agent::smart_feedback::spawn_preview(&path, &cancel)
                                        .map_err(|_| "AI preview could not be safely reverified or played. Check the task budget and local ffplay installation.".to_owned())?;
                                    Ok(JobResult::Player(child, "Playing a freshly checked what-if preview. This is not a final export or human approval.".into()))
                                });
                            }
                        }
                        if ui.add_enabled(self.can_run_task() && !self.dirty && current_matches && report.selected_plan.is_some(), egui::Button::new("Adopt reviewed candidate · still needs approval")).clicked() {
                            if let Some(path) = self.task_dir.clone() {
                                let run_id = report.run_id.clone();
                                self.start_job("Explicitly adopting reviewed AI candidate, without approval", move |cancel| {
                                    let task = video_agent::smart_feedback::adopt(&path, &run_id, &cancel)
                                        .map_err(|_| "Candidate was not adopted. Reload the saved plan and feedback; source/run/plan identity must still match.".to_owned())?;
                                    let report = video_agent::smart_feedback::status(&path)
                                        .map_err(|_| "Candidate was saved, but feedback status could not be reloaded. Reopen the task to inspect its current revision.".to_owned())?;
                                    Ok(JobResult::SmartFeedback { path, task: Box::new(task), report: report.map(Box::new), explicitly_adopted: true })
                                });
                            }
                        }
                    });
                    ui.label(RichText::new("Saved status is historical. Playback re-checks the core-owned preview; no model-provided path is opened. Adoption creates a new revision and revokes old approval; review and confirm it separately.").small().color(theme::muted()));
                } else {
                    ui.label(RichText::new("No feedback status loaded. Loading is local and does not send images or run a model.").small().color(theme::muted()));
                }
                self.smart_report = report;
            });
    }

    fn header(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("video_agent_header")
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(theme::surface())
                    .stroke(egui::Stroke::new(1.0_f32, theme::line()))
                    .inner_margin(egui::Margin {
                        left: 20.0,
                        right: 20.0,
                        top: 14.0,
                        bottom: 12.0,
                    }),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    theme::icon_tile(ui, Icon::Sparkle, theme::accent(), 32.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(RichText::new("Video Agent").font(theme::semibold(15.0)).color(theme::text()));
                        ui.label(
                            RichText::new("Observe → choose → review → deliver")
                                .size(11.5)
                                .color(theme::muted()),
                        );
                    });
                    ui.add_space(24.0);
                    // Narrow windows: short step names, model name only in the tooltip.
                    let compact = ui.ctx().screen_rect().width() < 1180.0;
                    self.stepper(ui, compact);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let configured = self.provider_ready;
                        theme::badge(
                            ui,
                            if configured {
                                "OpenAI · configured"
                            } else {
                                "OpenAI · key not configured"
                            },
                            if configured { Tone::Success } else { Tone::Warning },
                        )
                        .on_hover_text(format!(
                            "Requested model: {} · OpenAI Responses · sparse source/preview JPEGs, not video/audio",
                            self.provider_model
                        ));
                        if !compact {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(&self.provider_model)
                                    .monospace()
                                    .size(11.5)
                                    .color(theme::muted()),
                            );
                        }
                    });
                });
                if matches!(self.provider_model.as_str(), video_agent::vision::LEGACY_MODEL | "gpt-4.1-mini") {
                    ui.label(RichText::new("Legacy snapshot is deprecated; scheduled shutdown 2027-01-14. Configure and validate a replacement before then.").small().color(theme::warning()));
                }
            });
    }

    /// Numbered workflow steps; later steps unlock once a task exists.
    fn stepper(&mut self, ui: &mut egui::Ui, compact: bool) {
        let steps = if compact {
            [
                (Page::Sources, "Sources"),
                (Page::Observe, "Frames"),
                (Page::Edit, "Review"),
                (Page::Result, "Output"),
            ]
        } else {
            [
                (Page::Sources, "Sources & intent"),
                (Page::Observe, "Observed frames"),
                (Page::Edit, "Human review"),
                (Page::Result, "Verified output"),
            ]
        };
        let current = steps
            .iter()
            .position(|(page, _)| *page == self.page)
            .unwrap_or(0);
        ui.spacing_mut().item_spacing.x = 0.0;
        for (index, (page, label)) in steps.iter().enumerate() {
            if index > 0 {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                ui.painter().line_segment(
                    [
                        egui::pos2(rect.left() + 4.0, rect.center().y),
                        egui::pos2(rect.right() - 4.0, rect.center().y),
                    ],
                    egui::Stroke::new(
                        1.0_f32,
                        if index <= current {
                            theme::accent_line()
                        } else {
                            theme::line()
                        },
                    ),
                );
            }
            let available = *page == Page::Sources || self.task.is_some();
            let selected = index == current;
            let font = theme::semibold(13.0);
            let width = ui.fonts(|f| {
                f.layout_no_wrap((*label).into(), font.clone(), theme::text())
                    .size()
                    .x
            }) + 40.0;
            let sense = if available {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            };
            let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 32.0), sense);
            let painter = ui.painter();
            if selected {
                painter.rect_filled(rect, 16.0, theme::accent_soft());
            } else if response.hovered() && available {
                painter.rect_filled(rect, 16.0, theme::hover());
            }
            let center = egui::pos2(rect.left() + 16.0, rect.center().y);
            let (fill, stroke, number) = if selected {
                (
                    theme::accent_solid(),
                    theme::accent_solid(),
                    egui::Color32::WHITE,
                )
            } else if index < current {
                (theme::accent_soft(), theme::accent_line(), theme::accent())
            } else if available {
                (theme::surface(), theme::line_strong(), theme::text_2())
            } else {
                (theme::surface(), theme::line(), theme::faint())
            };
            painter.circle(center, 10.0, fill, egui::Stroke::new(1.0_f32, stroke));
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                (index + 1).to_string(),
                theme::semibold(11.0),
                number,
            );
            painter.text(
                egui::pos2(rect.left() + 32.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                *label,
                font,
                if selected {
                    theme::accent()
                } else if available {
                    theme::text_2()
                } else {
                    theme::faint()
                },
            );
            let response = if available {
                response.on_hover_cursor(egui::CursorIcon::PointingHand)
            } else {
                response.on_hover_text("Create a task first")
            };
            if response.clicked() && available {
                self.page = *page;
            }
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("video_agent_context")
            .resizable(false)
            .exact_width(272.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(theme::bg())
                    .stroke(egui::Stroke::new(1.0_f32, theme::line()))
                    .inner_margin(egui::Margin::symmetric(16.0, 0.0)),
            )
            .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.add_space(18.0);
                theme::overline(ui, "Task");
                if let Some(task) = self.task.as_ref() {
                    let blocked = task.status == TaskStatus::Stale || !has_execution_budget(&task.usage, &task.limits);
                    theme::badge(ui, task_status_label(task), if blocked { Tone::Danger } else { Tone::Accent });
                    ui.label(RichText::new(&task.intent).font(theme::semibold(14.0)).color(theme::text()));
                    ui.label(RichText::new(format!("Target {:.1}s · {} source(s)", task.target_duration_ms as f64 / 1000.0, task.assets.len())).size(12.5).color(theme::muted()));
                    ui.add_space(12.0);
                    theme::overline(ui, "Budget · used / limit");
                    meter(ui, "Frame credits", task.usage.frames_created as f64, task.limits.max_frames as f64, format!("{} / {}", task.usage.frames_created, task.limits.max_frames))
                        .on_hover_text("Includes observation records and charged human-only preview attempts. Cancelled previews can remain charged; this is not the number of JPEGs sent to a model.");
                    meter(ui, "Model attempts", task.usage.model_calls as f64, task.limits.max_model_calls as f64, format!("{} / {}", task.usage.model_calls, task.limits.max_model_calls));
                    let tokens = task.usage.input_tokens + task.usage.output_tokens;
                    meter(ui, "Tokens", tokens as f64, task.limits.max_total_tokens as f64, format!("{} / {}", tokens, task.limits.max_total_tokens));
                    meter(ui, "Time accounted", task.usage.elapsed_ms as f64 / 1000.0, task.limits.max_execution_secs as f64, format!("{:.1}s / {}s", task.usage.elapsed_ms as f64 / 1000.0, task.limits.max_execution_secs));
                    meter(ui, "Est. cost", task.usage.estimated_cost_usd, task.limits.max_estimated_cost_usd, format!("${:.4} / ${:.2}", task.usage.estimated_cost_usd, task.limits.max_estimated_cost_usd));
                    egui::CollapsingHeader::new(RichText::new("How usage is counted").size(12.5).color(theme::text_2()))
                        .id_source("agent_usage_details")
                        .show(ui, |ui| {
                        ui.label(RichText::new(execution_usage_summary(&task.usage)).small().color(theme::muted()));
                        ui.label(RichText::new(frame_worker_usage_summary(&task.usage, task.limits.max_concurrency)).small().color(theme::muted()));
                        ui.label(RichText::new("Attempts include locally stopped requests. Tokens/cost retain unknown reservations after interruption; not-sent records refund them. Accounted tokens are not necessarily provider-reported usage.").small().color(theme::muted()));
                        let reported_input: u64 = task.model_calls.iter().filter(|call| call.provider_response_id.is_some()).map(|call| call.input_tokens).sum();
                        let reported_output: u64 = task.model_calls.iter().filter(|call| call.provider_response_id.is_some()).map(|call| call.output_tokens).sum();
                        ui.label(format!("Provider-reported: {reported_input} input / {reported_output} output tokens"));
                        ui.label(RichText::new("Cost uses configured price estimates, not an invoice or hard billing cap. Set provider account spend limits too.").small().color(theme::muted()));
                        });
                    ui.add_space(10.0);
                    theme::overline(ui, "Sources");
                    for asset in &task.assets {
                        theme::card().inner_margin(12.0).rounding(theme::RADIUS + 2.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal(|ui| {
                                theme::icon_tile(ui, Icon::Video, theme::hue_video(), 26.0);
                                ui.add(egui::Label::new(RichText::new(file_name(&asset.path)).font(theme::semibold(13.0)).color(theme::text())).truncate(true));
                            });
                            ui.label(RichText::new(format!("{} · {}×{} · {}", timecode(asset.duration_ms), asset.width, asset.height, if asset.has_audio { "audio" } else { "no audio" })).size(12.0).color(theme::text_2()));
                            ui.label(RichText::new(format!("SHA-256 {}…", asset.sha256.chars().take(12).collect::<String>())).monospace().size(11.0).color(theme::muted()));
                        });
                    }
                } else {
                    theme::card().inner_margin(14.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("No task opened").font(theme::semibold(13.5)).color(theme::text()));
                        ui.label(RichText::new("Source videos stay read-only. Task data and finished media are saved separately.").size(12.5).color(theme::muted()));
                    });
                }
                ui.add_space(14.0);
                theme::overline(ui, "Recovery");
                ui.label(RichText::new("Open an existing task folder").size(12.5).color(theme::text_2()));
                theme::wide_input(ui, &mut self.resume_path, "/path/to/task-folder");
                ui.add_enabled_ui(self.job.is_none(), |ui| {
                    ui.horizontal(|ui| {
                        if ui.add(theme::secondary_button("Browse…")).clicked() {
                            if let Some(path) = rfd::FileDialog::new().set_title("Choose saved Video Agent task").pick_folder() {
                                self.resume_path = theme::display_path(&path);
                            }
                        }
                        if ui.add_enabled(!self.resume_path.trim().is_empty(), theme::primary_button("Open task")).clicked() {
                            if self.dirty {
                                self.error = Some("Save or discard your unsaved plan edits before opening another task.".into());
                            } else {
                                self.open_workspace(theme::expand_home(self.resume_path.trim()));
                            }
                        }
                    });
                    if self.task_dir.is_some() && ui.add(theme::ghost_button("Reload saved state")).clicked() {
                        if self.dirty {
                            self.error = Some("Save or discard unsaved plan edits first.".into());
                        } else if let Some(path) = self.task_dir.clone() {
                            self.open_workspace(path);
                        }
                    }
                });
                ui.add_space(8.0);
                ui.label(RichText::new("Resume reuses completed sampling and export shards, not an arbitrary encoder position.").small().color(theme::muted()));
                ui.add_space(14.0);
                theme::overline(ui, "Platform");
                ui.label(RichText::new("macOS Apple Silicon is the first validation target. ffmpeg, ffprobe and ffplay must be available in PATH.").small().color(theme::muted()));
            });
        });
    }

    fn sources_page(&mut self, ui: &mut egui::Ui) {
        title(
            ui,
            "Start with footage, not a chat",
            "A bounded visual selection workflow with a real edit plan and a real media export.",
        );
        if self.task.is_some() {
            banner(ui, Tone::Warning, "This task's inputs and intent are immutable. Create a new task below to use different footage or a different request. The existing task remains on disk.");
            ui.add_space(8.0);
        }
        step_section(
            ui,
            1,
            "Choose local videos",
            "One source first; up to 3 files. Originals are never modified.",
            |ui| {
                let mut remove = None;
                for (index, path) in self.inputs.iter().enumerate() {
                    theme::well()
                        .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                theme::icon_tile(ui, Icon::Video, theme::hue_video(), 26.0);
                                ui.label(
                                    RichText::new(file_name(path))
                                        .font(theme::semibold(13.0))
                                        .color(theme::text()),
                                )
                                .on_hover_text(path.display().to_string());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.add(theme::small_button("Remove")).clicked() {
                                            remove = Some(index);
                                        }
                                    },
                                );
                            });
                        });
                }
                if let Some(index) = remove {
                    self.inputs.remove(index);
                }
                ui.horizontal(|ui| {
                    if ui
                        .add(theme::secondary_button("Choose video files…"))
                        .clicked()
                    {
                        if let Some(paths) = rfd::FileDialog::new()
                            .add_filter("Video", &["mp4", "mov", "mkv", "webm", "m4v", "avi"])
                            .pick_files()
                        {
                            for path in paths {
                                if !self.inputs.contains(&path) {
                                    self.inputs.push(path);
                                }
                            }
                        }
                    }
                    let width = (ui.available_width() - 100.0).max(120.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.input_text)
                            .margin(egui::vec2(10.0, 7.0))
                            .hint_text(
                                RichText::new("Or paste an absolute video path")
                                    .color(theme::faint()),
                            )
                            .desired_width(width),
                    );
                    if ui
                        .add_enabled(
                            !self.input_text.trim().is_empty(),
                            theme::secondary_button("Add path"),
                        )
                        .clicked()
                    {
                        let path = PathBuf::from(self.input_text.trim());
                        if !self.inputs.contains(&path) {
                            self.inputs.push(path);
                        }
                        self.input_text.clear();
                    }
                });
            },
        );
        step_section(
            ui,
            2,
            "Describe the selection",
            "What should the cut contain, and roughly how long?",
            |ui| {
                ui.add(egui::TextEdit::multiline(&mut self.intent).desired_rows(3).desired_width(f32::INFINITY).margin(egui::vec2(10.0, 8.0))
                .hint_text(RichText::new("Example: Find ocean views and city night scenes. Suggest a roughly 30-second rough cut; let me review the shots before export.").color(theme::faint())));
                theme::field(ui, "Target length", |ui| {
                    ui.add(
                        egui::DragValue::new(&mut self.target_seconds)
                            .clamp_range(1..=120)
                            .suffix(" s"),
                    );
                });
            },
        );
        step_section(ui, 3, "Save task data outside the source", "A unique task subfolder stores source fingerprints, sampled JPEGs, decisions, manual edits and verified outputs. It may contain private data: do not commit it.", |ui| {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 140.0).max(120.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.parent)
                        .margin(egui::vec2(10.0, 7.0))
                        .hint_text(RichText::new("Choose a private workspace parent folder").color(theme::faint()))
                        .desired_width(width),
                );
                if ui.add(theme::secondary_button("Choose folder…")).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title("Task data parent directory")
                        .pick_folder()
                    {
                        self.parent = path.display().to_string();
                    }
                }
            });
        });
        egui::CollapsingHeader::new(RichText::new("Observation and execution budgets").font(theme::semibold(13.5)).color(theme::text_2())).show(ui, |ui| {
            ui.label(RichText::new("Saved when creating a new task. These controls do not change an already opened task's limits.").small().color(theme::muted()));
            egui::Grid::new("agent_budget_grid").num_columns(2).spacing([18.0, 8.0]).show(ui, |ui| {
                budget_row(ui, "Initial frames (total)", &mut self.limits.initial_frames, 1..=60);
                budget_row(ui, "Maximum frames (total)", &mut self.limits.max_frames, 1..=120);
                budget_row(ui, "Maximum model calls", &mut self.limits.max_model_calls, 1..=12);
                budget_row(ui, "Output tokens / call", &mut self.limits.max_output_tokens, 256..=8000);
                budget_row_u64(ui, "Total token budget", &mut self.limits.max_total_tokens, 1000..=500_000);
                ui.label("Estimated cost cap (USD)");
                ui.add(egui::DragValue::new(&mut self.limits.max_estimated_cost_usd).speed(0.01).clamp_range(0.01..=20.0)); ui.end_row();
                budget_row_u64(ui, "Execution budget (seconds)", &mut self.limits.max_execution_secs, 1..=3600);
                budget_row_u64(ui, "Process timeout (seconds)", &mut self.limits.process_timeout_secs, 1..=600);
                budget_row_u64(ui, "Model timeout (seconds)", &mut self.limits.model_timeout_secs, 1..=180);
                ui.label("Simultaneous frame extractions");
                ui.add(egui::DragValue::new(&mut self.limits.max_concurrency).clamp_range(1..=4)); ui.end_row();
            });
            ui.label(RichText::new("The worker limit controls local storyboard and follow-up frame extraction. Model requests, confirmation and export stay sequential. Sparse samples do not establish full video, event or audio understanding.").small().color(theme::muted()));
        });
        ui.add_space(12.0);
        let limits_error = video_agent::store::validate_limits(&self.limits).err();
        if let Some(error) = &limits_error {
            ui.label(RichText::new(format!("Adjust the budgets before creating a task: {error}. Each timeout must fit the execution budget; initial frames must fit the frame cap.")).color(theme::danger()));
        }
        let valid = !self.inputs.is_empty()
            && self.inputs.len() <= 3
            && !self.intent.trim().is_empty()
            && !self.parent.trim().is_empty()
            && limits_error.is_none();
        if ui
            .add_enabled(
                valid && self.job.is_none() && !self.dirty,
                theme::primary_button("Create task & inspect sources")
                    .min_size(egui::vec2(220.0, 40.0)),
            )
            .clicked()
        {
            let parent = PathBuf::from(self.parent.trim());
            let inputs = self.inputs.clone();
            let intent = self.intent.trim().to_string();
            let duration = self.target_seconds * 1000;
            let limits = self.limits.clone();
            self.start_job(
                "Fingerprinting and inspecting local sources",
                move |cancel| {
                    cancel.check().map_err(|e| e.to_string())?;
                    let workspace = Workspace::create_with_cancel(
                        &parent, &inputs, intent, duration, limits, &cancel,
                    )
                    .map_err(|e| e.to_string())?;
                    let task =
                        Workspace::snapshot(workspace.task_dir()).map_err(|e| e.to_string())?;
                    Ok(JobResult::Task(
                        workspace.task_dir().to_path_buf(),
                        Box::new(task),
                    ))
                },
            );
        }
        if self.inputs.len() > 3 {
            ui.colored_label(
                theme::danger(),
                "This release accepts at most 3 source videos.",
            );
        }
    }

    fn speech_panel(&mut self, ui: &mut egui::Ui, task: &Task) {
        card(ui, |ui| {
            ui.label(
                RichText::new("Speech transcript · local")
                    .strong()
                    .color(theme::accent()),
            );
            ui.label("Speech is recognized on this computer by whisper.cpp. Audio is never uploaded. Transcript text reaches the vision model only if you grant the cloud consent below, whose wording names it.");
            let locked = task.transcription.is_some();
            ui.horizontal_wrapped(|ui| {
                ui.label("Model");
                let current = ModelSpec::find(self.speech_model).ok();
                ui.add_enabled_ui(!locked && self.job.is_none(), |ui| {
                    egui::ComboBox::from_id_source("agent_speech_model")
                        .selected_text(current.map_or("unknown".into(), |m| {
                            format!("{} · {}", m.id, m.size_label())
                        }))
                        .show_ui(ui, |ui| {
                            for model in transcript::MODELS {
                                let present = transcript::model_state(model) == ModelState::Present;
                                let label = format!(
                                    "{} · {} · {}{}",
                                    model.id,
                                    model.language_label(),
                                    model.size_label(),
                                    if present { " · downloaded" } else { "" }
                                );
                                if ui
                                    .selectable_value(&mut self.speech_model, model.id, label)
                                    .changed()
                                {
                                    self.download_consent = false;
                                }
                            }
                        });
                });
                if current.is_some_and(|m| !m.english_only) {
                    ui.label("Language");
                    ui.add_enabled(
                        !locked,
                        egui::TextEdit::singleline(&mut self.speech_language).desired_width(48.0),
                    );
                }
                if locked {
                    ui.label(
                        RichText::new("Fixed for this task so every source uses the same engine.")
                            .small()
                            .color(theme::muted()),
                    );
                }
            });
            let Ok(spec) = ModelSpec::find(self.speech_model) else {
                return;
            };
            let state = transcript::model_state(spec);
            match state {
                ModelState::Present => {}
                ModelState::Unexpected => {
                    ui.label(RichText::new(format!("A file with an unexpected size is at the {} model location. It is not used or replaced; remove it to download again.", spec.id)).color(theme::danger()));
                }
                ModelState::Missing => {
                    let downloading = self
                        .job
                        .as_ref()
                        .is_some_and(|job| job.label.starts_with("Downloading"));
                    ui.add_enabled(
                        self.job.is_none(),
                        theme::Checkbox::new(
                            &mut self.download_consent,
                            format!(
                                "Download {} ({}, {} bytes) from huggingface.co, check its SHA-256 and keep it in this app's data folder.",
                                spec.file_name,
                                spec.size_label(),
                                spec.size_bytes
                            ),
                        ),
                    );
                    if downloading {
                        let done = self.download_progress.load(Ordering::Relaxed);
                        ui.add(
                            egui::ProgressBar::new(done as f32 / spec.size_bytes as f32)
                                .text(format!("{:.1} / {}", done as f64 / 1e6, spec.size_label())),
                        );
                    }
                    if ui
                        .add_enabled(
                            self.job.is_none() && self.download_consent,
                            egui::Button::new(format!("Download {} model", spec.id)),
                        )
                        .clicked()
                    {
                        let progress = self.download_progress.clone();
                        progress.store(0, Ordering::Relaxed);
                        let consent = transcript::DownloadConsent::for_model(spec);
                        self.start_job(
                            &format!("Downloading speech model {}", spec.id),
                            move |cancel| {
                                let path = transcript::download_model(
                                    spec,
                                    &consent,
                                    &cancel,
                                    &|done, _| {
                                        progress.store(done, Ordering::Relaxed);
                                    },
                                )
                                .map_err(|e| e.to_string())?;
                                Ok(JobResult::ModelReady(format!(
                                    "Speech model {} downloaded and SHA-256 verified: {}",
                                    spec.id,
                                    theme::display_path(&path)
                                )))
                            },
                        );
                    }
                }
            }
            if !self.whisper_found {
                ui.label(RichText::new("whisper-cli was not found. Install whisper.cpp (for example `brew install whisper-cpp`) or set VIDEO_AGENT_WHISPER_CLI to its absolute path, then reload.").color(theme::warning()));
            }
            let audio_sources = task.assets.iter().filter(|a| a.has_audio).count();
            let done = task.transcription.as_ref().map_or(0, |t| t.records.len());
            let complete = done == task.assets.len();
            let enabled = self.can_run_task()
                && self.whisper_found
                && state == ModelState::Present
                && task.status != TaskStatus::Stale
                && !complete;
            let label = if done == 0 {
                "Transcribe speech locally".to_string()
            } else if complete {
                "Transcripts complete".to_string()
            } else {
                format!(
                    "Resume transcription ({done}/{} sources done)",
                    task.assets.len()
                )
            };
            ui.horizontal(|ui| {
                if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                    let model = spec.id;
                    let language = self.speech_language.clone();
                    self.workspace_job(
                        "Transcribing speech locally (whisper.cpp)",
                        move |workspace, cancel| {
                            let engine = WhisperCli::locate(model, Some(&language), &cancel)?;
                            workspace.transcribe(&engine, &cancel)
                        },
                    );
                }
                ui.label(
                    RichText::new(format!(
                        "{audio_sources} of {} source(s) have audio",
                        task.assets.len()
                    ))
                    .small()
                    .color(theme::muted()),
                );
            });
            if let Some(error) = &self.transcript_error {
                ui.label(
                    RichText::new(format!(
                        "Saved transcript failed verification and is not used: {error}"
                    ))
                    .color(theme::danger()),
                );
            }
            for record in task.transcription.iter().flat_map(|t| &t.records) {
                let name = task
                    .assets
                    .iter()
                    .find(|a| a.id == record.source_id)
                    .map_or(record.source_id.clone(), |a| file_name(&a.path));
                let detail = match record.status {
                    TranscriptStatus::NoAudio => "no audio stream".to_string(),
                    TranscriptStatus::Complete => format!(
                        "{} word unit(s) · {} timing",
                        record.word_count,
                        match record.granularity {
                            Some(TimestampGranularity::Word) => "word-level",
                            _ => "segment-level",
                        }
                    ),
                };
                ui.label(RichText::new(format!("{name} · {detail}")).small().strong());
            }
            if let Some(engine) = task.transcription.as_ref().map(|t| &t.engine) {
                ui.label(
                    RichText::new(format!(
                        "{} {} · model {} · language {}",
                        engine.backend,
                        engine.version.as_deref().unwrap_or(""),
                        engine.model_id,
                        engine.language
                    ))
                    .small()
                    .color(theme::muted()),
                );
            }
            for transcript in &self.transcripts {
                let name = task
                    .assets
                    .iter()
                    .find(|a| a.id == transcript.source_id)
                    .map_or(transcript.source_id.clone(), |a| file_name(&a.path));
                egui::CollapsingHeader::new(format!("Transcript · {name}"))
                    .id_source(("agent_transcript", &transcript.source_id))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(220.0)
                            .id_source(("agent_transcript_scroll", &transcript.source_id))
                            .show(ui, |ui| {
                                for segment in &transcript.segments {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(timecode(segment.start_ms))
                                                .small()
                                                .monospace()
                                                .color(theme::muted()),
                                        );
                                        ui.label(&segment.text);
                                    });
                                }
                                if transcript.segments.is_empty() {
                                    ui.label(
                                        RichText::new("No speech was recognized.")
                                            .color(theme::muted()),
                                    );
                                }
                            });
                    });
            }
        });
    }

    fn observe_page(&mut self, ui: &mut egui::Ui) {
        let Some(task) = self.task.clone() else {
            return;
        };
        title(ui, "Observed frames, explicit evidence", "All saved observations remain here. Each model request receives at most 16 time-distributed samples across observed sources; its history lists the exact image IDs sent. Unsent frames are not evidence for that request.");
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.can_run_task() && task.status != TaskStatus::Stale,
                    egui::Button::new(if task.samples.is_empty() {
                        "Generate initial storyboard"
                    } else {
                        "Resume / reuse sampling"
                    }),
                )
                .clicked()
            {
                self.workspace_job("Sampling source frames locally", |workspace, cancel| {
                    workspace.sample(&cancel)
                });
            }
            ui.label(format!(
                "{} sampled frame(s) · maximum {}",
                task.samples.len(),
                task.limits.max_frames
            ));
        });
        ui.add_space(8.0);
        self.speech_panel(ui, &task);
        ui.add_space(8.0);
        card(ui, |ui| {
            ui.label(
                RichText::new("Cloud boundary")
                    .strong()
                    .color(theme::accent()),
            );
            ui.label("OpenAI receives your request, opaque source IDs, source durations, sample timestamps, the sampled JPEG images and, once transcribed, the text and word timestamps of this task's local speech transcripts. It may request additional samples within this task's frame and call caps. Original video files, source audio and local paths are not uploaded.");
            if task.cloud_consent && !task.consent_covers_transcript {
                ui.label(RichText::new("Your saved consent predates transcript sharing and covers frames only. Untick and tick again to include transcript text.").small().color(theme::warning()));
            }
            let changed = ui
                .add_enabled(
                    self.can_run_task(),
                    theme::Checkbox::new(
                        &mut self.consent,
                        "I am allowed to share these sampled images, this task's transcript text and this request with OpenAI.",
                    ),
                )
                .changed();
            if changed {
                let consent = self.consent;
                self.workspace_job("Saving cloud consent", move |workspace, cancel| {
                    workspace.set_consent_with_cancel(consent, &cancel)
                });
            }
            if let Some(error) = self.provider_error.as_ref() {
                ui.label(
                    RichText::new(format!("Vision configuration error: {error}"))
                        .color(theme::danger()),
                );
            } else if !self.provider_ready {
                ui.label(RichText::new("New vision requests are unavailable: no local API credential is configured. Use OPENAI_API_KEY, VIDEO_AGENT_API_KEY or a private VIDEO_AGENT_CONFIG file outside Git. Never paste a key into this app, task files or the repository.").color(theme::warning()));
            }
            if ui
                .add_enabled(
                    self.job.is_none(),
                    egui::Button::new("Reload local model configuration"),
                )
                .clicked()
            {
                self.refresh_provider();
            }
            let saved_decision = task
                .model_calls
                .iter()
                .any(|call| call.status == "received" && call.decision.is_some());
            let enabled = self.can_run_task()
                && self.provider_error.is_none()
                && (self.provider_ready || saved_decision)
                && task.cloud_consent
                && !task.samples.is_empty()
                && task.status != TaskStatus::Stale
                && !self.dirty;
            if ui
                .add_enabled(
                    enabled,
                    theme::primary_button(if saved_decision {
                        "Resume saved model decision"
                    } else {
                        "Ask vision model to observe & select"
                    }),
                )
                .clicked()
            {
                self.workspace_job(
                    if saved_decision {
                        "Resuming the persisted model decision"
                    } else {
                        "Real OpenAI vision selection (bounded observations)"
                    },
                    |workspace, cancel| {
                        let limits = workspace.load_with_cancel(&cancel)?.limits;
                        let provider = OpenAiVision::from_env(&limits)?;
                        workspace.analyze(&provider, &cancel)
                    },
                );
            }
            if saved_decision {
                ui.label(RichText::new("A previously received decision can resume without another model call. Further requests still require credentials and stay within the remaining budgets.").small().color(theme::muted()));
            }
            ui.label(RichText::new("Model decisions are proposals, not exports. No model can execute shell commands or approve an edit plan.").small().color(theme::muted()));
        });
        ui.add_space(10.0);
        if task.samples.is_empty() {
            ui.label(RichText::new("No frames have been observed yet. Generate the storyboard before requesting visual selection.").color(theme::muted()));
        } else {
            // Fill the row: as many ~200 px tiles as fit, stretched evenly.
            let gap = 12.0;
            let available = ui.available_width();
            let columns = (((available + gap) / (200.0 + gap)).floor() as usize).clamp(1, 5);
            let tile = ((available - gap * (columns - 1) as f32) / columns as f32).floor();
            egui::Grid::new("agent_storyboard")
                .num_columns(columns)
                .spacing([gap, 16.0])
                .show(ui, |ui| {
                    for (index, sample) in task.samples.iter().enumerate() {
                        ui.vertical(|ui| {
                            ui.set_width(tile);
                            self.image(
                                ui,
                                &sample.image_path,
                                egui::vec2(tile, (tile * 9.0 / 16.0).round()),
                            );
                            let source = task.assets.iter().find(|a| a.id == sample.source_id);
                            ui.label(
                                RichText::new(format!(
                                    "{} · {}",
                                    source
                                        .map(|a| file_name(&a.path))
                                        .unwrap_or_else(|| sample.source_id.clone()),
                                    timecode(sample.time_ms)
                                ))
                                .small()
                                .strong(),
                            );
                            ui.label(
                                RichText::new(format!("Evidence {}", sample.id))
                                    .small()
                                    .color(theme::muted()),
                            );
                        });
                        if (index + 1) % columns == 0 {
                            ui.end_row();
                        }
                    }
                });
        }
        ui.add_space(14.0);
        egui::CollapsingHeader::new("Manual workflow (not AI selection)").show(ui, |ui| {
            ui.label("You may create and adjust a manual draft to validate preview, approval, export and recovery without credentials. This does not validate visual understanding and is never labelled as model output.");
            if ui.add_enabled(self.can_run_task() && !task.samples.is_empty() && task.status != TaskStatus::Stale && !self.dirty, egui::Button::new("Create manual draft — no AI")).clicked() {
                self.workspace_job("Creating explicitly manual draft", |workspace, cancel| workspace.manual_draft_with_cancel(&cancel));
            }
        });
        self.audit_trail(ui, &task);
    }

    /// Probe a source's frame grid once per source digest (bounded ffprobe).
    fn frame_grid(&mut self, asset: &video_agent::Asset, task: &Task) -> Result<FrameGrid, String> {
        self.frame_grids
            .entry(asset.sha256.clone())
            .or_insert_with(|| {
                FrameGrid::probe(
                    asset,
                    &CancelToken::default(),
                    Duration::from_secs(task.limits.process_timeout_secs.min(15)),
                )
                .map_err(|error| error.to_string())
            })
            .clone()
    }

    /// Apply a transcript-panel action to the draft. Returns true when the
    /// draft changed; saving it later revokes any approval.
    fn apply_text_action(
        &mut self,
        task: &Task,
        plan: &mut EditPlan,
        index: usize,
        action: TextAction,
    ) -> bool {
        let Some(clip) = plan.clips.get(index).cloned() else {
            return false;
        };
        let (first, last, keep) = match action {
            TextAction::Select { word, extend } => {
                self.word_selection = Some(match self.word_selection {
                    Some((anchor, _)) if extend => (anchor.min(word), anchor.max(word)),
                    _ => (word, word),
                });
                self.text_cut_message = None;
                return false;
            }
            TextAction::Clear => {
                self.word_selection = None;
                self.text_cut_message = None;
                return false;
            }
            TextAction::Keep { first, last } => (first, last, true),
            TextAction::Delete { first, last } => (first, last, false),
        };
        let Some(transcript) = self
            .transcripts
            .iter()
            .find(|t| t.source_id == clip.source_id)
            .cloned()
        else {
            return false;
        };
        let Some(asset) = task.assets.iter().find(|a| a.id == clip.source_id) else {
            return false;
        };
        let grid = match self.frame_grid(asset, task) {
            Ok(grid) => grid,
            Err(error) => {
                self.text_cut_message = Some(format!("Cannot read the source frame rate: {error}"));
                return false;
            }
        };
        let result = if keep {
            text_cut::keep_words(plan, &clip.id, &transcript, grid, first, last, &task.limits)
        } else {
            text_cut::delete_words(plan, &clip.id, &transcript, grid, first, last)
        };
        match result {
            Ok(cut) => {
                self.word_selection = None;
                self.text_cut_message = Some(match cut.split_clip_id {
                    Some(id) => format!(
                        "Split: this clip now ends at {}; the rest is the new clip {id}. Save to keep it.",
                        timecode(cut.end_ms)
                    ),
                    None => format!(
                        "In/out set to {} → {} on the source frame grid. Save to keep it.",
                        timecode(cut.start_ms),
                        timecode(cut.end_ms)
                    ),
                });
                true
            }
            Err(error) => {
                self.text_cut_message = Some(error.to_string());
                false
            }
        }
    }

    fn edit_page(&mut self, ui: &mut egui::Ui) {
        let Some(task) = self.task.clone() else {
            return;
        };
        title(ui, "Your cut. Your decision.", "Play each clip as it will export, adjust boundaries, order, framing and captions, then confirm this exact saved revision.");
        let Some(mut plan) = self.draft.clone() else {
            ui.label("There is no edit plan yet. Generate observations and ask the model to select, or explicitly create a manual draft.");
            if ui.button("Go to observed frames").clicked() {
                self.page = Page::Observe;
            }
            return;
        };
        let model_proposal = plan_has_model_origin(&task);
        if model_proposal {
            banner(
                ui,
                Tone::Accent,
                "Origin: real model proposal. Human modifications are labelled per clip.",
            );
        } else if video_agent::smart_feedback::is_adopted_model_plan(&task) {
            banner(ui, Tone::Warning, "Origin: simulated review provider — not a real model. No semantic-quality claim is established.");
        } else {
            banner(ui, Tone::Warning, "MANUAL / UNVERIFIED DRAFT · No real AI semantic selection has been verified for this plan.");
        }
        ui.label(&plan.summary);
        let total = plan
            .clips
            .iter()
            .map(|c| c.end_ms.saturating_sub(c.start_ms))
            .sum::<u64>();
        ui.label(format!(
            "Revision {} · {} clips · {:.2}s selected / {:.1}s requested",
            plan.revision,
            plan.clips.len(),
            total as f64 / 1000.0,
            task.target_duration_ms as f64 / 1000.0
        ));
        ui.label(RichText::new(format!("Per-clip cap: {:.1}s · total output cap: {:.1}s · boundaries are revalidated before export", task.limits.max_clip_ms as f64 / 1000.0, task.limits.max_output_ms as f64 / 1000.0)).small().color(theme::muted()));
        ui.add_space(8.0);
        let mut changed = false;
        let mut delete = None;
        let mut swap = None;
        let mut play = None;
        let mut toggle_text: Option<String> = None;
        let mut text_action: Option<(usize, TextAction)> = None;
        for index in 0..plan.clips.len() {
            let clip = &mut plan.clips[index];
            let source = task.assets.iter().find(|asset| asset.id == clip.source_id);
            let quote = video_agent::workflow::cited_quote(&task, &self.transcripts, clip);
            let has_transcript = self
                .transcripts
                .iter()
                .any(|t| t.source_id == clip.source_id);
            let text_open =
                has_transcript && self.text_cut_clip.as_deref() == Some(clip.id.as_str());
            let text_panel = if text_open {
                let grid = source.map(|asset| self.frame_grid(asset, &task));
                self.transcripts
                    .iter()
                    .find(|t| t.source_id == clip.source_id)
                    .cloned()
                    .map(|t| (t, grid))
            } else {
                None
            };
            let selection = self.word_selection;
            let text_message = self.text_cut_message.clone();
            ui.push_id(clip.id.clone(), |ui| {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{:02}   {}",
                                index + 1,
                                source
                                    .map(|a| file_name(&a.path))
                                    .unwrap_or_else(|| clip.source_id.clone())
                            ))
                            .strong()
                            .size(16.0),
                        );
                        if clip.human_modified {
                            ui.label(RichText::new("HUMAN EDIT").small().color(theme::warning()));
                        }
                        if ui
                            .add_enabled(self.can_run_task(), egui::Button::new("Play clip"))
                            .clicked()
                        {
                            play = Some(clip.clone());
                        }
                    });
                    ui.horizontal(|ui| {
                        if let Some(sample) = clip
                            .evidence_ids
                            .iter()
                            .find_map(|id| task.samples.iter().find(|s| s.id == *id))
                        {
                            self.image(ui, &sample.image_path, egui::vec2(190.0, 110.0));
                        }
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("Selection reason")
                                    .small()
                                    .strong()
                                    .color(theme::muted()),
                            );
                            ui.label(&clip.reason);
                            match &quote {
                                Some(Ok(quote)) => {
                                    ui.label(
                                        RichText::new(format!(
                                            "Says “{}”",
                                            shorten(&quote.text, 400)
                                        ))
                                        .italics(),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "Cited transcript words {}–{} · {} → {} · local speech recognition, may contain errors",
                                            quote.first_word,
                                            quote.last_word,
                                            timecode(quote.start_ms),
                                            timecode(quote.end_ms)
                                        ))
                                        .small()
                                        .color(theme::muted()),
                                    );
                                    if !quote.inside_clip {
                                        ui.label(
                                            RichText::new("Some cited words now fall outside this clip's in/out points.")
                                                .small()
                                                .color(theme::warning()),
                                        );
                                    }
                                }
                                Some(Err(problem)) => {
                                    ui.label(
                                        RichText::new(format!("Cited quote unavailable: {problem}. Re-run transcription."))
                                            .small()
                                            .color(theme::warning()),
                                    );
                                }
                                None => {}
                            }
                            ui.label(
                                RichText::new(format!("Uncertainty: {}", clip.uncertainty))
                                    .small()
                                    .color(theme::warning()),
                            );
                            let evidence = clip
                                .evidence_ids
                                .iter()
                                .map(|id| {
                                    task.samples
                                        .iter()
                                        .find(|s| s.id == *id)
                                        .map(|s| format!("{id} @ {}", timecode(s.time_ms)))
                                        .unwrap_or_else(|| format!("{id} (missing)"))
                                })
                                .collect::<Vec<_>>()
                                .join(", ");
                            ui.label(
                                RichText::new(format!("Observed evidence: {evidence}"))
                                    .small()
                                    .color(theme::muted()),
                            );
                        });
                    });
                    ui.add_enabled_ui(self.can_run_task(), |ui| {
                        ui.horizontal(|ui| {
                            let mut start = clip.start_ms as f64 / 1000.0;
                            let mut end = clip.end_ms as f64 / 1000.0;
                            let max = source.map(|s| s.duration_ms as f64 / 1000.0).unwrap_or(end);
                            ui.label("In (s)");
                            let start_changed = ui
                                .add(
                                    egui::DragValue::new(&mut start)
                                        .speed(0.1)
                                        .max_decimals(3)
                                        .clamp_range(0.0..=max),
                                )
                                .changed();
                            ui.label("Out (s)");
                            let end_changed = ui
                                .add(
                                    egui::DragValue::new(&mut end)
                                        .speed(0.1)
                                        .max_decimals(3)
                                        .clamp_range(0.0..=max),
                                )
                                .changed();
                            if start_changed || end_changed {
                                if let (Some(start), Some(end)) =
                                    (seconds_to_ms(start), seconds_to_ms(end))
                                {
                                    clip.start_ms = start;
                                    clip.end_ms = end;
                                    clip.human_modified = true;
                                    changed = true;
                                }
                            }
                            if clip.end_ms <= clip.start_ms {
                                ui.colored_label(theme::danger(), "Out must follow in");
                            }
                            ui.label(format!(
                                "{} → {}",
                                timecode(clip.start_ms),
                                timecode(clip.end_ms)
                            ));
                        });
                        if has_transcript
                            && ui
                                .add_enabled(
                                    self.can_run_task(),
                                    egui::SelectableLabel::new(text_open, "Cut by text"),
                                )
                                .clicked()
                        {
                            toggle_text = Some(clip.id.clone());
                        }
                        if let Some((transcript, grid)) = &text_panel {
                            if let Some(action) = text_cut_panel(
                                ui,
                                transcript,
                                clip,
                                grid.as_ref(),
                                selection,
                                text_message.as_deref(),
                            ) {
                                text_action = Some((index, action));
                            }
                        }
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(index > 0, egui::Button::new("Move earlier"))
                                .clicked()
                            {
                                swap = Some((index, index - 1));
                            }
                            if ui
                                .add_enabled(
                                    index + 1 < task_plan_len(&self.draft),
                                    egui::Button::new("Move later"),
                                )
                                .clicked()
                            {
                                swap = Some((index, index + 1));
                            }
                            if ui.button("Reject / delete clip").clicked() {
                                delete = Some(index);
                            }
                        });
                    });
                });
            });
            ui.add_space(8.0);
        }
        if let Some(id) = toggle_text {
            self.text_cut_clip = (self.text_cut_clip.as_deref() != Some(id.as_str())).then_some(id);
            self.word_selection = None;
            self.text_cut_message = None;
        }
        if let Some((index, action)) = text_action {
            changed |= self.apply_text_action(&task, &mut plan, index, action);
        }
        if let Some(index) = delete {
            plan.clips.remove(index);
            changed = true;
        }
        if let Some((a, b)) = swap {
            plan.clips.swap(a, b);
            plan.clips[a].human_modified = true;
            plan.clips[b].human_modified = true;
            changed = true;
        }
        if let Some(clip) = play {
            self.play_clip(clip);
        }
        ui.add_space(4.0);
        ui.add_enabled_ui(self.can_run_task(), |ui| {
            ui.horizontal(|ui| {
                ui.label("Output audio");
                changed |= theme::radio_value(
                    ui,
                    &mut plan.audio_policy,
                    AudioPolicy::PreserveWithSilence,
                    "Keep source audio / silence for silent sources",
                )
                .changed();
                changed |=
                    theme::radio_value(ui, &mut plan.audio_policy, AudioPolicy::Mute, "Mute")
                        .changed();
            });
        });
        ui.label(RichText::new("Audio is not analyzed by the vision model. Export normalizes to AAC stereo when keeping audio and inserts silence where a source has none.").small().color(theme::muted()));
        ui.add_space(6.0);
        ui.add_enabled_ui(self.can_run_task(), |ui| {
            changed |= self.output_settings(ui, &task, &mut plan);
        });
        self.source_preview(ui, &task, &mut plan, &mut changed);
        if changed {
            self.dirty = true;
        }
        self.draft = Some(plan.clone());
        ui.add_space(12.0);
        card(ui, |ui| {
            if self.dirty {
                ui.label(
                    RichText::new(
                        "UNSAVED EDITS · Previous confirmation is not valid for this draft.",
                    )
                    .color(theme::warning()),
                );
            } else if let Some(approval) = task
                .approval
                .as_ref()
                .filter(|_| approval_matches_saved_plan(&task))
            {
                ui.label(
                    RichText::new(format!(
                        "Confirmed revision {} · digest {}…",
                        approval.revision,
                        approval.plan_digest.chars().take(16).collect::<String>()
                    ))
                    .color(theme::accent()),
                );
            } else {
                banner(
                    ui,
                    Tone::Warning,
                    "Not confirmed. Export is locked until you approve the saved plan.",
                );
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.can_run_task() && self.dirty,
                        egui::Button::new("Save edits · revoke old confirmation"),
                    )
                    .clicked()
                {
                    self.workspace_job(
                        "Validating and saving human edits",
                        move |workspace, cancel| workspace.save_plan_with_cancel(plan, &cancel),
                    );
                }
                if ui
                    .add_enabled(
                        self.job.is_none() && self.dirty,
                        egui::Button::new("Discard unsaved edits"),
                    )
                    .clicked()
                {
                    self.draft = task.plan.clone();
                    self.dirty = false;
                }
                let approvable = self.can_run_task()
                    && !self.dirty
                    && !task.plan.as_ref().is_none_or(|p| p.clips.is_empty())
                    && task.status != TaskStatus::Stale;
                if ui
                    .add_enabled(
                        approvable,
                        egui::Button::new("Confirm this saved edit plan"),
                    )
                    .clicked()
                {
                    match self
                        .draft
                        .as_ref()
                        .map(|plan| video_agent::workflow::plan_digest(&task, plan))
                    {
                        Some(Ok(expected_digest)) => self.workspace_job(
                            "Binding approval to the exact edit plan",
                            move |workspace, cancel| {
                                workspace.approve_with_cancel(&expected_digest, &cancel)
                            },
                        ),
                        Some(Err(error)) => self.error = Some(error.to_string()),
                        None => self.error = Some("No rendered plan to confirm.".into()),
                    }
                }
            });
            ui.add_space(4.0);
            let approved = approval_matches_saved_plan(&task);
            if ui
                .add_enabled(
                    self.can_run_task()
                        && !self.dirty
                        && approved
                        && task.status != TaskStatus::Stale,
                    theme::primary_button("Export confirmed cut").min_size(egui::vec2(200.0, 40.0)),
                )
                .clicked()
            {
                self.workspace_job(
                    "Exporting validated media · completed shards are recoverable",
                    |workspace, cancel| workspace.export(&cancel),
                );
            }
            ui.label(RichText::new("Export writes a separate MP4, checks duration/streams and decodes it before reporting success. Original media is read-only; existing output is not silently overwritten.").small().color(theme::muted()));
        });
        self.audit_trail(ui, &task);
    }

    /// Frame, fit and captions for the deliverable. They are part of the
    /// plan, so changing them needs a new confirmation, and clip previews
    /// render them exactly as export will.
    fn output_settings(&mut self, ui: &mut egui::Ui, task: &Task, plan: &mut EditPlan) -> bool {
        use video_agent::render::{parse_captions, CaptionTrack, Fit, Frame};
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("Frame");
            for frame in Frame::ALL {
                changed |=
                    theme::radio_value(ui, &mut plan.output.frame, frame, frame.label()).changed();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Fit");
            for fit in Fit::ALL {
                changed |= theme::radio_value(ui, &mut plan.output.fit, fit, fit.label()).changed();
            }
        });
        for asset in &task.assets {
            let name = asset
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| asset.id.clone());
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Captions for {name}"));
                if let Some(index) = plan
                    .output
                    .captions
                    .iter()
                    .position(|t| t.source_id == asset.id)
                {
                    let track = &plan.output.captions[index];
                    ui.label(
                        RichText::new(format!("{} · {} captions", track.label, track.lines.len()))
                            .color(theme::muted()),
                    );
                    if ui.small_button("Remove").clicked() {
                        plan.output.captions.remove(index);
                        changed = true;
                    }
                } else if ui.small_button("Add subtitle file…").clicked() {
                    if let Some(file) = rfd::FileDialog::new()
                        .add_filter("Subtitles", &["srt", "vtt"])
                        .pick_file()
                    {
                        let label = file
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        // Bounded read: subtitle files are text, and a cut
                        // of at most 10,000 captions fits well within 8 MB.
                        let read = std::fs::metadata(&file)
                            .map_err(|e| e.to_string())
                            .and_then(|meta| {
                                if meta.len() > 8 * 1024 * 1024 {
                                    Err("Subtitle file is larger than 8 MB".into())
                                } else {
                                    std::fs::read(&file).map_err(|e| e.to_string())
                                }
                            })
                            .and_then(|bytes| {
                                String::from_utf8(bytes)
                                    .map_err(|_| "Subtitle file is not UTF-8 text".to_string())
                            })
                            .and_then(|text| parse_captions(&text).map_err(|e| e.to_string()));
                        match read {
                            Ok(lines) => {
                                plan.output.captions.push(CaptionTrack {
                                    source_id: asset.id.clone(),
                                    label: label.chars().take(200).collect(),
                                    lines,
                                });
                                changed = true;
                            }
                            Err(error) => {
                                self.error = Some(format!("Could not use {label}: {error}"))
                            }
                        }
                    }
                }
            });
        }
        ui.label(
            RichText::new(
                "Captions are burned into the picture with the bundled DM Sans font; other scripts fall back to system fonts. Clip previews render framing, captions and audio exactly as export does.",
            )
            .small()
            .color(theme::muted()),
        );
        changed
    }

    fn source_preview(
        &mut self,
        ui: &mut egui::Ui,
        task: &Task,
        plan: &mut EditPlan,
        changed: &mut bool,
    ) {
        egui::CollapsingHeader::new("Inspect another source moment / add a human-selected clip").show(ui, |ui| {
            if task.assets.is_empty() { return; }
            self.source_index = self.source_index.min(task.assets.len() - 1);
            egui::ComboBox::from_id_source("agent_preview_source").selected_text(file_name(&task.assets[self.source_index].path)).show_ui(ui, |ui| {
                for (index, asset) in task.assets.iter().enumerate() {
                    if ui.selectable_value(&mut self.source_index, index, file_name(&asset.path)).changed() { self.preview_path = None; self.preview_seconds = 0.0; }
                }
            });
            let source = &task.assets[self.source_index];
            let max = source.duration_ms.saturating_sub(1) as f64 / 1000.0;
            if ui.add(egui::Slider::new(&mut self.preview_seconds, 0.0..=max).text("Source time (s)").max_decimals(3)).changed() { self.preview_path = None; }
            ui.horizontal(|ui| {
                if ui.add_enabled(self.can_run_task(), egui::Button::new("Show local frame")).clicked() {
                    if let Some(path) = self.task_dir.clone() {
                        let id = source.id.clone();
                        let time = seconds_to_ms(self.preview_seconds).unwrap_or(0);
                        self.start_job("Decoding a local human-preview frame", move |cancel| {
                            let workspace = Workspace::open_with_cancel(&path, &cancel).map_err(|e| e.to_string())?;
                            let path = workspace.preview_frame(&id, time, &cancel).map_err(|e| e.to_string())?;
                            let task = workspace.load_with_cancel(&cancel).map_err(|e| e.to_string())?;
                            Ok(JobResult::Preview { path, source_id: id, time_ms: time, task: Box::new(task) })
                        });
                    }
                }
                if ui.add_enabled(self.can_run_task() && source.duration_ms >= 100, egui::Button::new("Add up to 3s human clip here")).clicked() {
                    let start = seconds_to_ms(self.preview_seconds).unwrap_or(0).min(source.duration_ms.saturating_sub(100));
                    let end = (start + 3000.min(task.limits.max_clip_ms)).min(source.duration_ms);
                    let clip_id = unique_human_clip_id(plan);
                    plan.clips.push(Clip {
                        id: clip_id,
                        source_id: source.id.clone(), start_ms: start, end_ms: end,
                        reason: "MANUAL: selected by the user; not a model recommendation.".into(),
                        uncertainty: "Human-selected interval. No claim of AI observation outside recorded samples.".into(),
                        evidence_ids: Vec::new(), human_modified: true, citation: None,
                    });
                    *changed = true;
                }
            });
            if let Some(path) = self.preview_path.clone() {
                self.image(ui, &path, egui::vec2(420.0, 236.0));
                ui.label(RichText::new(&self.preview_caption).small().color(theme::muted()));
            }
            ui.label(RichText::new("Human preview frames stay local and are not automatically added to model evidence. A human clip may extend beyond the model's observed points; it is explicitly marked as a human edit.").small().color(theme::muted()));
        });
    }

    fn result_page(&mut self, ui: &mut egui::Ui) {
        let Some(task) = self.task.clone() else {
            return;
        };
        title(
            ui,
            "A media artifact, not a success message",
            "Only verified, finalized output is presented as a deliverable.",
        );
        if let Some(export) = task
            .export
            .as_ref()
            .filter(|_| has_current_verified_export(&task))
        {
            card(ui, |ui| {
                ui.label(
                    RichText::new("VERIFIED MP4")
                        .strong()
                        .size(20.0)
                        .color(theme::accent()),
                );
                ui.label(export.path.display().to_string());
                ui.label(format!(
                    "Duration: {:.3}s  ·  Audio: {}",
                    export.duration_ms as f64 / 1000.0,
                    if export.has_audio {
                        "AAC stereo retained / silence normalized"
                    } else {
                        "no audio stream (muted)"
                    }
                ));
                ui.label(
                    RichText::new(format!("SHA-256: {}", export.sha256))
                        .small()
                        .color(theme::muted()),
                );
                ui.label(
                    RichText::new(format!("Plan digest: {}", export.plan_digest))
                        .small()
                        .color(theme::muted()),
                );
                ui.label(
                    RichText::new(format!(
                        "Verified during export: {}",
                        export.completed_at.as_deref().unwrap_or("not finalized")
                    ))
                    .small()
                    .color(theme::muted()),
                );
                ui.horizontal(|ui| {
                    if ui
                        .add(theme::primary_button("Play finished video"))
                        .clicked()
                    {
                        if let Err(error) = crate::os::open(&export.path) {
                            self.error = Some(format!("Could not open the video: {error}"));
                        }
                    }
                    if ui
                        .add(theme::secondary_button(crate::os::reveal_label()))
                        .clicked()
                    {
                        if let Err(error) = crate::os::reveal(&export.path) {
                            self.error = Some(format!("Could not open the folder: {error}"));
                        }
                    }
                    if ui
                        .add(theme::secondary_button("Review edit plan"))
                        .clicked()
                    {
                        self.page = Page::Edit;
                    }
                    if ui
                        .add_enabled(
                            self.can_run_task(),
                            theme::secondary_button("Re-check saved output"),
                        )
                        .clicked()
                    {
                        self.workspace_job(
                            "Re-verifying saved output without duplicating it",
                            |workspace, cancel| workspace.export(&cancel),
                        );
                    }
                });
            });
            if !plan_has_model_origin(&task) {
                ui.add_space(8.0);
                let notice = if video_agent::smart_feedback::is_adopted_model_plan(&task) {
                    "Origin: simulated review provider — not a real model. This export is not evidence of real-model semantic quality."
                } else {
                    "No current real-model provenance is verified for this plan. Export checks establish the media workflow, not semantic quality."
                };
                ui.label(RichText::new(notice).color(theme::warning()));
            }
            ui.add_space(12.0);
            ui.label("A decodable file is not proof of correct selection. Evaluate relevance, omissions and reasons on the fixed task set separately.");
        } else {
            ui.label("No verified output yet. Review and confirm an edit plan, then export it.");
            if !task.shards.is_empty() {
                ui.label(format!("{} completed export shard(s) are persisted. Resume the confirmed export to reuse valid shards.", task.shards.len()));
            }
            if ui.button("Go to human review").clicked() {
                self.page = Page::Edit;
            }
        }
        if let Some(error) = task.last_error.as_ref() {
            card(ui, |ui| {
                ui.label(
                    RichText::new(format!("Last persisted failure: {error}"))
                        .color(theme::danger()),
                );
            });
        }
        self.audit_trail(ui, &task);
    }

    fn audit_trail(&mut self, ui: &mut egui::Ui, task: &Task) {
        ui.add_space(14.0);
        egui::CollapsingHeader::new("Recorded model calls and task history").show(ui, |ui| {
            if task.model_calls.is_empty() { ui.label("No model has been called. No semantic result is claimed."); }
            for call in &task.model_calls {
                card(ui, |ui| {
                    ui.label(RichText::new(format!("{} · {} · {}", call.call_id, call.backend, call.status)).strong());
                    ui.label(format!("Requested model: {} · Provider-reported model: {}", call.requested_model, if call.provider_response_id.is_some() { call.model.as_str() } else { "not received" }));
                    ui.label(format!("Prompt {} · observed {} samples · {:.2}s · {} input / {} output tokens · est. ${:.4}", call.prompt_version, call.sample_ids.len(), call.elapsed_ms as f64 / 1000.0, call.input_tokens, call.output_tokens, call.estimated_cost_usd));
                    ui.label(RichText::new(format!("Observed sample IDs: {}", call.sample_ids.join(", "))).small().color(theme::muted()));
                    if let Some(error) = call.error.as_ref() { ui.colored_label(theme::danger(), error); }
                    if let Some(decision) = call.decision.as_ref() {
                        ui.label(format!("Decision: {decision:?}"));
                    }
                });
            }
            for event in task.history.iter().rev().take(40) {
                ui.label(RichText::new(format!("{} · {} · {}", event.at, event.kind, event.detail)).small().color(theme::muted()));
            }
        });
    }

    fn image(&mut self, ui: &mut egui::Ui, path: &Path, maximum: egui::Vec2) {
        if !self.textures.contains_key(path) {
            // Bound cache and decoder allocation even when a local task has been hand-edited.
            if self.textures.len() >= 256 {
                self.textures.clear();
            }
            let loaded = read_thumbnail(path).map(|image| {
                let image = image.into_rgba8();
                let size = [image.width() as usize, image.height() as usize];
                ui.ctx().load_texture(
                    path.display().to_string(),
                    egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
                    egui::TextureOptions::LINEAR,
                )
            });
            self.textures.insert(path.to_path_buf(), loaded);
        }
        match self.textures.get(path) {
            Some(Ok(texture)) => {
                let original = texture.size_vec2();
                let ratio = (maximum.x / original.x).min(maximum.y / original.y);
                ui.add(egui::Image::new((texture.id(), original * ratio)).rounding(6.0));
            }
            Some(Err(error)) => {
                ui.colored_label(theme::danger(), error);
            }
            None => {}
        }
    }
}

impl eframe::App for VideoAgentApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        theme::sync(ctx, frame.info().system_theme);
        self.poll_job(ctx);
        if let Some(capture) = &mut self.capture {
            let ready = self.job.is_none();
            if ready {
                let page = match crate::capture::Capture::page().as_deref() {
                    Some("observe") => Some(Page::Observe),
                    Some("edit") => Some(Page::Edit),
                    Some("result") => Some(Page::Result),
                    Some("sources") => Some(Page::Sources),
                    _ => None,
                };
                if let (Some(page), true) = (page, self.task.is_some()) {
                    self.page = page;
                    if page == Page::Edit && self.text_cut_clip.is_none() {
                        if let Some((clip, selection)) = crate::capture::Capture::text_cut() {
                            self.text_cut_clip = Some(clip);
                            self.word_selection = selection;
                        }
                    }
                }
            }
            capture.update_when(ctx, ready);
        }
        self.header(ctx);
        egui::TopBottomPanel::bottom("video_agent_status")
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(theme::surface())
                    .stroke(egui::Stroke::new(1.0_f32, theme::line()))
                    .inner_margin(egui::Margin::symmetric(20.0, 6.0)),
            )
            .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some(job) = self.job.as_ref() {
                    ui.add(egui::Spinner::new().size(12.0).color(theme::accent()));
                    ui.label(format!("{} · {:.1}s", if job.cancel.is_cancelled() { "Cancellation requested; retaining completed stages" } else { &job.label }, job.started.elapsed().as_secs_f64()));
                    if ui.add_enabled(!job.cancel.is_cancelled(), theme::small_button("Cancel operation")).clicked() {
                        job.cancel.cancel();
                        self.notice = "Cancellation requested. Waiting for the current bounded operation to stop; completed stages stay on disk.".into();
                    }
                } else {
                    theme::status_dot(ui, theme::success(), "");
                    ui.add(egui::Label::new(RichText::new(&self.notice).size(12.0).color(theme::muted())).truncate(true));
                }
                if self.player.is_some() && ui.add(theme::small_button("Stop preview")).clicked() { self.stop_player(); }
                if let Some(path) = self.task_dir.as_ref() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(theme::display_path(path)).monospace().size(11.0).color(theme::faint())).truncate(true))
                            .on_hover_text(format!("Task data: {}", path.display()));
                    });
                }
            });
        });
        self.sidebar(ctx);
        egui::CentralPanel::default().frame(egui::Frame::none().fill(theme::surface())).show(ctx, |ui| {
            egui::ScrollArea::vertical().id_source(("video_agent_content", self.page, self.task.as_ref().map(|task| &task.id))).auto_shrink([false, false]).show(ui, |ui| {
              egui::Frame::none().inner_margin(egui::Margin { left: 36.0, right: 36.0, top: 28.0, bottom: 28.0 }).show(ui, |ui| {
               theme::constrained(ui, 1080.0, |ui| {
                if let Some(error) = self.error.clone() {
                    egui::Frame::none().fill(theme::danger_soft()).stroke(egui::Stroke::new(1.0_f32, theme::danger_line())).rounding(theme::RADIUS).inner_margin(12.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(error).color(theme::danger()));
                            if ui.add(theme::small_button("Dismiss")).clicked() { self.error = None; }
                        });
                    });
                    ui.add_space(10.0);
                }
                if self.task.as_ref().is_some_and(|task| task.status == TaskStatus::Stale) {
                    banner(ui, Tone::Danger, "INPUT CHANGED · This task is stale. Create a new task from the changed source; old approval cannot authorize export.");
                    ui.add_space(10.0);
                }
                if let Some(task) = self.task.as_ref() {
                    if !has_execution_budget(&task.usage, &task.limits) {
                        banner(ui, Tone::Danger, "EXECUTION BUDGET EXHAUSTED · Saved records remain readable, but further processing is locked. Reopening does not reverify sources or outputs.");
                        if let Some(error) = &task.last_error {
                            ui.label(RichText::new(format!("Saved task state: {error}")).small().color(theme::warning()));
                        }
                        ui.add_space(10.0);
                    }
                }
                match self.page {
                    Page::Sources => self.sources_page(ui),
                    Page::Observe => self.observe_page(ui),
                    Page::Edit => self.edit_page(ui),
                    Page::Result => self.result_page(ui),
                }
                if matches!(self.page, Page::Edit | Page::Result) {
                    self.smart_feedback_panel(ui);
                }
               });
              });
            });
        });
    }
}

impl Drop for VideoAgentApp {
    fn drop(&mut self) {
        if let Some(mut job) = self.job.take() {
            job.cancel.cancel();
            // Let the cancellable process runner reap FFmpeg before the app process exits.
            // Closing the window must not leave a native encoder/player detached.
            if let Some(thread) = job.thread.take() {
                let deadline = Instant::now() + Duration::from_secs(2);
                while !thread.is_finished() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(20));
                }
                if thread.is_finished() {
                    let _ = thread.join();
                }
            }
            while let Ok(result) = job.receiver.try_recv() {
                if let JobResult::Player(mut player, _) = result {
                    let _ = player.kill();
                    let _ = player.wait();
                }
            }
        }
        self.stop_player();
    }
}

fn title(ui: &mut egui::Ui, heading: &str, subtitle: &str) {
    ui.label(
        RichText::new(heading)
            .font(theme::bold(26.0))
            .color(theme::text()),
    );
    ui.add_space(-4.0);
    ui.add(egui::Label::new(RichText::new(subtitle).size(14.0).color(theme::muted())).wrap(true));
    ui.add_space(16.0);
}

fn card<R>(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui) -> R) -> R {
    theme::card()
        .inner_margin(16.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui)
        })
        .inner
}

/// Numbered card used for the task-creation steps.
fn step_section(
    ui: &mut egui::Ui,
    number: usize,
    heading: &str,
    description: &str,
    content: impl FnOnce(&mut egui::Ui),
) {
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
            ui.painter()
                .circle_filled(rect.center(), 12.0, theme::accent_soft());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                number.to_string(),
                theme::semibold(12.0),
                theme::accent(),
            );
            ui.label(
                RichText::new(heading)
                    .font(theme::semibold(15.0))
                    .color(theme::text()),
            );
        });
        ui.horizontal(|ui| {
            ui.add_space(32.0);
            ui.add(
                egui::Label::new(RichText::new(description).size(12.5).color(theme::muted()))
                    .wrap(true),
            );
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(32.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                content(ui)
            });
        });
    });
    ui.add_space(12.0);
}

/// Full-width tinted notice.
fn banner(ui: &mut egui::Ui, tone: Tone, text: &str) {
    let (fill, color) = match tone {
        Tone::Danger => (theme::danger_soft(), theme::danger()),
        Tone::Warning => (theme::warning_soft(), theme::warning()),
        _ => (theme::accent_soft(), theme::accent()),
    };
    egui::Frame::none()
        .fill(fill)
        .rounding(theme::RADIUS)
        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(text).size(13.0).color(color)).wrap(true));
        });
}

/// Labelled usage bar for the budget sidebar.
fn meter(ui: &mut egui::Ui, label: &str, used: f64, limit: f64, text: String) -> egui::Response {
    let fraction = if limit > 0.0 {
        (used / limit).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.spacing_mut().interact_size.y = 16.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(12.5).color(theme::text_2()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(text)
                        .monospace()
                        .size(11.5)
                        .color(theme::text()),
                );
            });
        });
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 4.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 2.0, theme::hover());
        let color = if fraction >= 0.9 {
            theme::danger()
        } else if fraction >= 0.7 {
            theme::warning()
        } else {
            theme::accent()
        };
        if fraction > 0.0 {
            let mut bar = rect;
            bar.set_width((rect.width() * fraction).max(4.0));
            ui.painter().rect_filled(bar, 2.0, color);
        }
        ui.add_space(4.0);
    })
    .response
}

fn budget_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
) {
    ui.label(label);
    ui.add(egui::DragValue::new(value).clamp_range(range));
    ui.end_row();
}
fn budget_row_u64(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut u64,
    range: std::ops::RangeInclusive<u64>,
) {
    ui.label(label);
    ui.add(egui::DragValue::new(value).clamp_range(range));
    ui.end_row();
}
fn task_plan_len(plan: &Option<EditPlan>) -> usize {
    plan.as_ref().map_or(0, |plan| plan.clips.len())
}
fn execution_usage_summary(usage: &video_agent::Usage) -> String {
    format!(
        "Measured {:.1}s · crash upper bounds {:.1}s (included). In-flight upper bound {:.1}s (reserved, not measured).",
        usage.elapsed_ms.saturating_sub(usage.conservative_elapsed_ms) as f64 / 1000.0,
        usage.conservative_elapsed_ms as f64 / 1000.0,
        usage.execution_reserved_ms as f64 / 1000.0,
    )
}
fn has_execution_budget(usage: &video_agent::Usage, limits: &Limits) -> bool {
    usage.elapsed_ms.saturating_add(5) <= limits.max_execution_secs.saturating_mul(1000)
}
fn smart_round_limit(
    task: &Task,
    report: Option<&video_agent::smart_feedback::SmartReport>,
) -> u32 {
    let current_digest = task
        .plan
        .as_ref()
        .and_then(|plan| video_agent::workflow::plan_digest(task, plan).ok());
    report
        .filter(|report| {
            report.matches_current_plan && current_digest.as_ref() == Some(&report.base_plan_digest)
        })
        .map(|report| report.max_rounds)
        .filter(|rounds| (1..=3).contains(rounds))
        .unwrap_or(2)
}
fn smart_run_allowed(task: &Task, dirty: bool, busy: bool, preview_consent: bool) -> bool {
    preview_consent
        && !dirty
        && !busy
        && task.status != TaskStatus::Stale
        && !task.samples.is_empty()
        && has_execution_budget(&task.usage, &task.limits)
        && task
            .plan
            .as_ref()
            .is_some_and(|plan| !plan.clips.is_empty())
}
fn task_status_label(task: &Task) -> &'static str {
    if task.status != TaskStatus::Stale && !has_execution_budget(&task.usage, &task.limits) {
        "Execution budget exhausted · saved records only"
    } else {
        status_label(task.status)
    }
}
fn frame_worker_usage_summary(usage: &video_agent::Usage, limit: usize) -> String {
    format!(
        "Frame workers: recorded peak {} / {} · returned-worker time {:.1}s (sum, not execution budget).",
        usage.peak_media_workers,
        limit,
        usage.media_worker_ms as f64 / 1000.0,
    )
}
fn unique_human_clip_id(plan: &EditPlan) -> String {
    let mut sequence = 1;
    loop {
        let candidate = format!("human-r{}-{sequence}", plan.revision);
        if !plan.clips.iter().any(|clip| clip.id == candidate) {
            return candidate;
        }
        sequence += 1;
    }
}
fn plan_has_model_origin(task: &Task) -> bool {
    if video_agent::smart_feedback::is_real_adopted_model_plan(task) {
        return true;
    }
    let model_is_latest = task
        .history
        .iter()
        .rev()
        .find(|event| event.kind == "manual_plan" || event.kind == "model_plan")
        .is_some_and(|event| event.kind == "model_plan");
    model_is_latest
        && task
            .model_calls
            .iter()
            .rev()
            .find(|call| {
                matches!(
                    call.decision,
                    Some(video_agent::VisionDecision::ProposePlan { .. })
                ) && call.status == "validated"
            })
            .is_some_and(|call| {
                call.backend == "openai_responses" && call.provider_response_id.is_some()
            })
}
fn has_current_verified_export(task: &Task) -> bool {
    task.status == TaskStatus::Completed
        && has_execution_budget(&task.usage, &task.limits)
        && task
            .plan
            .as_ref()
            .zip(task.export.as_ref())
            .is_some_and(|(plan, export)| {
                export.verified
                    && export.completed_at.is_some()
                    && export.path.is_file()
                    && video_agent::workflow::plan_digest(task, plan)
                        .is_ok_and(|digest| digest == export.plan_digest)
            })
}
fn approval_matches_saved_plan(task: &Task) -> bool {
    task.approval
        .as_ref()
        .zip(task.plan.as_ref())
        .is_some_and(|(approval, plan)| {
            approval.revision == plan.revision
                && video_agent::workflow::plan_digest(task, plan)
                    .is_ok_and(|digest| digest == approval.plan_digest)
        })
}
fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}
fn read_thumbnail(path: &Path) -> std::result::Result<image::DynamicImage, String> {
    let metadata =
        std::fs::symlink_metadata(path).map_err(|error| format!("Preview unavailable: {error}"))?;
    if !metadata.is_file() || metadata.len() > 1_048_576 {
        return Err("Preview rejected: expected a regular JPEG smaller than 1 MiB.".into());
    }
    let mut limits = image::io::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(16 * 1024 * 1024);
    let mut reader =
        image::io::Reader::open(path).map_err(|error| format!("Preview unavailable: {error}"))?;
    reader.set_format(image::ImageFormat::Jpeg);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|error| format!("Preview unavailable: {error}"))
}
/// A clip's transcript as clickable words, sentence by sentence, around the
/// clip. Click a word to select it, shift-click to extend the selection.
fn text_cut_panel(
    ui: &mut egui::Ui,
    transcript: &Transcript,
    clip: &Clip,
    grid: Option<&Result<FrameGrid, String>>,
    selection: Option<(usize, usize)>,
    message: Option<&str>,
) -> Option<TextAction> {
    let mut action = None;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        match grid {
            Some(Ok(grid)) => {
                ui.label(
                    RichText::new(format!(
                        "Click a word, shift-click another to select a span. Cuts land on this source's {:.3} fps frame grid{}. Edits change the draft; saving revokes confirmation.",
                        grid.fps(),
                        if grid.variable { " (variable frame rate: nominal grid, may be off by a frame)" } else { "" }
                    ))
                    .small()
                    .color(theme::muted()),
                );
            }
            Some(Err(error)) => {
                ui.colored_label(theme::danger(), format!("Cannot cut by text: {error}"));
                return;
            }
            None => return,
        }
        // Sentences overlapping the clip, plus one on each side for context.
        let sentences = text_cut::sentences(transcript);
        let overlaps = |&(first, last): &(usize, usize)| {
            transcript.words[first].start_ms < clip.end_ms && transcript.words[last].end_ms > clip.start_ms
        };
        let Some(from) = sentences.iter().position(overlaps) else {
            ui.label(RichText::new("No transcribed speech inside this clip.").small().color(theme::muted()));
            return;
        };
        let to = sentences.iter().rposition(overlaps).unwrap_or(from);
        let shown = &sentences[from.saturating_sub(1)..(to + 2).min(sentences.len())];
        let shift = ui.input(|input| input.modifiers.shift);
        egui::ScrollArea::vertical()
            .max_height(220.0)
            // Near the window bottom egui would shrink it to 64 pt and clip a row.
            .min_scrolled_height(160.0)
            .id_source("text-cut").show(ui, |ui| {
            for &(first, last) in shown {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    ui.label(RichText::new(timecode(transcript.words[first].start_ms)).small().monospace().color(theme::muted()));
                    for index in first..=last {
                        let word = &transcript.words[index];
                        let inside = word.start_ms >= clip.start_ms && word.end_ms <= clip.end_ms;
                        let selected = selection.is_some_and(|(a, b)| (a..=b).contains(&index));
                        let text = if inside {
                            RichText::new(&word.text)
                        } else {
                            RichText::new(&word.text).color(theme::muted())
                        };
                        if ui
                            .selectable_label(selected, text)
                            .on_hover_text(format!(
                                "Word {index} · {} → {}",
                                timecode(word.start_ms),
                                timecode(word.end_ms)
                            ))
                            .clicked()
                        {
                            action = Some(TextAction::Select { word: index, extend: shift });
                        }
                    }
                    let in_clip = overlaps(&(first, last));
                    if ui
                        .add_enabled(in_clip, egui::Button::new(RichText::new("Delete sentence").small()))
                        .on_hover_text("Remove this sentence from the clip: trims a head or tail, splits the clip in the middle")
                        .clicked()
                    {
                        action = Some(TextAction::Delete { first, last });
                    }
                });
            }
        });
        if let Some((first, last)) = selection {
            ui.label(format!(
                "Selected words {first}–{last}: “{}”",
                shorten(&transcript.quote(first, last + 1).unwrap_or_default(), 200)
            ));
            ui.horizontal(|ui| {
                if ui.button("Set in/out to selection").clicked() {
                    action = Some(TextAction::Keep { first, last });
                }
                if ui.button("Delete selection").clicked() {
                    action = Some(TextAction::Delete { first, last });
                }
                if ui.button("Clear").clicked() {
                    action = Some(TextAction::Clear);
                }
            });
        }
        if let Some(message) = message {
            ui.label(RichText::new(message).small().color(theme::accent()));
        }
    });
    action
}

/// At most `limit` characters, cut on a character boundary with an ellipsis.
fn shorten(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_string(),
    }
}

fn timecode(milliseconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        milliseconds / 3_600_000,
        (milliseconds / 60_000) % 60,
        (milliseconds / 1000) % 60,
        milliseconds % 1000
    )
}
fn seconds_to_ms(seconds: f64) -> Option<u64> {
    if !seconds.is_finite() || seconds < 0.0 || seconds > (u64::MAX / 1000) as f64 {
        None
    } else {
        Some((seconds * 1000.0).round() as u64)
    }
}
fn status_label(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Created => "Sources inspected",
        TaskStatus::Sampling => "Sampling in progress",
        TaskStatus::Transcribing => "Local transcription in progress / resumable",
        TaskStatus::AwaitingConsent => "Ready for observation / consent",
        TaskStatus::Analyzing => "Model observation in progress",
        TaskStatus::Review => "Awaiting human review",
        TaskStatus::Exporting => "Export in progress / resumable",
        TaskStatus::Completed => "Verified output ready",
        TaskStatus::Cancelled => "Cancelled · retained stages can resume",
        TaskStatus::Failed => "Failed · inspect error and resume",
        TaskStatus::Stale => "Stale source · cannot export",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ai_feedback_resumes_the_saved_bound_only_for_the_same_plan() {
        let task = task_snapshot();
        assert_eq!(smart_round_limit(&task, None), 2);
        let mut report = video_agent::smart_feedback::SmartReport {
            schema: "unit-only".into(),
            run_id: "unit-only".into(),
            base_plan_digest: video_agent::workflow::plan_digest(
                &task,
                task.plan.as_ref().unwrap(),
            )
            .unwrap(),
            max_rounds: 3,
            rounds: vec![],
            phase: "unit-only".into(),
            stopped_reason: None,
            selected_plan: None,
            needs_human_review: true,
            task_plan_unchanged: true,
            matches_current_plan: true,
            semantic_evaluation: "unit-only-not-a-model-assessment".into(),
            verification_scope: "unit-only-not-media-verification".into(),
            events: vec![],
        };
        assert_eq!(smart_round_limit(&task, Some(&report)), 3);
        report.max_rounds = 1;
        assert_eq!(smart_round_limit(&task, Some(&report)), 1);
        report.max_rounds = 4;
        assert_eq!(smart_round_limit(&task, Some(&report)), 2);
        report.max_rounds = 3;
        report.matches_current_plan = false;
        assert_eq!(smart_round_limit(&task, Some(&report)), 2);
        report.matches_current_plan = true;
        report.base_plan_digest = "different-plan".into();
        assert_eq!(smart_round_limit(&task, Some(&report)), 2);
    }
    #[test]
    fn ai_preview_feedback_requires_its_own_consent_and_a_saved_usable_draft() {
        let mut task = task_snapshot();
        task.cloud_consent = true;
        task.plan.as_mut().unwrap().clips.push(Clip {
            id: "manual-unit-clip".into(),
            source_id: "unit-only".into(),
            start_ms: 0,
            end_ms: 1000,
            reason: "MANUAL unit fixture; no real media or provider".into(),
            uncertainty: "Not evaluated".into(),
            evidence_ids: vec![],
            human_modified: true,
            citation: None,
        });
        assert!(!smart_run_allowed(&task, false, false, false));
        assert!(!smart_run_allowed(&task, false, false, true));
        task.samples.push(video_agent::Sample {
            id: "unit-only-0".into(),
            source_id: "unit-only".into(),
            time_ms: 0,
            image_path: PathBuf::from("not-read-by-ui-gate-test.jpg"),
            sha256: "unit-fixture-no-file".into(),
        });
        assert!(smart_run_allowed(&task, false, false, true));
        assert!(!smart_run_allowed(&task, true, false, true));
        assert!(!smart_run_allowed(&task, false, true, true));
        task.status = TaskStatus::Stale;
        assert!(!smart_run_allowed(&task, false, false, true));
        task.status = TaskStatus::Review;
        task.usage.elapsed_ms = task.limits.max_execution_secs * 1000;
        assert!(!smart_run_allowed(&task, false, false, true));
        task.usage.elapsed_ms = 0;
        task.plan = None;
        assert!(!smart_run_allowed(&task, false, false, true));
    }
    #[test]
    fn exhausted_execution_budget_locks_processing_without_hiding_saved_records() {
        let limits = Limits {
            max_execution_secs: 1,
            process_timeout_secs: 1,
            model_timeout_secs: 1,
            ..Limits::default()
        };
        let mut usage = video_agent::Usage::default();
        assert!(has_execution_budget(&usage, &limits));
        usage.elapsed_ms = 995;
        assert!(has_execution_budget(&usage, &limits));
        usage.elapsed_ms = 996;
        assert!(!has_execution_budget(&usage, &limits));
        usage.elapsed_ms = u64::MAX;
        assert!(!has_execution_budget(&usage, &limits));
        let mut task = task_snapshot();
        task.limits = limits;
        task.usage = usage;
        assert_eq!(
            task_status_label(&task),
            "Execution budget exhausted · saved records only"
        );
    }
    #[test]
    fn execution_usage_separates_measured_crash_and_pending_reservations() {
        let usage = video_agent::Usage {
            elapsed_ms: 13_000,
            conservative_elapsed_ms: 10_000,
            execution_reserved_ms: 5_000,
            ..Default::default()
        };
        assert_eq!(execution_usage_summary(&usage), "Measured 3.0s · crash upper bounds 10.0s (included). In-flight upper bound 5.0s (reserved, not measured).");
    }

    #[test]
    fn frame_worker_usage_distinguishes_peak_from_summed_duration() {
        let usage = video_agent::Usage {
            peak_media_workers: 2,
            media_worker_ms: 6500,
            ..Default::default()
        };
        assert_eq!(frame_worker_usage_summary(&usage, 4), "Frame workers: recorded peak 2 / 4 · returned-worker time 6.5s (sum, not execution budget).");
        assert_eq!(frame_worker_usage_summary(&video_agent::Usage::default(), 1), "Frame workers: recorded peak 0 / 1 · returned-worker time 0.0s (sum, not execution budget).");
    }
    #[test]
    fn source_timecodes_retain_hours_and_milliseconds() {
        assert_eq!(timecode(3_661_234), "01:01:01.234");
        assert_eq!(timecode(0), "00:00:00.000");
    }
    #[test]
    fn human_boundary_input_rejects_non_finite_or_negative_values() {
        assert_eq!(seconds_to_ms(2.345), Some(2345));
        assert_eq!(seconds_to_ms(f64::NAN), None);
        assert_eq!(seconds_to_ms(f64::INFINITY), None);
        assert_eq!(seconds_to_ms(-0.1), None);
    }

    /// A task with one 10 s source and one clip over its speech, plus the
    /// source's simulated transcript: "One two three. Four five six. Seven
    /// eight nine." as nine 1 s words.
    fn speech_fixture() -> (Task, Transcript) {
        use video_agent::transcript::{simulated_transcript, SimulatedSpeech, SpeechEngine};
        let mut task = task_snapshot();
        task.assets.push(video_agent::Asset {
            id: "source-1".into(),
            path: "unit-test-not-read".into(),
            sha256: "ab".repeat(32),
            size: 1,
            modified_ns: 0,
            duration_ms: 10_000,
            width: 16,
            height: 16,
            has_audio: true,
        });
        task.plan.as_mut().unwrap().clips.push(Clip {
            id: "clip-1".into(),
            source_id: "source-1".into(),
            start_ms: 0,
            end_ms: 9000,
            reason: "MANUAL: unit test".into(),
            uncertainty: "Unit test".into(),
            evidence_ids: vec![],
            human_modified: true,
            citation: None,
        });
        let engine = SimulatedSpeech::new(vec![]);
        let transcript = Transcript::from_raw(
            &task.assets[0],
            engine.identity(),
            simulated_transcript("One two three. Four five six. Seven eight nine.", 0, 9000),
        )
        .unwrap();
        (task, transcript)
    }

    #[test]
    fn transcript_panel_renders_without_acting_on_its_own() {
        let (task, transcript) = speech_fixture();
        let clip = task.plan.as_ref().unwrap().clips[0].clone();
        let grid = FrameGrid::new(25, 1, false).unwrap();
        for (grid, selection) in [
            (Ok(grid), None),
            (Ok(grid), Some((3, 5))),
            (Err("no video stream".to_string()), Some((3, 5))),
        ] {
            let ctx = egui::Context::default();
            let mut action = Some(TextAction::Clear);
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    action = text_cut_panel(
                        ui,
                        &transcript,
                        &clip,
                        Some(&grid),
                        selection,
                        Some("note"),
                    );
                });
            });
            assert!(action.is_none());
        }
    }

    #[test]
    fn transcript_actions_select_words_and_cut_only_the_draft() {
        let (task, transcript) = speech_fixture();
        let mut app = VideoAgentApp::new(None);
        app.transcripts = vec![transcript];
        // Never probe the unit-test path: seed this source's 25 fps grid.
        app.frame_grids
            .insert("ab".repeat(32), Ok(FrameGrid::new(25, 1, false).unwrap()));
        let mut draft = task.plan.clone().unwrap();
        assert!(!app.apply_text_action(
            &task,
            &mut draft,
            0,
            TextAction::Select {
                word: 5,
                extend: false
            }
        ));
        assert!(!app.apply_text_action(
            &task,
            &mut draft,
            0,
            TextAction::Select {
                word: 3,
                extend: true
            }
        ));
        assert_eq!(app.word_selection, Some((3, 5)));
        // Delete the middle sentence: the draft splits, the saved plan does not.
        assert!(app.apply_text_action(
            &task,
            &mut draft,
            0,
            TextAction::Delete { first: 3, last: 5 }
        ));
        assert_eq!(draft.clips.len(), 2);
        assert_eq!((draft.clips[0].start_ms, draft.clips[0].end_ms), (0, 3000));
        assert_eq!(
            (draft.clips[1].start_ms, draft.clips[1].end_ms),
            (6000, 9000)
        );
        assert_eq!(task.plan.as_ref().unwrap().clips.len(), 1);
        assert!(app.word_selection.is_none());
        assert!(app.text_cut_message.as_deref().unwrap().contains("Split"));
        // Set in/out to "two three."
        assert!(app.apply_text_action(
            &task,
            &mut draft,
            0,
            TextAction::Keep { first: 1, last: 2 }
        ));
        assert_eq!(
            (draft.clips[0].start_ms, draft.clips[0].end_ms),
            (1000, 3000)
        );
        // An invalid edit changes nothing and says why.
        let before = draft.clone();
        assert!(!app.apply_text_action(
            &task,
            &mut draft,
            0,
            TextAction::Delete { first: 6, last: 8 }
        ));
        assert_eq!(draft, before);
        assert!(app
            .text_cut_message
            .as_deref()
            .unwrap()
            .contains("not inside"));
    }

    fn task_snapshot() -> Task {
        Task {
            schema_version: 1,
            id: "unit-ui-task".into(),
            created_at: "unit-test".into(),
            intent: "Unit test; no real model or media claim".into(),
            target_duration_ms: 1000,
            assets: Vec::new(),
            samples: Vec::new(),
            model_calls: Vec::new(),
            plan: Some(EditPlan {
                revision: 1,
                clips: Vec::new(),
                summary: "Unit test".into(),
                audio_policy: AudioPolicy::Mute,
                output: Default::default(),
            }),
            approval: None,
            status: TaskStatus::Review,
            last_error: None,
            limits: Limits::default(),
            usage: video_agent::Usage::default(),
            cloud_consent: false,
            consent_covers_transcript: false,
            transcription: None,
            export: None,
            shards: Vec::new(),
            history: Vec::new(),
        }
    }

    #[test]
    fn approval_badge_requires_exact_digest_not_just_revision() {
        let mut task = task_snapshot();
        let digest =
            video_agent::workflow::plan_digest(&task, task.plan.as_ref().unwrap()).unwrap();
        task.approval = Some(video_agent::Approval {
            revision: 1,
            plan_digest: digest,
            confirmed_at: "unit-test".into(),
        });
        assert!(approval_matches_saved_plan(&task));
        task.plan.as_mut().unwrap().audio_policy = AudioPolicy::PreserveWithSilence;
        assert!(!approval_matches_saved_plan(&task));
    }

    #[test]
    fn pending_or_previous_revision_export_is_never_current_success() {
        let mut task = task_snapshot();
        let digest =
            video_agent::workflow::plan_digest(&task, task.plan.as_ref().unwrap()).unwrap();
        task.status = TaskStatus::Completed;
        task.export = Some(video_agent::ExportRecord {
            plan_digest: digest,
            path: std::env::current_exe().unwrap(),
            sha256: "unit-test-only".into(),
            duration_ms: 1000,
            has_audio: false,
            verified: true,
            completed_at: None,
        });
        assert!(!has_current_verified_export(&task));
        task.export.as_mut().unwrap().completed_at = Some("unit-test".into());
        assert!(has_current_verified_export(&task));
        task.usage.elapsed_ms = task.limits.max_execution_secs * 1000;
        assert!(!has_current_verified_export(&task), "An exhausted task cannot enable result playback even if an earlier verification flag remains set");
        task.usage.elapsed_ms = 0;
        task.plan.as_mut().unwrap().revision += 1;
        assert!(!has_current_verified_export(&task));
    }

    #[test]
    fn manual_replacement_does_not_inherit_old_ai_origin() {
        let mut task = task_snapshot();
        task.history.push(video_agent::Event {
            at: "unit-test".into(),
            kind: "model_plan".into(),
            detail: "Unit-test event, not a real call".into(),
        });
        // A history label alone must never pass as a received production model call.
        assert!(!plan_has_model_origin(&task));
        task.history.push(video_agent::Event {
            at: "unit-test".into(),
            kind: "manual_plan".into(),
            detail: "Explicit manual replacement".into(),
        });
        assert!(!plan_has_model_origin(&task));
    }

    #[test]
    fn a_smart_adoption_history_label_without_model_evidence_is_not_ai_origin() {
        let mut task = task_snapshot();
        let digest =
            video_agent::workflow::plan_digest(&task, task.plan.as_ref().unwrap()).unwrap();
        task.history.push(video_agent::Event {
            at: "unit-test".into(),
            kind: "smart_feedback_adopted".into(),
            detail: format!(
                "{{\"run_id\":\"unit-only\",\"base_plan_digest\":\"{digest}\",\"selected_plan_digest\":\"{digest}\",\"revision\":1,\"proposal_call_id\":\"not-a-model-call\"}}"
            ),
        });
        assert!(!plan_has_model_origin(&task));
    }
}
