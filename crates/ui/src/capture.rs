//! Developer-only window capture used to refresh documentation screenshots.
//!
//! `VTK_SCREENSHOT=out.png VTK_PAGE=editors video-toolkit` renders the page,
//! saves one frame and exits. A path containing `%03d` records a sequence
//! instead (`VTK_FPS`, default 12; `VTK_SECONDS`, default 6). Nothing here
//! runs unless `VTK_SCREENSHOT` is set; the other `VTK_*` variables are
//! ignored without it.
use eframe::egui;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub struct Capture {
    path: PathBuf,
    frames: u32,
    requested: bool,
    recording: Option<Recording>,
}

/// State for a `%03d` frame sequence.
struct Recording {
    interval: Duration,
    length: Duration,
    started: Option<Instant>,
    last_request: Option<Instant>,
    pending: bool,
    saved: u32,
    /// Background encoders, joined before the window closes so the last
    /// frames are complete.
    saving: Vec<std::thread::JoinHandle<()>>,
}

fn env_when_capturing(name: &str) -> Option<String> {
    std::env::var_os("VTK_SCREENSHOT").and_then(|_| std::env::var(name).ok())
}

impl Capture {
    pub fn from_env() -> Option<Self> {
        let path: PathBuf = std::env::var_os("VTK_SCREENSHOT")?.into();
        let recording = path.to_string_lossy().contains("%03d").then(|| {
            let fps: f64 = env_when_capturing("VTK_FPS")
                .and_then(|value| value.parse().ok())
                .filter(|fps: &f64| *fps > 0.0)
                .unwrap_or(12.0);
            let seconds: f64 = env_when_capturing("VTK_SECONDS")
                .and_then(|value| value.parse().ok())
                .unwrap_or(6.0);
            Recording {
                interval: Duration::from_secs_f64(1.0 / fps),
                length: Duration::from_secs_f64(seconds),
                started: None,
                last_request: None,
                pending: false,
                saved: 0,
                saving: Vec::new(),
            }
        });
        Some(Self {
            path,
            frames: 0,
            requested: false,
            recording,
        })
    }

    /// Window size for a capture run: `VTK_SIZE=1100x740`, else `default`.
    pub fn window_size(default: [f32; 2]) -> [f32; 2] {
        env_when_capturing("VTK_SIZE")
            .and_then(|size| {
                let (w, h) = size.split_once('x')?;
                Some([w.trim().parse().ok()?, h.trim().parse().ok()?])
            })
            .unwrap_or(default)
    }

    /// Pretend this many files are dragged over the window
    /// (`VTK_HOVER_FILES=3`), to capture the drop overlay.
    pub fn simulated_hover_files() -> usize {
        env_when_capturing("VTK_HOVER_FILES")
            .and_then(|count| count.parse().ok())
            .unwrap_or(0)
    }

    /// `VTK_AUTOSTART=1`: start the Convert queue once thumbnails are in, so a
    /// recording shows real progress and a still shows the finished queue.
    pub fn auto_start() -> bool {
        env_when_capturing("VTK_AUTOSTART").is_some()
    }

    /// `VTK_PALETTE=mp3`: open the command palette with this query.
    pub fn palette_query() -> Option<String> {
        env_when_capturing("VTK_PALETTE")
    }

    /// `VTK_TEXT_CUT=clip-1` or `clip-1:18-24`: open that clip's Cut by text
    /// panel on the Agent's edit page, optionally with words 18–24 selected.
    pub fn text_cut() -> Option<(String, Option<(usize, usize)>)> {
        let value = env_when_capturing("VTK_TEXT_CUT")?;
        let (clip, words) = match value.split_once(':') {
            Some((clip, words)) => (clip, Some(words)),
            None => (value.as_str(), None),
        };
        let selection = words.and_then(|w| {
            let (a, b) = w.split_once('-')?;
            Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
        });
        Some((clip.to_string(), selection))
    }

    /// The page named by `VTK_PAGE`, lower-case.
    pub fn page() -> Option<String> {
        std::env::var("VTK_PAGE").ok().map(|p| p.to_lowercase())
    }

    /// Whether this run records a `%03d` frame sequence.
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    pub fn update(&mut self, ctx: &egui::Context) {
        self.update_when(ctx, true);
    }

    /// Capture once the page reports it has finished loading.
    pub fn update_when(&mut self, ctx: &egui::Context, ready: bool) {
        let image = ctx.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if ready {
            self.frames += 1;
        }
        ctx.request_repaint();
        if let Some(recording) = &mut self.recording {
            if let Some(image) = image {
                recording.pending = false;
                recording.saved += 1;
                let path = self
                    .path
                    .to_string_lossy()
                    .replace("%03d", &format!("{:03}", recording.saved));
                // Encode off the UI thread so the recording keeps its pace.
                recording.saving.push(std::thread::spawn(move || {
                    save(&image, &PathBuf::from(path))
                }));
            }
            // Let fonts and layout settle before the first frame.
            if self.frames < 20 {
                return;
            }
            let now = Instant::now();
            let started = *recording.started.get_or_insert(now);
            if now.duration_since(started) >= recording.length {
                if !recording.pending {
                    for encoder in recording.saving.drain(..) {
                        let _ = encoder.join();
                    }
                    eprintln!("recorded {} frames", recording.saved);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                return;
            }
            let due = recording
                .last_request
                .is_none_or(|last| now.duration_since(last) >= recording.interval);
            if due && !recording.pending {
                recording.pending = true;
                recording.last_request = Some(now);
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
            }
            return;
        }
        if let Some(image) = image {
            save(&image, &self.path);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        // Let fonts, layout and first-frame animations settle.
        if self.frames > 20 && !self.requested {
            self.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        }
    }
}

fn save(image: &egui::ColorImage, path: &std::path::Path) {
    let [w, h] = image.size;
    let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
    match image::RgbaImage::from_raw(w as u32, h as u32, bytes).map(|img| img.save(path)) {
        Some(Ok(())) => eprintln!("saved {}", path.display()),
        other => eprintln!("screenshot failed: {other:?}"),
    }
}
