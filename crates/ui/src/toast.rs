//! Transient notifications ("toasts") stacked above the status bar.
//!
//! Anything holding an `egui::Context` can raise one; the window draws the
//! stack once per frame with [`show`]. Following common desktop patterns,
//! toasts pause while hovered and while the window is in the background (so
//! a finished queue is still announced when you come back), identical
//! messages replace each other instead of stacking, and at most three are
//! visible.
use crate::theme::{self, Icon};
use eframe::egui::{self, pos2, vec2, Color32, FontId, Id, Rect, Sense, Stroke};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Info,
    Success,
    Warning,
    Error,
}

impl Kind {
    fn lifetime(self) -> Duration {
        Duration::from_secs(match self {
            Kind::Info | Kind::Success => 4,
            Kind::Warning => 6,
            Kind::Error => 8,
        })
    }

    fn icon(self) -> (Icon, Color32) {
        match self {
            Kind::Info => (Icon::Info, theme::accent()),
            Kind::Success => (Icon::CheckCircle, theme::success()),
            Kind::Warning => (Icon::Warning, theme::warning()),
            Kind::Error => (Icon::Alert, theme::danger()),
        }
    }
}

#[derive(Clone, Debug)]
struct Toast {
    id: u64,
    kind: Kind,
    text: String,
    /// A produced file the toast can show in the file manager.
    reveal: Option<PathBuf>,
    shown: Instant,
    /// Time left on screen; does not run down while paused.
    remaining: Duration,
}

#[derive(Clone, Default)]
struct Stack {
    toasts: Vec<Toast>,
    next_id: u64,
    last_frame: Option<Instant>,
}

const MAX_VISIBLE: usize = 3;
const ENTER: f32 = 0.18;
const EXIT: f32 = 0.2;
const TEXT_WIDTH: f32 = 360.0;

fn stack_id() -> Id {
    Id::new("vtk_toast_stack")
}

/// Raise a toast of any kind.
pub fn notify(ctx: &egui::Context, kind: Kind, text: impl Into<String>) {
    push(ctx, kind, text.into(), None);
}

pub fn info(ctx: &egui::Context, text: impl Into<String>) {
    push(ctx, Kind::Info, text.into(), None);
}

pub fn success(ctx: &egui::Context, text: impl Into<String>) {
    push(ctx, Kind::Success, text.into(), None);
}

pub fn warning(ctx: &egui::Context, text: impl Into<String>) {
    push(ctx, Kind::Warning, text.into(), None);
}

pub fn error(ctx: &egui::Context, text: impl Into<String>) {
    push(ctx, Kind::Error, text.into(), None);
}

/// A toast with a "Show in Finder" (Explorer, folder) action for `path`.
pub fn with_reveal(ctx: &egui::Context, kind: Kind, text: impl Into<String>, path: PathBuf) {
    push(ctx, kind, text.into(), Some(path));
}

fn push(ctx: &egui::Context, kind: Kind, text: String, reveal: Option<PathBuf>) {
    ctx.data_mut(|data| {
        let stack = data.get_temp_mut_or_default::<Stack>(stack_id());
        stack.toasts.retain(|toast| toast.text != text);
        let id = stack.next_id;
        stack.next_id += 1;
        stack.toasts.push(Toast {
            id,
            kind,
            text,
            reveal,
            shown: Instant::now(),
            remaining: kind.lifetime(),
        });
        let overflow = stack.toasts.len().saturating_sub(MAX_VISIBLE);
        stack.toasts.drain(..overflow);
    });
    ctx.request_repaint();
}

/// Bounce the Dock icon (flash the taskbar button) when the window is in the
/// background, for work that finished while the user was elsewhere.
pub fn request_attention(ctx: &egui::Context) {
    if !ctx.input(|input| input.focused) {
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
            egui::UserAttentionType::Informational,
        ));
    }
}

/// Draw the stack, centred over the content area: `left_inset` skips a
/// sidebar and `bottom_inset` a status bar. Call once per frame, last.
pub fn show(ctx: &egui::Context, left_inset: f32, bottom_inset: f32) {
    let mut stack = ctx
        .data(|data| data.get_temp::<Stack>(stack_id()))
        .unwrap_or_default();
    let now = Instant::now();
    let elapsed = stack
        .last_frame
        .map(|last| now.saturating_duration_since(last))
        .unwrap_or_default();
    stack.last_frame = Some(now);
    let window_focused = ctx.input(|input| input.focused);

    let screen = ctx.screen_rect();
    let centre = (screen.left() + left_inset + screen.right()) / 2.0;
    let mut bottom = screen.bottom() - bottom_inset - 14.0;
    let mut dismissed = Vec::new();
    let mut reveal_failed = None;
    let mut animating = false;
    // Newest sits closest to the status bar; older ones move up.
    for toast in stack.toasts.iter_mut().rev() {
        let age = now.saturating_duration_since(toast.shown).as_secs_f32();
        let enter = ease_out((age / ENTER).min(1.0));
        let exit = (toast.remaining.as_secs_f32() / EXIT).min(1.0);
        let alpha = enter.min(exit);
        animating |= enter < 1.0 || exit < 1.0;

        let (icon, hue) = toast.kind.icon();
        let text_color = theme::text().gamma_multiply(alpha);
        let galley = ctx.fonts(|fonts| {
            fonts.layout(
                toast.text.clone(),
                FontId::proportional(13.0),
                text_color,
                TEXT_WIDTH,
            )
        });
        let action = toast.reveal.as_ref().map(|_| {
            ctx.fonts(|fonts| {
                fonts.layout_no_wrap(
                    crate::os::reveal_label().to_owned(),
                    theme::semibold(12.5),
                    theme::accent().gamma_multiply(alpha),
                )
            })
        });
        let action_width = action
            .as_ref()
            .map(|galley| galley.size().x + 18.0)
            .unwrap_or(0.0);
        let width = (14.0 + 18.0 + 10.0 + galley.size().x + 12.0 + action_width + 26.0 + 8.0)
            .max(240.0)
            .min(screen.width() - 32.0);
        let height = (galley.size().y + 24.0).max(44.0);
        // Slide between stack positions instead of jumping when one leaves.
        let target = bottom - height;
        let top = ctx.animate_value_with_time(Id::new(("toast_y", toast.id)), target, 0.16);
        animating |= (top - target).abs() > 0.5;
        let rect = Rect::from_min_size(
            pos2(centre - width / 2.0, top + (1.0 - enter) * 10.0),
            vec2(width, height),
        );
        bottom = target - 8.0;

        let mut hovered = false;
        egui::Area::new(Id::new(("toast", toast.id)))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                hovered = ui.rect_contains_pointer(rect);
                let painter = ui.painter();
                painter.add(
                    egui::epaint::Shadow {
                        extrusion: 16.0,
                        color: Color32::from_black_alpha(
                            (theme::palette().shadow as f32 * 1.4 * alpha) as u8,
                        ),
                    }
                    .tessellate(rect.translate(vec2(0.0, 4.0)), 12.0),
                );
                painter.rect(
                    rect,
                    12.0,
                    theme::surface().gamma_multiply(alpha),
                    Stroke::new(1.0_f32, theme::line_strong().gamma_multiply(alpha)),
                );
                let icon_rect = Rect::from_center_size(
                    pos2(rect.left() + 14.0 + 9.0, rect.top() + 22.0),
                    vec2(18.0, 18.0),
                );
                theme::paint_icon(painter, icon_rect, icon, hue.gamma_multiply(alpha));
                let text_top = rect.center().y - galley.size().y / 2.0;
                painter.galley(pos2(icon_rect.right() + 10.0, text_top), galley);

                let close = Rect::from_center_size(
                    pos2(rect.right() - 8.0 - 11.0, rect.top() + 22.0),
                    vec2(22.0, 22.0),
                );
                let close_response = ui
                    .interact(close, Id::new(("toast_close", toast.id)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Dismiss");
                if close_response.hovered() {
                    ui.painter()
                        .rect_filled(close, 6.0, theme::hover().gamma_multiply(alpha));
                }
                theme::paint_icon(
                    ui.painter(),
                    close.shrink(5.5),
                    Icon::Close,
                    theme::faint().gamma_multiply(if hovered { alpha } else { alpha * 0.6 }),
                );
                if close_response.clicked() {
                    dismissed.push(toast.id);
                }

                if let (Some(galley), Some(path)) = (action, &toast.reveal) {
                    let button = Rect::from_min_size(
                        pos2(close.left() - 6.0 - action_width, rect.center().y - 13.0),
                        vec2(action_width, 26.0),
                    );
                    let response = ui
                        .interact(button, Id::new(("toast_action", toast.id)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let fill = if response.hovered() {
                        theme::accent_soft()
                    } else {
                        theme::sunken()
                    };
                    ui.painter()
                        .rect_filled(button, 7.0, fill.gamma_multiply(alpha));
                    ui.painter()
                        .galley(button.center() - galley.size() / 2.0, galley);
                    if response.clicked() {
                        if let Err(error) = crate::os::reveal(path) {
                            reveal_failed = Some(format!("Could not open the folder: {error}"));
                        }
                        dismissed.push(toast.id);
                    }
                }
            });
        if !hovered && window_focused {
            toast.remaining = toast.remaining.saturating_sub(elapsed);
        } else {
            // Keep a paused toast fully visible.
            toast.remaining = toast.remaining.max(Duration::from_secs_f32(EXIT));
        }
    }
    stack
        .toasts
        .retain(|toast| !toast.remaining.is_zero() && !dismissed.contains(&toast.id));
    if let Some(next) = stack.toasts.iter().map(|toast| toast.remaining).min() {
        if animating {
            ctx.request_repaint();
        } else {
            // Wake for the fade-out; paused toasts re-check while hovered.
            let until_exit = next.saturating_sub(Duration::from_secs_f32(EXIT));
            ctx.request_repaint_after(
                until_exit.clamp(Duration::from_millis(16), Duration::from_millis(500)),
            );
        }
    }
    ctx.data_mut(|data| data.insert_temp(stack_id(), stack));
    if let Some(message) = reveal_failed {
        error(ctx, message);
    }
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// Messages currently queued, oldest first (for tests).
#[cfg(test)]
fn texts(ctx: &egui::Context) -> Vec<String> {
    ctx.data(|data| data.get_temp::<Stack>(stack_id()))
        .unwrap_or_default()
        .toasts
        .into_iter()
        .map(|toast| toast.text)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_messages_replace_each_other() {
        let ctx = egui::Context::default();
        success(&ctx, "Path copied");
        info(&ctx, "Engines checked");
        success(&ctx, "Path copied");
        assert_eq!(texts(&ctx), ["Engines checked", "Path copied"]);
    }

    #[test]
    fn only_the_newest_three_are_kept() {
        let ctx = egui::Context::default();
        for n in 0..5 {
            info(&ctx, format!("Message {n}"));
        }
        assert_eq!(texts(&ctx), ["Message 2", "Message 3", "Message 4"]);
    }

    #[test]
    fn errors_stay_longer_than_confirmations() {
        assert!(Kind::Error.lifetime() > Kind::Warning.lifetime());
        assert!(Kind::Warning.lifetime() > Kind::Success.lifetime());
    }

    #[test]
    fn showing_an_empty_stack_draws_nothing() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| show(ctx, 0.0, 0.0));
        assert!(texts(&ctx).is_empty());
    }

    #[test]
    fn toasts_draw_and_survive_a_frame() {
        let ctx = egui::Context::default();
        theme::configure(&ctx, None);
        with_reveal(
            &ctx,
            Kind::Success,
            "3 files converted",
            PathBuf::from("/tmp/out.mp4"),
        );
        let _ = ctx.run(egui::RawInput::default(), |ctx| show(ctx, 232.0, 36.0));
        assert_eq!(texts(&ctx), ["3 files converted"]);
    }
}
