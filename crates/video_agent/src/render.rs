//! How an approved cut is framed and captioned. Export shards and clip
//! previews are rendered by the same filter chain from the same
//! [`OutputSpec`], so what a person reviews is what gets exported.
use crate::domain::{AgentError, Result};
use crate::media::MediaInfo;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Output canvas.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Frame {
    /// 640×360, the original review-quality export.
    #[default]
    Draft,
    /// 1920×1080.
    Landscape,
    /// 1080×1920, for Shorts, Reels and TikTok.
    Vertical,
    /// 1080×1080.
    Square,
}

impl Frame {
    pub const ALL: [Frame; 4] = [
        Frame::Draft,
        Frame::Landscape,
        Frame::Vertical,
        Frame::Square,
    ];

    pub fn size(self) -> (u32, u32) {
        match self {
            Frame::Draft => (640, 360),
            Frame::Landscape => (1920, 1080),
            Frame::Vertical => (1080, 1920),
            Frame::Square => (1080, 1080),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Frame::Draft => "Draft 640×360",
            Frame::Landscape => "Landscape 1920×1080",
            Frame::Vertical => "Vertical 1080×1920",
            Frame::Square => "Square 1080×1080",
        }
    }
}

/// How a source that does not match the canvas is placed on it.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// The whole picture, with black bars.
    #[default]
    Bars,
    /// Fill the canvas and crop the centre.
    Fill,
    /// The whole picture over a blurred, filled copy of itself.
    Blur,
}

impl Fit {
    pub const ALL: [Fit; 3] = [Fit::Bars, Fit::Fill, Fit::Blur];

    pub fn label(self) -> &'static str {
        match self {
            Fit::Bars => "Whole picture with bars",
            Fit::Fill => "Fill and crop the centre",
            Fit::Blur => "Whole picture on a blurred fill",
        }
    }
}

/// One caption, timed against its source video.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(deny_unknown_fields)]
pub struct TimedLine {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// Captions for one source. Where they came from (a subtitle file today, a
/// transcript later) does not matter once they are timed lines.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(deny_unknown_fields)]
pub struct CaptionTrack {
    pub source_id: String,
    /// Shown to people, e.g. the subtitle file's name.
    pub label: String,
    pub lines: Vec<TimedLine>,
}

/// Everything about the deliverable's look. It is part of the edit plan, so
/// approving a plan approves its framing and captions too.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(deny_unknown_fields, default)]
pub struct OutputSpec {
    pub frame: Frame,
    pub fit: Fit,
    pub captions: Vec<CaptionTrack>,
}

pub const MAX_LINES_PER_TRACK: usize = 10_000;
pub const MAX_LINE_CHARS: usize = 500;
const MAX_LABEL_CHARS: usize = 200;

impl OutputSpec {
    /// The original 640×360 letterboxed export without captions. Plans that
    /// keep it serialize exactly as they did before output specs existed.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn track(&self, source_id: &str) -> Option<&CaptionTrack> {
        self.captions.iter().find(|t| t.source_id == source_id)
    }

    pub fn validate<'a>(&self, source_ids: impl Iterator<Item = &'a str> + Clone) -> Result<()> {
        let mut seen = Vec::new();
        for track in &self.captions {
            if !source_ids.clone().any(|id| id == track.source_id) {
                return Err(invalid("Captions refer to an unknown source"));
            }
            if seen.contains(&&track.source_id) {
                return Err(invalid("A source can have only one caption track"));
            }
            seen.push(&track.source_id);
            if track.label.chars().count() > MAX_LABEL_CHARS {
                return Err(invalid("Caption track label is too long"));
            }
            if track.lines.is_empty() || track.lines.len() > MAX_LINES_PER_TRACK {
                return Err(invalid("Caption track must have 1–10,000 lines"));
            }
            for line in &track.lines {
                if line.end_ms <= line.start_ms
                    || line.text.trim().is_empty()
                    || line.text.chars().count() > MAX_LINE_CHARS
                {
                    return Err(invalid(
                        "Caption line is empty, too long or has no duration",
                    ));
                }
            }
        }
        Ok(())
    }
}

fn invalid(message: &str) -> AgentError {
    AgentError::Invalid(message.into())
}

/// Read SubRip (`.srt`) or WebVTT (`.vtt`) text into timed lines. Markup is
/// dropped; line breaks inside a cue are kept.
pub fn parse_captions(text: &str) -> Result<Vec<TimedLine>> {
    let text = text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut lines = Vec::new();
    let mut rows = text.lines().peekable();
    while let Some(row) = rows.next() {
        let Some((start, rest)) = row.split_once("-->") else {
            continue;
        };
        let end = rest.split_whitespace().next().unwrap_or("");
        let (Some(start_ms), Some(end_ms)) = (timestamp(start.trim()), timestamp(end)) else {
            return Err(AgentError::Invalid(format!(
                "Unreadable cue timing: {}",
                row.trim()
            )));
        };
        let mut body = Vec::new();
        while let Some(next) = rows.peek() {
            if next.trim().is_empty() {
                break;
            }
            body.push(strip_markup(next));
            rows.next();
        }
        let joined = body
            .iter()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if joined.is_empty() || end_ms <= start_ms {
            continue;
        }
        if joined.chars().count() > MAX_LINE_CHARS {
            return Err(invalid("A caption is longer than 500 characters"));
        }
        lines.push(TimedLine {
            start_ms,
            end_ms,
            text: joined,
        });
        if lines.len() > MAX_LINES_PER_TRACK {
            return Err(invalid("Subtitle file has more than 10,000 captions"));
        }
    }
    if lines.is_empty() {
        return Err(invalid(
            "No timed captions found; expected SubRip or WebVTT",
        ));
    }
    lines.sort_by_key(|line| (line.start_ms, line.end_ms));
    Ok(lines)
}

/// `HH:MM:SS,mmm`, `HH:MM:SS.mmm` or `MM:SS.mmm`.
fn timestamp(value: &str) -> Option<u64> {
    let parts: Vec<&str> = value.split(':').collect();
    let (hours, minutes, seconds) = match parts.as_slice() {
        [h, m, s] => (h.parse::<u64>().ok()?, m.parse::<u64>().ok()?, *s),
        [m, s] => (0, m.parse::<u64>().ok()?, *s),
        _ => return None,
    };
    let (whole, fraction) = seconds.split_once([',', '.']).unwrap_or((seconds, "0"));
    if minutes > 59 || fraction.is_empty() || fraction.len() > 3 {
        return None;
    }
    let whole: u64 = whole.parse().ok()?;
    if whole > 59 {
        return None;
    }
    let millis: u64 = format!("{fraction:0<3}").parse().ok()?;
    Some(((hours * 60 + minutes) * 60 + whole) * 1000 + millis)
}

/// Drop `<i>`-style tags and `{\an8}`-style override blocks.
fn strip_markup(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut depth: Option<char> = None;
    for c in line.chars() {
        match (depth, c) {
            (None, '<') => depth = Some('>'),
            (None, '{') => depth = Some('}'),
            (Some(close), c) if c == close => depth = None,
            (Some(_), _) => {}
            (None, c) => out.push(c),
        }
    }
    out
}

/// Captions that overlap `[start_ms, end_ms)`, clipped to it and timed from
/// its start.
pub fn window(lines: &[TimedLine], start_ms: u64, end_ms: u64) -> Vec<TimedLine> {
    lines
        .iter()
        .filter(|line| line.start_ms < end_ms && line.end_ms > start_ms)
        .map(|line| TimedLine {
            start_ms: line.start_ms.max(start_ms) - start_ms,
            end_ms: line.end_ms.min(end_ms) - start_ms,
            text: line.text.clone(),
        })
        .collect()
}

/// The `-vf` chain for a frame and fit, plus a caption file when given.
/// Draft with bars and no captions is byte-for-byte the original chain.
pub fn video_filter(frame: Frame, fit: Fit, captions: Option<&str>) -> String {
    let (w, h) = frame.size();
    let mut chain = match fit {
        Fit::Bars => format!(
            "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=30"
        ),
        Fit::Fill => format!(
            "scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},setsar=1,fps=30"
        ),
        // The background is blurred at a quarter size, which looks the same
        // and costs a fraction of a full-size blur.
        Fit::Blur => {
            let (bw, bh) = (w / 4, h / 4);
            format!(
                "split[fg][bg];[bg]scale={bw}:{bh}:force_original_aspect_ratio=increase,crop={bw}:{bh},boxblur=8:2,scale={w}:{h}[back];[fg]scale={w}:{h}:force_original_aspect_ratio=decrease[front];[back][front]overlay=(W-w)/2:(H-h)/2,setsar=1,fps=30"
            )
        }
    };
    if let Some(file) = captions {
        chain.push_str(&format!(",subtitles=filename={file}:fontsdir={FONTS_DIR}"));
    }
    chain
}

pub(crate) const FONTS_DIR: &str = "fonts";
const FONT_FILE: &str = "DM-Sans-Bold.ttf";
const FONT_BYTES: &[u8] = include_bytes!("../../../assets/fonts/DM-Sans-Bold.ttf");

/// Write the caption file for one clip into `dir`, next to a copy of the
/// bundled font, and return its file name. `None` when the clip has no
/// captions. FFmpeg then runs with `dir` as its working directory, so the
/// filter only ever names these two fixed, hex-named entries.
pub(crate) fn caption_file(
    dir: &Path,
    spec: &OutputSpec,
    source_id: &str,
    start_ms: u64,
    end_ms: u64,
) -> Result<Option<String>> {
    let Some(track) = spec.track(source_id) else {
        return Ok(None);
    };
    let lines = window(&track.lines, start_ms, end_ms);
    if lines.is_empty() {
        return Ok(None);
    }
    let document = ass(spec.frame, &lines);
    let name = format!("captions-{}.ass", crate::media::digest(document.as_bytes()));
    let fonts = dir.join(FONTS_DIR);
    std::fs::create_dir_all(&fonts)?;
    let font = fonts.join(FONT_FILE);
    if !font.exists() {
        std::fs::write(&font, FONT_BYTES)?;
    }
    let path = dir.join(&name);
    if !path.exists() {
        std::fs::write(&path, document)?;
    }
    Ok(Some(name))
}

/// An ASS document sized to the canvas: bold white text with a dark outline,
/// centred low, and higher on vertical video so platform buttons do not
/// cover it.
pub fn ass(frame: Frame, lines: &[TimedLine]) -> String {
    let (w, h) = frame.size();
    let short = w.min(h) as f64;
    // Phones show vertical video small, so its captions are larger.
    let size = (short
        * if frame == Frame::Vertical {
            0.075
        } else {
            0.06
        })
    .round() as u32;
    let outline = (short * 0.006).max(1.0).round() as u32;
    let margin_x = (w as f64 * 0.08).round() as u32;
    let margin_v = (h as f64 * if frame == Frame::Vertical { 0.22 } else { 0.07 }).round() as u32;
    let mut out = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {w}\nPlayResY: {h}\nWrapStyle: 0\nScaledBorderAndShadow: yes\nYCbCr Matrix: TV.709\n\n\
[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
Style: Caption,DM Sans,{size},&H00FFFFFF,&H00FFFFFF,&H00101010,&H80000000,-1,0,0,0,100,100,0,0,1,{outline},0,2,{margin_x},{margin_x},{margin_v},1\n\n\
[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
    );
    for line in lines {
        out.push_str(&format!(
            "Dialogue: 0,{},{},Caption,,0,0,0,,{}\n",
            ass_time(line.start_ms),
            ass_time(line.end_ms),
            ass_text(&line.text)
        ));
    }
    out
}

fn ass_time(ms: u64) -> String {
    let cs = (ms + 5) / 10;
    format!(
        "{}:{:02}:{:02}.{:02}",
        cs / 360_000,
        cs / 6000 % 60,
        cs / 100 % 60,
        cs % 100
    )
}

/// Caption text is data: braces would start override tags and backslashes
/// escapes, so both are replaced with look-alikes.
fn ass_text(text: &str) -> String {
    text.replace('\\', "\u{29f5}")
        .replace('{', "\u{ff5b}")
        .replace('}', "\u{ff5d}")
        .replace('\n', "\\N")
}

/// The cache key of one rendered clip. Default output keeps the original
/// key, so shards rendered before output specs existed are still reused.
pub(crate) fn shard_key(
    asset_sha256: &str,
    start_ms: u64,
    end_ms: u64,
    audio: crate::domain::AudioPolicy,
    output: &OutputSpec,
    source_id: &str,
) -> Result<String> {
    let bytes = if output.is_default() {
        serde_json::to_vec(&(
            "h264-640x360-fps30-aac48k-stereo-v1",
            asset_sha256,
            start_ms,
            end_ms,
            audio,
        ))?
    } else {
        let captions = output
            .track(source_id)
            .map(|track| window(&track.lines, start_ms, end_ms))
            .unwrap_or_default();
        serde_json::to_vec(&(
            "h264-fps30-aac48k-stereo-v2",
            asset_sha256,
            start_ms,
            end_ms,
            audio,
            output.frame,
            output.fit,
            captions,
        ))?
    };
    Ok(crate::media::digest(&bytes))
}

/// A rendered file must have the canvas size it was rendered for.
pub fn check_frame(info: &MediaInfo, frame: Frame) -> Result<()> {
    if (info.width, info.height) != frame.size() {
        let (w, h) = frame.size();
        return Err(AgentError::Invalid(format!(
            "Output verification mismatch: expected {w}×{h}, found {}×{}",
            info.width, info.height
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_output_keeps_the_original_filter() {
        assert_eq!(
            video_filter(Frame::Draft, Fit::Bars, None),
            "scale=640:360:force_original_aspect_ratio=decrease,pad=640:360:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=30"
        );
        assert!(OutputSpec::default().is_default());
    }

    #[test]
    fn filters_frame_fill_blur_and_captions() {
        let fill = video_filter(Frame::Vertical, Fit::Fill, None);
        assert!(fill.contains("force_original_aspect_ratio=increase,crop=1080:1920"));
        let blur = video_filter(Frame::Square, Fit::Blur, Some("captions-ab.ass"));
        assert!(blur.starts_with("split[fg][bg]"));
        assert!(blur.contains("overlay=(W-w)/2:(H-h)/2"));
        assert!(blur.ends_with(",subtitles=filename=captions-ab.ass:fontsdir=fonts"));
    }

    #[test]
    fn parses_srt_and_vtt_with_markup() {
        let srt = "\u{feff}1\r\n00:00:01,500 --> 00:00:03,000\r\n<i>Hello</i> {\\an8}there\r\nsecond line\r\n\r\n2\r\n00:00:04,000 --> 00:00:05,250\r\nBye\r\n";
        let lines = parse_captions(srt).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].start_ms, 1500);
        assert_eq!(lines[0].end_ms, 3000);
        assert_eq!(lines[0].text, "Hello there\nsecond line");
        let vtt = "WEBVTT\n\n00:01.000 --> 00:02.5 align:start\nShort form\n\nNOTE skipped\n";
        let lines = parse_captions(vtt).unwrap();
        assert_eq!((lines[0].start_ms, lines[0].end_ms), (1000, 2500));
        assert!(parse_captions("not subtitles").is_err());
        assert!(parse_captions("00:00:01,000 --> nonsense\nx").is_err());
    }

    #[test]
    fn window_clips_and_retimes() {
        let lines = vec![
            TimedLine {
                start_ms: 500,
                end_ms: 1500,
                text: "a".into(),
            },
            TimedLine {
                start_ms: 2000,
                end_ms: 3000,
                text: "b".into(),
            },
            TimedLine {
                start_ms: 5000,
                end_ms: 6000,
                text: "c".into(),
            },
        ];
        let got = window(&lines, 1000, 2500);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].start_ms, got[0].end_ms), (0, 500));
        assert_eq!((got[1].start_ms, got[1].end_ms), (1000, 1500));
    }

    #[test]
    fn ass_escapes_text_and_scales_to_canvas() {
        let doc = ass(
            Frame::Vertical,
            &[TimedLine {
                start_ms: 0,
                end_ms: 61_234,
                text: "a {b} \\c\nd".into(),
            }],
        );
        assert!(doc.contains("PlayResX: 1080\nPlayResY: 1920"));
        assert!(doc.contains("Dialogue: 0,0:00:00.00,0:01:01.23,Caption,,0,0,0,,a ｛b｝ ⧵c\\Nd"));
        assert!(
            doc.contains(",422,1\n"),
            "vertical captions sit above platform buttons"
        );
    }

    #[test]
    fn validation_rejects_unknown_sources_and_bad_lines() {
        let good = TimedLine {
            start_ms: 0,
            end_ms: 10,
            text: "x".into(),
        };
        let spec = |source: &str, line: TimedLine| OutputSpec {
            captions: vec![CaptionTrack {
                source_id: source.into(),
                label: "a.srt".into(),
                lines: vec![line],
            }],
            ..OutputSpec::default()
        };
        let ids = ["s1"];
        assert!(spec("s1", good.clone())
            .validate(ids.iter().copied())
            .is_ok());
        assert!(spec("s2", good.clone())
            .validate(ids.iter().copied())
            .is_err());
        let empty = TimedLine {
            text: " ".into(),
            ..good
        };
        assert!(spec("s1", empty).validate(ids.iter().copied()).is_err());
    }

    #[test]
    fn default_shard_key_is_unchanged() {
        let audio = crate::domain::AudioPolicy::Mute;
        let legacy = crate::media::digest(
            &serde_json::to_vec(&(
                "h264-640x360-fps30-aac48k-stereo-v1",
                "abc",
                1u64,
                2u64,
                audio,
            ))
            .unwrap(),
        );
        assert_eq!(
            shard_key("abc", 1, 2, audio, &OutputSpec::default(), "s").unwrap(),
            legacy
        );
        let vertical = OutputSpec {
            frame: Frame::Vertical,
            ..OutputSpec::default()
        };
        assert_ne!(
            shard_key("abc", 1, 2, audio, &vertical, "s").unwrap(),
            legacy
        );
    }
}
