//! Thumbnails and media facts for the file list.
//!
//! Previews are requested lazily, when a row is first drawn, and made by two
//! background workers with the engine's sandboxed FFmpeg / ImageMagick calls.
//! The UI thread only uploads the decoded pixels as a texture.
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use file_conversion::{CancelToken, MediaSummary};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

/// Default thumbnail pixels: list rows draw them at about 56×40 points.
const WIDTH: u32 = 110;
const HEIGHT: u32 = 80;
const WORKERS: usize = 2;

pub enum Preview {
    Loading,
    Ready {
        summary: MediaSummary,
        thumbnail: Option<TextureHandle>,
    },
    /// The tools are missing or could not read the file; rows fall back to
    /// the type icon and file size.
    Unavailable,
}

impl Preview {
    pub fn summary(&self) -> Option<&MediaSummary> {
        match self {
            Preview::Ready { summary, .. } => Some(summary),
            _ => None,
        }
    }

    pub fn thumbnail(&self) -> Option<&TextureHandle> {
        match self {
            Preview::Ready { thumbnail, .. } => thumbnail.as_ref(),
            _ => None,
        }
    }
}

type Made = (PathBuf, Option<(MediaSummary, Option<ColorImage>)>);

pub struct Previews {
    entries: HashMap<PathBuf, Preview>,
    requests: Option<Sender<PathBuf>>,
    results: Receiver<Made>,
    results_sender: Sender<Made>,
    cancel: CancelToken,
    /// Largest thumbnail size in pixels; the aspect ratio is kept.
    size: (u32, u32),
}

impl Default for Previews {
    fn default() -> Self {
        Self::with_size(WIDTH, HEIGHT)
    }
}

impl Previews {
    /// Previews whose thumbnails fit `width`×`height` pixels, for larger
    /// displays such as an editor's source card.
    pub fn with_size(width: u32, height: u32) -> Self {
        let (results_sender, results) = mpsc::channel();
        Self {
            entries: HashMap::new(),
            requests: None,
            results,
            results_sender,
            cancel: CancelToken::default(),
            size: (width, height),
        }
    }

    /// The preview for `path`, asking the workers for it the first time.
    pub fn get(&mut self, ctx: &egui::Context, path: &Path) -> &Preview {
        if !self.entries.contains_key(path) {
            let requested = self.sender(ctx).send(path.to_path_buf()).is_ok();
            self.entries.insert(
                path.to_path_buf(),
                if requested {
                    Preview::Loading
                } else {
                    Preview::Unavailable
                },
            );
        }
        &self.entries[path]
    }

    /// The preview for `path` if it has been requested, without asking for
    /// it: for rows that are off screen.
    pub fn peek(&self, path: &Path) -> &Preview {
        static NOT_REQUESTED: Preview = Preview::Loading;
        self.entries.get(path).unwrap_or(&NOT_REQUESTED)
    }

    /// Upload finished previews. Call once per frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((path, made)) = self.results.try_recv() {
            // Ignore results for files removed while they were being made.
            let Some(entry) = self.entries.get_mut(&path) else {
                continue;
            };
            *entry = match made {
                Some((summary, image)) => Preview::Ready {
                    summary,
                    thumbnail: image.map(|image| {
                        ctx.load_texture(
                            format!("thumbnail:{}", path.display()),
                            image,
                            TextureOptions::LINEAR,
                        )
                    }),
                },
                None => Preview::Unavailable,
            };
        }
    }

    /// Whether any requested preview is still being made.
    pub fn pending(&self) -> bool {
        self.entries
            .values()
            .any(|entry| matches!(entry, Preview::Loading))
    }

    /// Forget previews (and free their textures) for files no longer shown.
    pub fn retain(&mut self, mut keep: impl FnMut(&Path) -> bool) {
        self.entries.retain(|path, _| keep(path));
    }

    fn sender(&mut self, ctx: &egui::Context) -> &Sender<PathBuf> {
        self.requests.get_or_insert_with(|| {
            let (sender, receiver) = mpsc::channel::<PathBuf>();
            let receiver = Arc::new(Mutex::new(receiver));
            for index in 0..WORKERS {
                let receiver = Arc::clone(&receiver);
                let results = self.results_sender.clone();
                let cancel = self.cancel.clone();
                let ctx = ctx.clone();
                let (width, height) = self.size;
                let _ = thread::Builder::new()
                    .name(format!("preview-{index}"))
                    .spawn(move || {
                        // The lock is held only while waiting for the next path.
                        let next = || receiver.lock().ok()?.recv().ok();
                        while let Some(path) = next() {
                            if cancel.is_cancelled() {
                                break;
                            }
                            let made = make(&path, width, height, &cancel);
                            if results.send((path, made)).is_err() {
                                break;
                            }
                            ctx.request_repaint();
                        }
                    });
            }
            sender
        })
    }
}

impl Drop for Previews {
    fn drop(&mut self) {
        // Workers finish the file in hand, then stop.
        self.cancel.cancel();
    }
}

fn make(
    path: &Path,
    width: u32,
    height: u32,
    cancel: &CancelToken,
) -> Option<(MediaSummary, Option<ColorImage>)> {
    let preview = file_conversion::preview(path, width, height, cancel).ok()?;
    let image = preview.thumbnail.and_then(|jpeg| decode(&jpeg));
    Some((preview.summary, image))
}

fn decode(jpeg: &[u8]) -> Option<ColorImage> {
    let image = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
        .ok()?
        .into_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
}

/// Paint a preview's thumbnail centre-cropped to `rect`, or `icon` on a
/// tile tinted with `hue` while it loads or when there is none.
pub fn paint(
    ui: &egui::Ui,
    rect: egui::Rect,
    preview: &Preview,
    icon: crate::theme::Icon,
    hue: egui::Color32,
    rounding: f32,
) {
    use crate::theme;
    if let Some(texture) = preview.thumbnail() {
        let [width, height] = texture.size().map(|side| side.max(1) as f32);
        let ratio = rect.aspect_ratio() / (width / height);
        // Crop the sides of a wide picture, or the top and bottom of a tall one.
        let uv = if ratio <= 1.0 {
            egui::Rect::from_min_max(
                egui::pos2((1.0 - ratio) / 2.0, 0.0),
                egui::pos2((1.0 + ratio) / 2.0, 1.0),
            )
        } else {
            let visible = 1.0 / ratio;
            egui::Rect::from_min_max(
                egui::pos2(0.0, (1.0 - visible) / 2.0),
                egui::pos2(1.0, (1.0 + visible) / 2.0),
            )
        };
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
        ui.painter().rect_filled(rect, rounding, theme::wash(hue));
        let glyph = (rect.height() * 0.32).clamp(12.0, 28.0);
        theme::paint_icon(
            ui.painter(),
            egui::Rect::from_center_size(rect.center(), egui::vec2(glyph, glyph)),
            icon,
            hue,
        );
    }
}

/// `0:42`, `3:07`, `1:02:03`.
pub fn duration_label(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let (hours, minutes, seconds) = (total / 3600, total / 60 % 60, total % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Compact facts for a row: `1920×1080 · 0:42`, `3:07`, `4032×3024`.
pub fn summary_label(summary: &MediaSummary) -> Option<String> {
    let size = summary
        .width
        .zip(summary.height)
        .map(|(width, height)| format!("{width}×{height}"));
    let length = summary.duration.filter(|d| *d > 0.0).map(duration_label);
    match (size, length) {
        (Some(size), Some(length)) => Some(format!("{size} · {length}")),
        (size, length) => size.or(length),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_like_a_player() {
        assert_eq!(duration_label(0.4), "0:00");
        assert_eq!(duration_label(42.4), "0:42");
        assert_eq!(duration_label(187.0), "3:07");
        assert_eq!(duration_label(3723.0), "1:02:03");
        assert_eq!(duration_label(-5.0), "0:00");
    }

    #[test]
    fn summaries_combine_whatever_is_known() {
        let video = MediaSummary {
            duration: Some(42.0),
            width: Some(1920),
            height: Some(1080),
        };
        assert_eq!(summary_label(&video).unwrap(), "1920×1080 · 0:42");
        let audio = MediaSummary {
            duration: Some(187.0),
            ..Default::default()
        };
        assert_eq!(summary_label(&audio).unwrap(), "3:07");
        let image = MediaSummary {
            width: Some(4032),
            height: Some(3024),
            ..Default::default()
        };
        assert_eq!(summary_label(&image).unwrap(), "4032×3024");
        assert_eq!(summary_label(&MediaSummary::default()), None);
    }

    #[test]
    fn previews_start_no_workers_until_asked() {
        let previews = Previews::default();
        assert!(matches!(
            previews.peek(Path::new("off-screen.mp4")),
            Preview::Loading
        ));
        assert!(previews.requests.is_none(), "peeking requests nothing");
        assert!(!previews.pending());
    }

    #[test]
    fn decoding_rejects_non_jpeg_bytes() {
        assert!(decode(b"not an image").is_none());
    }
}
