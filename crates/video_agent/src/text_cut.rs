//! Cut by text: turn transcript word selections into clip in/out points on the
//! source's frame grid. Pure functions over a draft plan; saving still goes
//! through the revision-bound `Workspace::save_plan`, which revokes approval.
use crate::domain::*;
use crate::store::invalid;
use crate::transcript::Transcript;
use serde::Serialize;
use std::time::Duration;

/// A clip shorter than this is not exportable.
const MIN_CLIP_MS: u64 = 100;

/// Constant frame grid: `num/den` frames per second, the first frame shown
/// `offset_us` microseconds after the file's start.
///
/// Clip times are integer milliseconds from the file's start, and a clip
/// `[start, end)` contains the frames whose time `t` satisfies
/// `start <= t < end`. Frame `k` starts at `offset + k * den / num` seconds;
/// its boundary in integer milliseconds is the floor of that time, so a clip
/// starting there includes frame `k` and excludes frame `k - 1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FrameGrid {
    pub num: u32,
    pub den: u32,
    pub offset_us: u64,
    /// The average rate differs from the nominal one: boundaries follow the
    /// nominal grid and may be off by a frame on variable-frame-rate video.
    pub variable: bool,
}

impl FrameGrid {
    pub fn new(num: u32, den: u32, variable: bool) -> Result<Self> {
        // 1 to 1000 frames per second with a sane rational.
        if num == 0
            || den == 0
            || num > 1_000_000
            || den > 1_000_000
            || num < den
            || num / den > 1000
        {
            return Err(invalid("Unsupported source frame rate"));
        }
        Ok(Self {
            num,
            den,
            offset_us: 0,
            variable,
        })
    }

    /// The same grid with the first frame `offset_us` after the file start
    /// (at most 10 s).
    pub fn with_offset_us(self, offset_us: u64) -> Result<Self> {
        if offset_us > 10_000_000 {
            return Err(invalid("Unsupported video start offset"));
        }
        Ok(Self { offset_us, ..self })
    }

    /// Probe a source; the caller has verified the source fingerprint.
    pub fn probe(asset: &Asset, cancel: &CancelToken, timeout: Duration) -> Result<Self> {
        let (num, den, variable, offset) = crate::media::frame_rate(&asset.path, cancel, timeout)?;
        Self::new(num, den, variable)?.with_offset_us(offset)
    }

    /// Frame start times scaled by `num`, in microseconds: `offset*num + k*1e6*den`.
    fn scaled(&self, frame: u128) -> u128 {
        u128::from(self.offset_us) * u128::from(self.num) + frame * 1_000_000 * u128::from(self.den)
    }

    fn boundary(&self, frame: u128) -> u64 {
        (self.scaled(frame) / (1000 * u128::from(self.num))) as u64
    }

    /// The boundary of the frame showing at `ms`: the latest boundary <= `ms`,
    /// or 0 before the first frame.
    pub fn floor_ms(&self, ms: u64) -> u64 {
        // Largest k with boundary(k) <= ms, i.e. scaled(k) < (ms + 1) * 1000 * num.
        let limit = (u128::from(ms) + 1) * 1000 * u128::from(self.num);
        let origin = self.scaled(0);
        if limit <= origin {
            return 0;
        }
        let step = 1_000_000 * u128::from(self.den);
        self.boundary((limit - origin).div_ceil(step) - 1)
    }

    /// The earliest boundary >= `ms`.
    pub fn ceil_ms(&self, ms: u64) -> u64 {
        // Smallest k with scaled(k) >= ms * 1000 * num.
        let need = u128::from(ms) * 1000 * u128::from(self.num);
        let step = 1_000_000 * u128::from(self.den);
        self.boundary(need.saturating_sub(self.scaled(0)).div_ceil(step))
    }

    pub fn is_boundary(&self, ms: u64) -> bool {
        self.floor_ms(ms) == ms
    }

    /// Display rate in frames per second.
    pub fn fps(&self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }
}

/// Inclusive word ranges of sentences: a sentence ends at terminal punctuation
/// or where the engine started a new segment.
pub fn sentences(transcript: &Transcript) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut first = 0;
    for (index, word) in transcript.words.iter().enumerate() {
        let text = word
            .text
            .trim_end_matches(['"', '\'', ')', '”', '’', '」', '』']);
        let terminal = text.ends_with(['.', '?', '!', '…', '。', '！', '？']);
        let segment_ends = transcript
            .words
            .get(index + 1)
            .is_none_or(|next| next.segment != word.segment);
        if terminal || segment_ends {
            out.push((first, index));
            first = index + 1;
        }
    }
    out
}

/// What a text edit did, for the caller to report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TextCut {
    pub clip_id: String,
    pub start_ms: u64,
    pub end_ms: u64,
    /// Set when deleting words from the middle split the clip in two.
    pub split_clip_id: Option<String>,
}

fn words(
    transcript: &Transcript,
    first: usize,
    last: usize,
) -> Result<&[crate::transcript::TranscriptWord]> {
    if first > last || last >= transcript.words.len() {
        return Err(invalid(
            "Select words that exist in this source's transcript",
        ));
    }
    Ok(&transcript.words[first..=last])
}

fn clip_index(plan: &EditPlan, clip_id: &str, transcript: &Transcript) -> Result<usize> {
    let index = plan
        .clips
        .iter()
        .position(|c| c.id == clip_id)
        .ok_or_else(|| invalid("Unknown clip"))?;
    if plan.clips[index].source_id != transcript.source_id {
        return Err(invalid("That transcript belongs to another source"));
    }
    Ok(index)
}

/// Set a clip's in/out points to the frame boundaries around words
/// `first..=last`: in at the frame showing the first word's start, out after
/// the frame showing the last word's end. A selection shorter than 0.1 s is
/// extended to the next boundary past 0.1 s.
pub fn keep_words(
    plan: &mut EditPlan,
    clip_id: &str,
    transcript: &Transcript,
    grid: FrameGrid,
    first: usize,
    last: usize,
    limits: &Limits,
) -> Result<TextCut> {
    let index = clip_index(plan, clip_id, transcript)?;
    let span = words(transcript, first, last)?;
    let duration = transcript.source_duration_ms;
    let start = grid.floor_ms(span[0].start_ms);
    let mut end = grid.ceil_ms(span[span.len() - 1].end_ms).min(duration);
    if end < start + MIN_CLIP_MS {
        end = grid.ceil_ms(start + MIN_CLIP_MS).min(duration);
    }
    if end < start + MIN_CLIP_MS {
        return Err(invalid(
            "The selection is too close to the end of the source",
        ));
    }
    if end - start > limits.max_clip_ms {
        return Err(invalid(format!(
            "The selection lasts {:.2} s; a clip may last at most {:.2} s",
            (end - start) as f64 / 1000.0,
            limits.max_clip_ms as f64 / 1000.0
        )));
    }
    let clip = &mut plan.clips[index];
    clip.start_ms = start;
    clip.end_ms = end;
    clip.human_modified = true;
    Ok(TextCut {
        clip_id: clip.id.clone(),
        start_ms: start,
        end_ms: end,
        split_clip_id: None,
    })
}

/// Remove words `first..=last` from a clip, cutting on frame boundaries just
/// outside them. Words at the head or tail trim the clip; words in the middle
/// split it, keeping the original clip (and its provenance) for the part
/// before and adding a MANUAL clip for the part after. A remaining piece
/// shorter than 0.1 s is dropped.
pub fn delete_words(
    plan: &mut EditPlan,
    clip_id: &str,
    transcript: &Transcript,
    grid: FrameGrid,
    first: usize,
    last: usize,
) -> Result<TextCut> {
    let index = clip_index(plan, clip_id, transcript)?;
    let span = words(transcript, first, last)?;
    let clip = plan.clips[index].clone();
    let cut_start = grid.floor_ms(span[0].start_ms).max(clip.start_ms);
    let cut_end = grid.ceil_ms(span[span.len() - 1].end_ms).min(clip.end_ms);
    if cut_start >= cut_end {
        return Err(invalid("Those words are not inside this clip"));
    }
    let head = (cut_start >= clip.start_ms + MIN_CLIP_MS).then_some((clip.start_ms, cut_start));
    let tail = (clip.end_ms >= cut_end + MIN_CLIP_MS).then_some((cut_end, clip.end_ms));
    let quote = transcript.quote(first, last + 1).unwrap_or_default();
    match (head, tail) {
        (None, None) => Err(invalid(
            "Deleting these words leaves less than 0.1 s; delete the whole clip instead",
        )),
        (Some((start, end)), None) | (None, Some((start, end))) => {
            let kept = &mut plan.clips[index];
            kept.start_ms = start;
            kept.end_ms = end;
            kept.human_modified = true;
            Ok(TextCut {
                clip_id: kept.id.clone(),
                start_ms: start,
                end_ms: end,
                split_clip_id: None,
            })
        }
        (Some((head_start, head_end)), Some((tail_start, tail_end))) => {
            let id = (1..)
                .map(|n| format!("text-cut-{n}"))
                .find(|id| plan.clips.iter().all(|c| &c.id != id))
                .unwrap_or_default();
            let kept = &mut plan.clips[index];
            kept.start_ms = head_start;
            kept.end_ms = head_end;
            kept.human_modified = true;
            plan.clips.insert(
                index + 1,
                Clip {
                    id: id.clone(),
                    source_id: clip.source_id.clone(),
                    start_ms: tail_start,
                    end_ms: tail_end,
                    reason: format!(
                        "MANUAL: rest of {} after deleting “{}”",
                        clip.id,
                        shorten(&quote, 200)
                    ),
                    uncertainty: "Human text edit. No model judged this exact interval.".into(),
                    evidence_ids: vec![],
                    human_modified: true,
                    citation: None,
                },
            );
            Ok(TextCut {
                clip_id: clip.id,
                start_ms: head_start,
                end_ms: head_end,
                split_clip_id: Some(id),
            })
        }
    }
}

fn shorten(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::{simulated_transcript, SimulatedSpeech, SpeechEngine};

    fn asset() -> Asset {
        Asset {
            id: "source-1".into(),
            path: "unused".into(),
            sha256: "ab".repeat(32),
            size: 1,
            modified_ns: 0,
            duration_ms: 10_000,
            width: 16,
            height: 16,
            has_audio: true,
        }
    }

    fn transcript(text: &str, start: u64, end: u64) -> Transcript {
        let engine = SimulatedSpeech::new(vec![]);
        Transcript::from_raw(
            &asset(),
            engine.identity(),
            simulated_transcript(text, start, end),
        )
        .unwrap()
    }

    fn plan(start: u64, end: u64) -> EditPlan {
        EditPlan {
            revision: 1,
            clips: vec![Clip {
                id: "clip-1".into(),
                source_id: "source-1".into(),
                start_ms: start,
                end_ms: end,
                reason: "model reason".into(),
                uncertainty: "model uncertainty".into(),
                evidence_ids: vec!["source-1-1000".into()],
                human_modified: false,
                citation: Some(TranscriptCitation {
                    transcript_sha256: "cd".repeat(32),
                    first_word: 0,
                    last_word: 1,
                }),
            }],
            summary: "s".into(),
            audio_policy: AudioPolicy::PreserveWithSilence,
            output: Default::default(),
        }
    }

    const NTSC: FrameGrid = FrameGrid {
        num: 30000,
        den: 1001,
        offset_us: 0,
        variable: false,
    };
    const PAL: FrameGrid = FrameGrid {
        num: 25,
        den: 1,
        offset_us: 0,
        variable: false,
    };

    #[test]
    fn snapping_lands_on_frame_boundaries_and_is_idempotent() {
        // 29.97 fps: frames start at 0, 33.367, 66.733, 100.1 ms, so their
        // integer boundaries are 0, 33, 66, 100.
        assert_eq!(NTSC.floor_ms(0), 0);
        assert_eq!(NTSC.floor_ms(32), 0);
        assert_eq!(NTSC.floor_ms(33), 33);
        assert_eq!(NTSC.floor_ms(65), 33);
        assert_eq!(NTSC.floor_ms(66), 66);
        assert_eq!(NTSC.floor_ms(101), 100);
        assert_eq!(NTSC.ceil_ms(1), 33);
        assert_eq!(NTSC.ceil_ms(33), 33);
        assert_eq!(NTSC.ceil_ms(34), 66);
        assert_eq!(PAL.floor_ms(79), 40);
        assert_eq!(PAL.floor_ms(80), 80);
        assert_eq!(PAL.ceil_ms(81), 120);
        // Video starting 23 ms into the file: frames at 23, 63, 103 ms.
        let late = PAL.with_offset_us(23_000).unwrap();
        assert_eq!(late.floor_ms(10), 0, "before the first frame");
        assert_eq!(late.ceil_ms(10), 23);
        assert_eq!(late.floor_ms(62), 23);
        assert_eq!(late.floor_ms(63), 63);
        assert_eq!(late.ceil_ms(24), 63);
        assert!(PAL.with_offset_us(10_000_001).is_err());
        let late_ntsc = NTSC.with_offset_us(21_333).unwrap();
        for grid in [
            NTSC,
            PAL,
            late,
            late_ntsc,
            FrameGrid::new(24000, 1001, false).unwrap(),
        ] {
            for ms in (0..20_000).step_by(7) {
                let down = grid.floor_ms(ms);
                let up = grid.ceil_ms(ms);
                assert!(down <= ms && ms <= up, "{grid:?} {ms}");
                assert!(grid.is_boundary(down) && grid.is_boundary(up));
                assert_eq!(grid.floor_ms(down), down);
                assert_eq!(grid.ceil_ms(up), up);
                // No boundary lies strictly between floor and ceil.
                assert!(up == down || grid.ceil_ms(down + 1) == up);
            }
        }
        // A clip starting at boundary k keeps frame k and drops frame k - 1;
        // ending at boundary m drops frame m.
        for k in 1..300u128 {
            let exact = |frame: u128| frame as f64 * 1000.0 * 1001.0 / 30000.0;
            let boundary = NTSC.boundary(k);
            assert!(exact(k) >= boundary as f64 && exact(k - 1) < boundary as f64);
        }
        assert!(FrameGrid::new(0, 1, false).is_err());
        assert!(FrameGrid::new(30, 0, false).is_err());
        assert!(FrameGrid::new(1, 2, false).is_err(), "below 1 fps");
        assert!(FrameGrid::new(2_000, 1, false).is_err());
    }

    #[test]
    fn selecting_words_sets_frame_accurate_in_and_out_points() {
        // Eight 500 ms words from 517 ms: "Welcome" 517-1017 ... "up." 4017-4517.
        let text = transcript("Welcome to the demo. The bunny wakes up.", 517, 4517);
        let mut draft = plan(0, 3000);
        let cut = keep_words(&mut draft, "clip-1", &text, NTSC, 4, 7, &Limits::default()).unwrap();
        let clip = &draft.clips[0];
        assert_eq!((clip.start_ms, clip.end_ms), (cut.start_ms, cut.end_ms));
        assert!(NTSC.is_boundary(clip.start_ms) && NTSC.is_boundary(clip.end_ms));
        assert!(
            clip.start_ms <= text.words[4].start_ms && text.words[4].start_ms - clip.start_ms < 34
        );
        assert!(clip.end_ms >= text.words[7].end_ms && clip.end_ms - text.words[7].end_ms < 34);
        assert!(clip.human_modified);
        assert_eq!(clip.reason, "model reason", "provenance is kept");
        assert!(clip.citation.is_some());
        // Too long for the per-clip cap.
        let limits = Limits {
            max_clip_ms: 1000,
            ..Limits::default()
        };
        assert!(keep_words(&mut draft, "clip-1", &text, NTSC, 0, 7, &limits).is_err());
        // Out of range, reversed, unknown clip.
        assert!(keep_words(&mut draft, "clip-1", &text, NTSC, 0, 8, &Limits::default()).is_err());
        assert!(keep_words(&mut draft, "clip-1", &text, NTSC, 3, 2, &Limits::default()).is_err());
        assert!(keep_words(&mut draft, "clip-9", &text, NTSC, 0, 1, &Limits::default()).is_err());
        // A very short word is extended to at least 0.1 s on the grid.
        let short = transcript("Hi.", 1000, 1040);
        keep_words(&mut draft, "clip-1", &short, PAL, 0, 0, &Limits::default()).unwrap();
        assert_eq!(
            (draft.clips[0].start_ms, draft.clips[0].end_ms),
            (1000, 1120)
        );
    }

    #[test]
    fn deleting_a_sentence_trims_or_splits_on_frame_boundaries() {
        let text = transcript("One two three. Four five six. Seven eight nine.", 0, 9000);
        assert_eq!(sentences(&text), vec![(0, 2), (3, 5), (6, 8)]);
        // Head sentence: trims the in point.
        let mut draft = plan(0, 9000);
        let cut = delete_words(&mut draft, "clip-1", &text, PAL, 0, 2).unwrap();
        assert_eq!(
            (cut.start_ms, cut.end_ms, cut.split_clip_id),
            (3000, 9000, None)
        );
        // Tail sentence: trims the out point.
        let mut draft = plan(0, 9000);
        delete_words(&mut draft, "clip-1", &text, PAL, 6, 8).unwrap();
        assert_eq!((draft.clips[0].start_ms, draft.clips[0].end_ms), (0, 6000));
        // Middle sentence: splits; the original keeps its provenance.
        let mut draft = plan(0, 9000);
        let cut = delete_words(&mut draft, "clip-1", &text, NTSC, 3, 5).unwrap();
        assert_eq!(draft.clips.len(), 2);
        let (head, tail) = (&draft.clips[0], &draft.clips[1]);
        assert_eq!(head.id, "clip-1");
        assert_eq!(head.evidence_ids, vec!["source-1-1000".to_string()]);
        assert!(head.citation.is_some() && head.human_modified);
        assert_eq!(Some(tail.id.clone()), cut.split_clip_id);
        assert!(tail.reason.starts_with("MANUAL") && tail.reason.contains("Four five six."));
        assert!(tail.evidence_ids.is_empty() && tail.citation.is_none());
        for ms in [head.start_ms, head.end_ms, tail.start_ms, tail.end_ms] {
            assert!(NTSC.is_boundary(ms) || ms == 9000, "{ms}");
        }
        // The deleted words are gone; their neighbours stay whole.
        assert!(head.end_ms <= text.words[3].start_ms && head.end_ms >= text.words[2].end_ms - 34);
        assert!(
            tail.start_ms >= text.words[5].end_ms && tail.start_ms <= text.words[6].start_ms + 34
        );
        // Deleting everything is refused; words outside the clip are refused.
        let mut draft = plan(3000, 6000);
        assert!(delete_words(&mut draft, "clip-1", &text, PAL, 3, 5).is_err());
        assert!(delete_words(&mut draft, "clip-1", &text, PAL, 6, 8).is_err());
        // A second split picks a fresh clip ID.
        let mut draft = plan(0, 9000);
        delete_words(&mut draft, "clip-1", &text, PAL, 3, 3).unwrap();
        delete_words(&mut draft, "clip-1", &text, PAL, 1, 1).unwrap();
        let ids: Vec<_> = draft.clips.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["clip-1", "text-cut-2", "text-cut-1"]);
    }

    #[test]
    fn sentences_follow_punctuation_and_engine_segments() {
        let mut text = transcript("Hello there, friend. 你好。 Okay", 0, 4000);
        assert_eq!(sentences(&text), vec![(0, 2), (3, 3), (4, 4)]);
        // A segment change ends a sentence even without punctuation.
        text.words[1].segment = 1;
        text.words[2].segment = 1;
        assert_eq!(sentences(&text)[0], (0, 0));
    }
}
