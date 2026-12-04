//! Local speech transcription as a first-class, verifiable Agent signal.
//!
//! The engine is a fixed `whisper-cli` (whisper.cpp) invocation: no shell, no
//! model-chosen arguments, a bounded timeout and a reaped child on cancel. Model
//! weights are never bundled. Each model file is downloaded only after explicit
//! per-model consent that names its exact size, is checked against a pinned
//! SHA-256 and lives in the application data directory. Transcripts are
//! content-addressed task files whose digest is journaled in `task.json`.
use crate::domain::*;
use crate::media;
use crate::store::{self, invalid};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub const TRANSCRIPT_SCHEMA_VERSION: u32 = 1;
/// Exact Hugging Face commit whose LFS SHA-256 values are pinned below.
pub const MODEL_REVISION: &str = "5359861c739e955e79d9a303bcbc70fb988958b1";
pub const MODEL_REPOSITORY: &str = "ggerganov/whisper.cpp";
pub const DEFAULT_MODEL_ID: &str = "base.en";
pub const SIMULATED_BACKEND: &str = "SIMULATED-TEST-ONLY";
const WHISPER_BACKEND: &str = "whisper.cpp whisper-cli";
const WHISPER_HINT: &str = "install whisper.cpp, e.g. `brew install whisper-cpp`, or set VIDEO_AGENT_WHISPER_CLI to its absolute path";
pub(crate) const MAX_TRANSCRIPT_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ENGINE_JSON_BYTES: u64 = 64 * 1024 * 1024;
const MAX_WORDS: usize = 200_000;
const MAX_WORD_BYTES: usize = 256;
const MAX_SEGMENT_BYTES: usize = 8192;
/// Longest source this stage accepts; a longer one needs a different workflow.
pub const MAX_TRANSCRIBE_SOURCE_MS: u64 = 4 * 3600 * 1000;

/// One downloadable ggml model. Values are fixed at compile time; nothing here
/// is read from the network except the bytes whose digest must match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelSpec {
    pub id: &'static str,
    pub file_name: &'static str,
    pub size_bytes: u64,
    pub sha256: &'static str,
    pub english_only: bool,
}

pub const MODELS: &[ModelSpec] = &[
    ModelSpec {
        id: "tiny.en",
        file_name: "ggml-tiny.en.bin",
        size_bytes: 77_704_715,
        sha256: "921e4cf8686fdd993dcd081a5da5b6c365bfde1162e72b08d75ac75289920b1f",
        english_only: true,
    },
    ModelSpec {
        id: "base.en",
        file_name: "ggml-base.en.bin",
        size_bytes: 147_964_211,
        sha256: "a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002",
        english_only: true,
    },
    ModelSpec {
        id: "small.en",
        file_name: "ggml-small.en.bin",
        size_bytes: 487_614_201,
        sha256: "c6138d6d58ecc8322097e0f987c32f1be8bb0a18532a3f88f734d1bbf9c41e5d",
        english_only: true,
    },
    ModelSpec {
        id: "tiny",
        file_name: "ggml-tiny.bin",
        size_bytes: 77_691_713,
        sha256: "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21",
        english_only: false,
    },
    ModelSpec {
        id: "base",
        file_name: "ggml-base.bin",
        size_bytes: 147_951_465,
        sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
        english_only: false,
    },
    ModelSpec {
        id: "small",
        file_name: "ggml-small.bin",
        size_bytes: 487_601_967,
        sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
        english_only: false,
    },
];

impl ModelSpec {
    pub fn find(id: &str) -> Result<&'static ModelSpec> {
        MODELS.iter().find(|m| m.id == id).ok_or_else(|| {
            invalid(format!(
                "Unknown speech model `{id}`. Known models: {}",
                MODELS.iter().map(|m| m.id).collect::<Vec<_>>().join(", ")
            ))
        })
    }

    pub fn url(&self) -> String {
        format!(
            "https://huggingface.co/{MODEL_REPOSITORY}/resolve/{MODEL_REVISION}/{}",
            self.file_name
        )
    }

    /// Decimal megabytes, the unit the consent prompt shows.
    pub fn size_label(&self) -> String {
        format!("{:.1} MB", self.size_bytes as f64 / 1_000_000.0)
    }

    pub fn language_label(&self) -> &'static str {
        if self.english_only {
            "English only"
        } else {
            "multilingual"
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TimestampGranularity {
    /// Per word, merged from the engine's token timestamps.
    Word,
    /// The engine reported only segment times; each segment is one citable unit.
    Segment,
}

/// Recorded with every transcript. It never contains a local path.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EngineIdentity {
    pub backend: String,
    pub version: Option<String>,
    pub executable_sha256: String,
    pub model_id: String,
    pub model_sha256: String,
    pub language: String,
    /// How word times were measured, e.g. `dtw:base.en` for whisper.cpp's
    /// DTW token alignment. Absent for engines that report no method.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word_timing: Option<String>,
}

/// Where word times come from in `whisper-cli -ojf` output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenTiming {
    /// Decoder token offsets. They can stretch a sentence across the silence
    /// or music that follows it, so they are not used for cutting.
    Offsets,
    /// `t_dtw` token times from `--dtw` cross-attention alignment. A word
    /// starts at its first token and ends where the next word starts, or
    /// `MAX_DTW_WORD_MS` later, whichever is first.
    Dtw,
}

/// Longest a DTW-timed word may last when no next word bounds it sooner.
pub const MAX_DTW_WORD_MS: u64 = 1500;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TranscriptWord {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    /// Index into `Transcript::segments`.
    pub segment: u32,
    /// Lowest token probability in the word, 0–1000, when the engine reports one.
    pub confidence_permille: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TranscriptSegment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    /// Half-open word range `[first_word, end_word)`.
    pub first_word: u32,
    pub end_word: u32,
}

/// The persisted transcript of one source. Word indices are positions in `words`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Transcript {
    pub schema_version: u32,
    pub source_id: String,
    pub source_sha256: String,
    pub source_duration_ms: u64,
    pub engine: EngineIdentity,
    pub language: String,
    pub granularity: TimestampGranularity,
    pub words: Vec<TranscriptWord>,
    pub segments: Vec<TranscriptSegment>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptStatus {
    Complete,
    NoAudio,
}

/// Journaled in `task.json`; binds a content-addressed transcript file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TranscriptRecord {
    pub source_id: String,
    pub source_sha256: String,
    pub status: TranscriptStatus,
    pub path: Option<PathBuf>,
    pub sha256: Option<String>,
    pub granularity: Option<TimestampGranularity>,
    pub word_count: u32,
    pub completed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Transcription {
    pub engine: EngineIdentity,
    pub records: Vec<TranscriptRecord>,
}

impl Transcription {
    pub fn record(&self, source_id: &str) -> Option<&TranscriptRecord> {
        self.records.iter().find(|r| r.source_id == source_id)
    }
}

/// Engine output before it is bound to a task source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTranscript {
    pub language: String,
    pub granularity: TimestampGranularity,
    pub words: Vec<TranscriptWord>,
    pub segments: Vec<TranscriptSegment>,
}

/// A local speech recognizer. Implementations must honour `cancel` and `timeout`.
pub trait SpeechEngine: Send + Sync {
    fn identity(&self) -> &EngineIdentity;
    /// Transcribes the asset's first audio stream using only `work_dir` for files.
    fn transcribe(
        &self,
        asset: &Asset,
        work_dir: &Path,
        cancel: &CancelToken,
        timeout: Duration,
    ) -> Result<RawTranscript>;
}

// ---------------------------------------------------------------------------
// Model files: location, explicit download, verification
// ---------------------------------------------------------------------------

/// Application data directory for models; `VIDEO_AGENT_MODEL_DIR` overrides it.
pub fn model_dir() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("VIDEO_AGENT_MODEL_DIR") {
        let dir = PathBuf::from(dir);
        if !dir.is_absolute() {
            return Err(invalid("VIDEO_AGENT_MODEL_DIR must be an absolute path"));
        }
        return Ok(dir);
    }
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or_else(|| invalid("Cannot locate the home directory for model storage"))
    };
    #[cfg(target_os = "macos")]
    let base = home()?.join("Library/Application Support/Video Toolkit");
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| invalid("Cannot locate LOCALAPPDATA for model storage"))?
        .join("Video Toolkit");
    #[cfg(not(any(target_os = "macos", windows)))]
    let base = match std::env::var_os("XDG_DATA_HOME").map(PathBuf::from) {
        Some(dir) if dir.is_absolute() => dir.join("video-toolkit"),
        _ => home()?.join(".local/share/video-toolkit"),
    };
    Ok(base.join("models").join("whisper"))
}

pub fn model_path(spec: &ModelSpec) -> Result<PathBuf> {
    Ok(model_dir()?.join(spec.file_name))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelState {
    Missing,
    /// Expected size on disk; the SHA-256 is re-verified before every use.
    Present,
    /// A file with the wrong size or type; it is never used or overwritten.
    Unexpected,
}

pub fn model_state(spec: &ModelSpec) -> ModelState {
    let Ok(path) = model_path(spec) else {
        return ModelState::Missing;
    };
    match fs::symlink_metadata(&path) {
        Err(_) => ModelState::Missing,
        Ok(m) if m.is_file() && m.len() == spec.size_bytes => ModelState::Present,
        Ok(_) => ModelState::Unexpected,
    }
}

/// Full-content verification against the pinned digest.
pub fn verify_model(spec: &ModelSpec, cancel: &CancelToken, timeout: Duration) -> Result<PathBuf> {
    let path = model_path(spec)?;
    if model_state(spec) != ModelState::Present {
        return Err(invalid(format!(
            "Speech model {} is not downloaded (or has an unexpected size). Download it with explicit consent first.",
            spec.id
        )));
    }
    store::regular(&path)?;
    if media::hash_file_bounded(&path, cancel, timeout)? != spec.sha256 {
        return Err(invalid(format!(
            "Speech model {} does not match its pinned SHA-256; it will not be used. Delete the file and download it again.",
            spec.id
        )));
    }
    Ok(path)
}

/// Explicit, per-model consent. `accepted_bytes` must equal the size shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadConsent {
    pub model_id: String,
    pub accepted_bytes: u64,
}

impl DownloadConsent {
    pub fn for_model(spec: &ModelSpec) -> Self {
        Self {
            model_id: spec.id.into(),
            accepted_bytes: spec.size_bytes,
        }
    }
}

fn allowed_download_host(host: &str) -> bool {
    host == "huggingface.co"
        || host.ends_with(".huggingface.co")
        || host == "hf.co"
        || host.ends_with(".hf.co")
}

/// Downloads one model after explicit consent, verifying size and SHA-256 while
/// streaming, then publishes it without overwriting. `progress(done, total)` is
/// called from this thread.
pub fn download_model(
    spec: &ModelSpec,
    consent: &DownloadConsent,
    cancel: &CancelToken,
    progress: &dyn Fn(u64, u64),
) -> Result<PathBuf> {
    if consent.model_id != spec.id || consent.accepted_bytes != spec.size_bytes {
        return Err(invalid(format!(
            "Download refused: explicit consent must name model {} and its exact size of {} bytes ({})",
            spec.id,
            spec.size_bytes,
            spec.size_label()
        )));
    }
    cancel.check()?;
    let dir = model_dir()?;
    let path = dir.join(spec.file_name);
    match model_state(spec) {
        ModelState::Present => {
            // Already here: verify instead of downloading again.
            return verify_model(spec, cancel, Duration::from_secs(600));
        }
        ModelState::Unexpected => {
            return Err(invalid(format!(
                "A different file already exists at the model location for {}; it was not replaced. Remove it to download again.",
                spec.id
            )))
        }
        ModelState::Missing => {}
    }
    fs::create_dir_all(&dir)?;
    // Generous for slow links, bounded so a stalled transfer cannot hang forever.
    let timeout = Duration::from_secs((spec.size_bytes / 100_000).clamp(600, 7200));
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(20))
        .user_agent("video-toolkit-model-download")
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let allowed = attempt.previous().len() < 5
                && attempt.url().scheme() == "https"
                && attempt.url().host_str().is_some_and(allowed_download_host);
            if allowed {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|_| invalid("Cannot initialize the verified-TLS download client"))?;
    let mut response = client
        .get(spec.url())
        .send()
        .map_err(|_| invalid("Model download failed to connect or timed out"))?;
    if !response.status().is_success() {
        return Err(invalid(format!(
            "Model download returned HTTP {}",
            response.status().as_u16()
        )));
    }
    let mut temporary = tempfile::Builder::new()
        .prefix(".download-")
        .tempfile_in(&dir)?;
    let mut hasher = Sha256::new();
    let mut done = 0u64;
    let mut buffer = vec![0u8; 256 * 1024];
    progress(0, spec.size_bytes);
    loop {
        cancel.check()?;
        let count = response
            .read(&mut buffer)
            .map_err(|_| invalid("Model download was interrupted"))?;
        if count == 0 {
            break;
        }
        done += count as u64;
        if done > spec.size_bytes {
            return Err(invalid(
                "Model download exceeded its pinned size; discarded",
            ));
        }
        hasher.update(&buffer[..count]);
        temporary.write_all(&buffer[..count])?;
        progress(done, spec.size_bytes);
    }
    if done != spec.size_bytes || hex::encode(hasher.finalize()) != spec.sha256 {
        return Err(invalid(
            "Downloaded model does not match its pinned size and SHA-256; discarded",
        ));
    }
    temporary.as_file().sync_all()?;
    temporary.persist_noclobber(&path).map_err(|e| e.error)?;
    #[cfg(unix)]
    File::open(&dir)?.sync_all()?;
    let provenance = serde_json::json!({
        "model_id": spec.id, "file_name": spec.file_name, "size_bytes": spec.size_bytes,
        "sha256": spec.sha256, "repository": MODEL_REPOSITORY, "revision": MODEL_REVISION,
        "url": spec.url(), "downloaded_at": store::now(),
        "consent": "explicit per-model download consent naming this exact size",
    });
    let mut record = tempfile::NamedTempFile::new_in(&dir)?;
    serde_json::to_writer_pretty(&mut record, &provenance)?;
    record.write_all(b"\n")?;
    record.as_file().sync_all()?;
    let _ = record.persist(dir.join(format!("{}.provenance.json", spec.file_name)));
    Ok(path)
}

// ---------------------------------------------------------------------------
// whisper-cli engine
// ---------------------------------------------------------------------------

/// A located `whisper-cli` with a verified model.
pub struct WhisperCli {
    executable: PathBuf,
    model: &'static ModelSpec,
    model_path: PathBuf,
    threads: usize,
    identity: EngineIdentity,
}

fn executable_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["whisper-cli.exe"]
    } else {
        // `whisper-cpp` is the older Homebrew name of the same CLI.
        &["whisper-cli", "whisper-cpp"]
    }
}

/// `VIDEO_AGENT_WHISPER_CLI`, then the first match on `PATH`.
pub fn find_whisper_cli() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("VIDEO_AGENT_WHISPER_CLI") {
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return Err(invalid("VIDEO_AGENT_WHISPER_CLI must be an absolute path"));
        }
        let path = fs::canonicalize(&path)?;
        store::regular(&path)?;
        return Ok(path);
    }
    let search = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&search).filter(|d| d.is_absolute()) {
        for name in executable_names() {
            let candidate = dir.join(name);
            if let Ok(path) = fs::canonicalize(&candidate) {
                if path.is_file() {
                    return Ok(path);
                }
            }
        }
    }
    Err(invalid(format!(
        "Local transcription needs whisper-cli: {WHISPER_HINT}"
    )))
}

fn checked_language(spec: &ModelSpec, language: Option<&str>) -> Result<String> {
    let language = language.map(str::trim).filter(|l| !l.is_empty());
    if spec.english_only {
        return match language {
            None | Some("en") => Ok("en".into()),
            Some(_) => Err(invalid(format!(
                "Model {} is English-only; choose a multilingual model for another language",
                spec.id
            ))),
        };
    }
    let language = language.unwrap_or("auto");
    if language == "auto"
        || ((2..=3).contains(&language.len()) && language.bytes().all(|c| c.is_ascii_lowercase()))
    {
        Ok(language.into())
    } else {
        Err(invalid(
            "Language must be `auto` or a 2–3 letter lowercase code such as `en`",
        ))
    }
}

impl WhisperCli {
    /// Locates the CLI, verifies the model digest and records a path-free identity.
    pub fn locate(model_id: &str, language: Option<&str>, cancel: &CancelToken) -> Result<Self> {
        let model = ModelSpec::find(model_id)?;
        let language = checked_language(model, language)?;
        let executable = find_whisper_cli()?;
        let model_path = verify_model(model, cancel, Duration::from_secs(600))?;
        let executable_sha256 =
            media::hash_file_bounded(&executable, cancel, Duration::from_secs(60))?;
        let version = media::run_tool(
            Command::new(&executable).arg("--version"),
            cancel,
            Duration::from_secs(15),
            WHISPER_HINT,
        )
        .ok()
        .and_then(|(stdout, _)| {
            let text = String::from_utf8_lossy(&stdout);
            text.lines()
                .find_map(|line| line.strip_prefix("whisper.cpp version:"))
                .map(|v| v.trim().to_string())
                .filter(|v| {
                    !v.is_empty()
                        && v.len() <= 64
                        && v.bytes().all(|c| c.is_ascii_graphic() || c == b' ')
                })
        });
        let threads = std::thread::available_parallelism()
            .map_or(2, |n| n.get())
            .clamp(1, 8);
        Ok(Self {
            identity: EngineIdentity {
                backend: WHISPER_BACKEND.into(),
                version,
                executable_sha256,
                model_id: model.id.into(),
                model_sha256: model.sha256.into(),
                language,
                word_timing: Some(format!("dtw:{}", model.id)),
            },
            executable,
            model,
            model_path,
            threads,
        })
    }
}

impl SpeechEngine for WhisperCli {
    fn identity(&self) -> &EngineIdentity {
        &self.identity
    }

    fn transcribe(
        &self,
        asset: &Asset,
        work_dir: &Path,
        cancel: &CancelToken,
        timeout: Duration,
    ) -> Result<RawTranscript> {
        let started = Instant::now();
        let remaining = || timeout.saturating_sub(started.elapsed());
        // Re-verify both binaries against the identity recorded for this task.
        if media::hash_file_bounded(&self.model_path, cancel, remaining())? != self.model.sha256 {
            return Err(invalid("Speech model changed after verification"));
        }
        if media::hash_file_bounded(&self.executable, cancel, remaining())?
            != self.identity.executable_sha256
        {
            return Err(invalid("whisper-cli changed after verification"));
        }
        let wav = work_dir.join("speech.wav");
        media::speech_audio(&asset.path, &wav, cancel, remaining())?;
        let output_base = work_dir.join("transcript");
        media::run_tool(
            Command::new(&self.executable)
                .arg("-m")
                .arg(&self.model_path)
                .arg("-f")
                .arg(&wav)
                .args(["-l", &self.identity.language])
                .args(["-t", &self.threads.to_string()])
                // DTW token alignment needs flash attention off. The model ids
                // in `MODELS` are whisper.cpp's alignment-head preset names.
                .args(["-nfa", "--dtw", self.model.id])
                .args(["-ojf", "-np", "-of"])
                .arg(&output_base),
            cancel,
            remaining(),
            WHISPER_HINT,
        )?;
        let json = work_dir.join("transcript.json");
        store::regular(&json)?;
        if json.metadata()?.len() > MAX_ENGINE_JSON_BYTES {
            return Err(invalid("whisper-cli output exceeds its size limit"));
        }
        let mut bytes = Vec::new();
        File::open(&json)?.read_to_end(&mut bytes)?;
        let mut raw = parse_whisper_json(&bytes, asset.duration_ms, TokenTiming::Dtw)?;
        if self.identity.language != "auto" {
            raw.language = self.identity.language.clone();
        }
        Ok(raw)
    }
}

// ---------------------------------------------------------------------------
// Parsing and validation
// ---------------------------------------------------------------------------

fn is_special_token(text: &str) -> bool {
    (text.starts_with("[_") && text.ends_with(']'))
        || (text.starts_with("<|") && text.ends_with("|>"))
}

/// Scripts written without spaces between words: each token is its own unit.
fn is_unspaced_script(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF
        | 0xAC00..=0xD7AF | 0x0E00..=0x0E7F | 0x0E80..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF)
}

fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

fn offset_ms(value: &Value, duration_ms: u64) -> Option<u64> {
    value.as_i64().map(|ms| (ms.max(0) as u64).min(duration_ms))
}

fn truncate_bytes(text: &str, limit: usize) -> String {
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

/// Parses `whisper-cli -ojf` JSON into word units (or segment units when the
/// engine reported no token timestamps), clamped to the source duration and
/// normalized to be monotonic. It never invents text. With
/// `TokenTiming::Dtw` every spoken token must carry a `t_dtw` time, or the
/// output is refused rather than silently timed from decoder offsets.
pub fn parse_whisper_json(
    bytes: &[u8],
    source_duration_ms: u64,
    timing: TokenTiming,
) -> Result<RawTranscript> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|_| invalid("whisper-cli produced invalid JSON"))?;
    let segments_in = value["transcription"]
        .as_array()
        .ok_or_else(|| invalid("whisper-cli JSON has no transcription array"))?;
    let language = value["result"]["language"]
        .as_str()
        .filter(|l| (2..=8).contains(&l.len()) && l.bytes().all(|c| c.is_ascii_alphabetic()))
        .unwrap_or("unknown")
        .to_ascii_lowercase();
    // Word granularity only if every content token has timestamps.
    let word_level = segments_in.iter().all(|segment| {
        segment["tokens"].as_array().is_some_and(|tokens| {
            tokens.iter().all(|t| {
                let text = t["text"].as_str().unwrap_or("");
                is_special_token(text)
                    || t["offsets"]["from"].is_i64() && t["offsets"]["to"].is_i64()
            })
        })
    });
    let dtw = timing == TokenTiming::Dtw;
    if dtw {
        let content_tokens = segments_in
            .iter()
            .flat_map(|segment| segment["tokens"].as_array().into_iter().flatten())
            .filter(|t| {
                let text = t["text"].as_str().unwrap_or("");
                !is_special_token(text) && !clean(text).trim().is_empty()
            });
        let mut timed = content_tokens
            .map(|token| token["t_dtw"].as_i64().is_some_and(|cs| cs >= 0))
            .collect::<Vec<_>>();
        timed.push(word_level);
        if timed.contains(&false) {
            return Err(invalid(
                "whisper-cli reported no DTW word timing; install a whisper.cpp build that supports --dtw (validated with 1.9.6)",
            ));
        }
    }
    let mut words: Vec<TranscriptWord> = Vec::new();
    let mut segments: Vec<TranscriptSegment> = Vec::new();
    let mut last_start = 0u64;
    for segment in segments_in {
        let (Some(seg_from), Some(seg_to)) = (
            offset_ms(&segment["offsets"]["from"], source_duration_ms),
            offset_ms(&segment["offsets"]["to"], source_duration_ms),
        ) else {
            return Err(invalid("whisper-cli segment lacks millisecond offsets"));
        };
        let text = truncate_bytes(
            clean(segment["text"].as_str().unwrap_or("")).trim(),
            MAX_SEGMENT_BYTES,
        );
        let index = segments.len() as u32;
        let first_word = words.len() as u32;
        if word_level {
            let mut current: Option<TranscriptWord> = None;
            for token in segment["tokens"].as_array().into_iter().flatten() {
                let raw = token["text"].as_str().unwrap_or("");
                if is_special_token(raw) {
                    continue;
                }
                let token_text = clean(raw);
                if token_text.trim().is_empty() {
                    continue;
                }
                let from = if dtw {
                    // Centiseconds; checked above to be present and non-negative.
                    token["t_dtw"].as_i64().map_or(seg_from, |cs| {
                        (cs.max(0) as u64 * 10).min(source_duration_ms)
                    })
                } else {
                    offset_ms(&token["offsets"]["from"], source_duration_ms).unwrap_or(seg_from)
                };
                let to = if dtw {
                    from // replaced below, once the next word's start is known
                } else {
                    offset_ms(&token["offsets"]["to"], source_duration_ms).unwrap_or(from)
                };
                let confidence = token["p"]
                    .as_f64()
                    .filter(|p| p.is_finite())
                    .map(|p| (p.clamp(0.0, 1.0) * 1000.0).round() as u16);
                let unspaced = token_text.chars().any(is_unspaced_script);
                let starts_word = token_text.starts_with(' ') || unspaced;
                let continues = current.as_ref().is_some_and(|w| {
                    !starts_word
                        && !w.text.chars().any(is_unspaced_script)
                        && w.text.len() + token_text.len() <= MAX_WORD_BYTES
                });
                if continues {
                    let word = current.as_mut().unwrap();
                    word.text.push_str(&token_text);
                    word.end_ms = word.end_ms.max(to);
                    word.confidence_permille = match (word.confidence_permille, confidence) {
                        (Some(a), Some(b)) => Some(a.min(b)),
                        (a, b) => a.or(b),
                    };
                } else {
                    if let Some(word) = current.take() {
                        words.push(word);
                    }
                    let start = from.max(last_start);
                    last_start = start;
                    current = Some(TranscriptWord {
                        start_ms: start,
                        end_ms: to.max(start),
                        text: truncate_bytes(token_text.trim_start(), MAX_WORD_BYTES),
                        segment: index,
                        confidence_permille: confidence,
                    });
                }
            }
            if let Some(word) = current.take() {
                words.push(word);
            }
            for word in &mut words[first_word as usize..] {
                word.text = word.text.trim().to_string();
            }
        } else if !text.is_empty() {
            let start = seg_from.max(last_start);
            last_start = start;
            words.push(TranscriptWord {
                start_ms: start,
                end_ms: seg_to.max(start),
                text: truncate_bytes(&text, MAX_WORD_BYTES),
                segment: index,
                confidence_permille: None,
            });
        }
        let end_word = words.len() as u32;
        if end_word == first_word {
            continue; // silence / special tokens only: nothing citable
        }
        let span = &words[first_word as usize..];
        // Words are already monotonic, so this stays within [previous start, first word].
        let previous_start = segments.last().map_or(0, |s| s.start_ms);
        let start_ms = seg_from.max(previous_start).min(span[0].start_ms);
        let end_ms = span.iter().map(|w| w.end_ms).fold(seg_to, u64::max);
        segments.push(TranscriptSegment {
            start_ms,
            end_ms,
            text: if text.is_empty() {
                span.iter()
                    .map(|w| w.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                text
            },
            first_word,
            end_word,
        });
        if words.len() > MAX_WORDS {
            return Err(invalid("Transcript exceeds its word limit"));
        }
    }
    if dtw && word_level {
        for i in 0..words.len() {
            let start = words[i].start_ms;
            let bound = words
                .get(i + 1)
                .map_or(source_duration_ms, |next| next.start_ms);
            words[i].end_ms = bound.min(start + MAX_DTW_WORD_MS).max(start);
        }
        for segment in &mut segments {
            segment.start_ms = words[segment.first_word as usize].start_ms;
            segment.end_ms = words[segment.end_word as usize - 1].end_ms;
        }
    }
    Ok(RawTranscript {
        language,
        granularity: if word_level {
            TimestampGranularity::Word
        } else {
            TimestampGranularity::Segment
        },
        words,
        segments,
    })
}

impl Transcript {
    pub fn from_raw(asset: &Asset, engine: &EngineIdentity, raw: RawTranscript) -> Result<Self> {
        let transcript = Self {
            schema_version: TRANSCRIPT_SCHEMA_VERSION,
            source_id: asset.id.clone(),
            source_sha256: asset.sha256.clone(),
            source_duration_ms: asset.duration_ms,
            engine: engine.clone(),
            language: raw.language,
            granularity: raw.granularity,
            words: raw.words,
            segments: raw.segments,
        };
        validate_transcript(&transcript)?;
        Ok(transcript)
    }

    /// Exact text of the half-open word range `[start, end)`.
    pub fn quote(&self, start: usize, end: usize) -> Option<String> {
        (start < end && end <= self.words.len()).then(|| {
            self.words[start..end]
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        })
    }

    pub fn text(&self) -> String {
        self.segments
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn engine_label_ok(text: &str, limit: usize) -> bool {
    !text.is_empty() && text.len() <= limit && !text.chars().any(char::is_control)
}

fn is_digest(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|c| c.is_ascii_hexdigit())
}

/// Deterministic structural validation used on creation and on every read.
pub fn validate_transcript(t: &Transcript) -> Result<()> {
    let bad = |what: &str| invalid(format!("Invalid transcript: {what}"));
    if t.schema_version != TRANSCRIPT_SCHEMA_VERSION {
        return Err(bad("unsupported schema version"));
    }
    if !is_digest(&t.source_sha256)
        || !is_digest(&t.engine.model_sha256)
        || !is_digest(&t.engine.executable_sha256)
        || !engine_label_ok(&t.engine.backend, 64)
        || !engine_label_ok(&t.engine.model_id, 64)
        || !engine_label_ok(&t.engine.language, 8)
        || t.engine
            .word_timing
            .as_deref()
            .is_some_and(|v| !engine_label_ok(v, 64))
        || t.engine
            .version
            .as_deref()
            .is_some_and(|v| !engine_label_ok(v, 64))
        || !engine_label_ok(&t.language, 8)
        || t.source_duration_ms == 0
    {
        return Err(bad("identity"));
    }
    if t.words.len() > MAX_WORDS || t.segments.len() > t.words.len() {
        return Err(bad("size"));
    }
    if t.words.is_empty() != t.segments.is_empty() {
        return Err(bad("words and segments disagree"));
    }
    let mut previous_start = 0u64;
    for word in &t.words {
        if word.text.is_empty()
            || word.text.len() > MAX_WORD_BYTES
            || word.text.chars().any(char::is_control)
            || word.text.trim() != word.text
            || word.start_ms > word.end_ms
            || word.end_ms > t.source_duration_ms
            || word.start_ms < previous_start
            || word.segment as usize >= t.segments.len()
            || word.confidence_permille.is_some_and(|c| c > 1000)
        {
            return Err(bad("word timing or text"));
        }
        previous_start = word.start_ms;
    }
    let mut expected_first = 0u32;
    let mut previous_segment_start = 0u64;
    for (index, segment) in t.segments.iter().enumerate() {
        if segment.first_word != expected_first
            || segment.end_word <= segment.first_word
            || segment.end_word as usize > t.words.len()
            || segment.text.is_empty()
            || segment.text.len() > MAX_SEGMENT_BYTES
            || segment.text.chars().any(char::is_control)
            || segment.start_ms > segment.end_ms
            || segment.end_ms > t.source_duration_ms
            || segment.start_ms < previous_segment_start
            || (t.granularity == TimestampGranularity::Segment
                && segment.end_word != segment.first_word + 1)
        {
            return Err(bad("segment structure"));
        }
        let span = &t.words[segment.first_word as usize..segment.end_word as usize];
        if span.iter().any(|w| {
            w.segment as usize != index
                || w.start_ms < segment.start_ms
                || w.end_ms > segment.end_ms
        }) {
            return Err(bad("word outside its segment"));
        }
        expected_first = segment.end_word;
        previous_segment_start = segment.start_ms;
    }
    if expected_first as usize != t.words.len() {
        return Err(bad("segments do not cover every word"));
    }
    Ok(())
}

/// Structural checks of the journal in `task.json`; no file is read here.
pub(crate) fn validate_transcription(root: &Path, task: &Task) -> Result<()> {
    let Some(transcription) = &task.transcription else {
        return Ok(());
    };
    let engine = &transcription.engine;
    if !is_digest(&engine.model_sha256)
        || !is_digest(&engine.executable_sha256)
        || !engine_label_ok(&engine.backend, 64)
        || !engine_label_ok(&engine.model_id, 64)
        || !engine_label_ok(&engine.language, 8)
        || transcription.records.len() > task.assets.len()
    {
        return Err(invalid("Invalid persisted transcription engine"));
    }
    let mut seen = std::collections::HashSet::new();
    for record in &transcription.records {
        let asset = task
            .assets
            .iter()
            .find(|a| a.id == record.source_id)
            .ok_or_else(|| invalid("Transcript names an unknown source"))?;
        if !seen.insert(&record.source_id) || record.source_sha256 != asset.sha256 {
            return Err(invalid("Invalid persisted transcript identity"));
        }
        match record.status {
            TranscriptStatus::NoAudio => {
                if record.path.is_some()
                    || record.sha256.is_some()
                    || record.granularity.is_some()
                    || record.word_count != 0
                {
                    return Err(invalid("Invalid persisted no-audio transcript record"));
                }
            }
            TranscriptStatus::Complete => {
                let digest = record
                    .sha256
                    .as_deref()
                    .filter(|d| is_digest(d))
                    .ok_or_else(|| invalid("Invalid persisted transcript digest"))?;
                if record.path.as_deref() != Some(&transcript_path(root, &record.source_id, digest))
                    || record.granularity.is_none()
                    || record.word_count as usize > MAX_WORDS
                {
                    return Err(invalid("Invalid persisted transcript record"));
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn transcript_path(root: &Path, source_id: &str, sha256: &str) -> PathBuf {
    root.join("transcripts")
        .join(format!("{source_id}-{sha256}.json"))
}

/// Canonical bytes; the content address is the SHA-256 of exactly these bytes.
pub(crate) fn encode(transcript: &Transcript) -> Result<(Vec<u8>, String)> {
    let mut bytes = serde_json::to_vec_pretty(transcript)?;
    bytes.push(b'\n');
    if bytes.len() as u64 > MAX_TRANSCRIPT_BYTES {
        return Err(invalid("Transcript exceeds its size limit"));
    }
    let digest = media::digest(&bytes);
    Ok((bytes, digest))
}

/// Reads a content-addressed transcript and checks its digest, its binding to
/// the task source and engine, and its structure.
pub(crate) fn read_file(
    path: &Path,
    expected_sha256: &str,
    asset: &Asset,
    engine: &EngineIdentity,
) -> Result<Transcript> {
    store::regular(path)?;
    if path.metadata()?.len() > MAX_TRANSCRIPT_BYTES {
        return Err(invalid("Transcript exceeds its size limit"));
    }
    let mut bytes = Vec::new();
    File::open(path)?.read_to_end(&mut bytes)?;
    if media::digest(&bytes) != expected_sha256 {
        return Err(invalid(
            "Transcript content no longer matches its recorded SHA-256",
        ));
    }
    let transcript: Transcript = serde_json::from_slice(&bytes)?;
    if transcript.source_id != asset.id
        || transcript.source_sha256 != asset.sha256
        || transcript.source_duration_ms != asset.duration_ms
        || &transcript.engine != engine
    {
        return Err(invalid(
            "Transcript belongs to a different source or engine",
        ));
    }
    validate_transcript(&transcript)?;
    Ok(transcript)
}

// ---------------------------------------------------------------------------
// Simulation (tests and offline demos only; always labeled)
// ---------------------------------------------------------------------------

/// Builds a labeled simulated transcript: `text` split on whitespace, words
/// evenly spaced over `[start_ms, end_ms)`, one segment per sentence.
pub fn simulated_transcript(text: &str, start_ms: u64, end_ms: u64) -> RawTranscript {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut words = Vec::new();
    let mut segments: Vec<TranscriptSegment> = Vec::new();
    if tokens.is_empty() || end_ms <= start_ms {
        return RawTranscript {
            language: "en".into(),
            granularity: TimestampGranularity::Word,
            words,
            segments,
        };
    }
    let step = (end_ms - start_ms) / tokens.len() as u64;
    let mut first = 0u32;
    for (index, token) in tokens.iter().enumerate() {
        let start = start_ms + step * index as u64;
        words.push(TranscriptWord {
            start_ms: start,
            end_ms: start + step.max(1).min(end_ms - start),
            text: (*token).to_string(),
            segment: segments.len() as u32,
            confidence_permille: Some(900),
        });
        let sentence_end = token.ends_with(['.', '?', '!']) || index + 1 == tokens.len();
        if sentence_end {
            let span = &words[first as usize..];
            segments.push(TranscriptSegment {
                start_ms: span[0].start_ms,
                end_ms: span.last().unwrap().end_ms,
                text: span
                    .iter()
                    .map(|w| w.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                first_word: first,
                end_word: words.len() as u32,
            });
            first = words.len() as u32;
        }
    }
    RawTranscript {
        language: "en".into(),
        granularity: TimestampGranularity::Word,
        words,
        segments,
    }
}

/// A clearly labeled scripted engine: never claims real speech recognition.
pub struct SimulatedSpeech {
    identity: EngineIdentity,
    scripts: Vec<(String, RawTranscript)>,
    calls: std::sync::atomic::AtomicUsize,
    /// When set, cancels this token after the given number of successful calls.
    pub cancel_after: Option<(usize, CancelToken)>,
}

impl SimulatedSpeech {
    pub fn new(scripts: Vec<(String, RawTranscript)>) -> Self {
        Self {
            identity: EngineIdentity {
                backend: SIMULATED_BACKEND.into(),
                version: Some("scripted".into()),
                executable_sha256: "0".repeat(64),
                model_id: "simulated".into(),
                model_sha256: "0".repeat(64),
                language: "en".into(),
                word_timing: None,
            },
            scripts,
            calls: Default::default(),
            cancel_after: None,
        }
    }

    pub fn with_model_id(mut self, model_id: &str) -> Self {
        self.identity.model_id = model_id.into();
        self
    }

    pub fn calls(&self) -> usize {
        self.calls.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl SpeechEngine for SimulatedSpeech {
    fn identity(&self) -> &EngineIdentity {
        &self.identity
    }

    fn transcribe(
        &self,
        asset: &Asset,
        _work_dir: &Path,
        cancel: &CancelToken,
        _timeout: Duration,
    ) -> Result<RawTranscript> {
        cancel.check()?;
        let done = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let script = self
            .scripts
            .iter()
            .find(|(id, _)| *id == asset.id)
            .map(|(_, raw)| raw.clone())
            .ok_or_else(|| invalid("Simulated engine has no script for this source"))?;
        if let Some((after, token)) = &self.cancel_after {
            if done >= *after {
                token.cancel();
            }
        }
        Ok(script)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(duration_ms: u64) -> Asset {
        Asset {
            id: "source-1".into(),
            path: PathBuf::from("/not/read"),
            sha256: "a".repeat(64),
            size: 1,
            modified_ns: 0,
            duration_ms,
            width: 16,
            height: 16,
            has_audio: true,
        }
    }

    fn engine() -> EngineIdentity {
        SimulatedSpeech::new(vec![]).identity().clone()
    }

    #[test]
    fn registry_pins_unique_models_with_exact_sizes_and_digests() {
        let mut ids = std::collections::HashSet::new();
        for model in MODELS {
            assert!(ids.insert(model.id));
            assert!(is_digest(model.sha256));
            assert!(model.size_bytes > 10_000_000);
            assert!(model
                .url()
                .starts_with("https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c"));
            assert!(model.url().ends_with(model.file_name));
        }
        assert!(ModelSpec::find(DEFAULT_MODEL_ID).is_ok());
        assert!(ModelSpec::find("large-unknown").is_err());
        assert_eq!(ModelSpec::find("base.en").unwrap().size_label(), "148.0 MB");
    }

    #[test]
    fn download_requires_consent_naming_the_exact_model_and_size() {
        let spec = ModelSpec::find("tiny.en").unwrap();
        let none = |_: u64, _: u64| {};
        for consent in [
            DownloadConsent {
                model_id: "tiny.en".into(),
                accepted_bytes: spec.size_bytes - 1,
            },
            DownloadConsent {
                model_id: "base.en".into(),
                accepted_bytes: spec.size_bytes,
            },
        ] {
            let error = download_model(spec, &consent, &CancelToken::default(), &none).unwrap_err();
            assert!(error.to_string().contains("explicit consent"), "{error}");
        }
        assert_eq!(DownloadConsent::for_model(spec).accepted_bytes, 77_704_715);
    }

    #[test]
    fn redirects_are_limited_to_hugging_face_hosts() {
        assert!(allowed_download_host("huggingface.co"));
        assert!(allowed_download_host("cdn-lfs.huggingface.co"));
        assert!(allowed_download_host("cas-bridge.xethub.hf.co"));
        assert!(!allowed_download_host("huggingface.co.example.com"));
        assert!(!allowed_download_host("evilhf.co"));
    }

    #[test]
    fn english_only_models_refuse_other_languages() {
        let en = ModelSpec::find("base.en").unwrap();
        let multi = ModelSpec::find("base").unwrap();
        assert_eq!(checked_language(en, None).unwrap(), "en");
        assert!(checked_language(en, Some("de")).is_err());
        assert_eq!(checked_language(multi, None).unwrap(), "auto");
        assert_eq!(checked_language(multi, Some("de")).unwrap(), "de");
        assert!(checked_language(multi, Some("-l; rm")).is_err());
    }

    fn whisper_json() -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "systeminfo": "x", "params": {"model": "/private/path/never-persisted.bin"},
            "result": {"language": "en"},
            "transcription": [
                {"offsets": {"from": 0, "to": 2000}, "text": " Hello world, again.",
                 "tokens": [
                    {"text": "[_BEG_]", "offsets": {"from": 0, "to": 0}, "p": 0.9},
                    {"text": " Hel", "offsets": {"from": 100, "to": 300}, "p": 0.8},
                    {"text": "lo", "offsets": {"from": 300, "to": 500}, "p": 0.6},
                    {"text": " world", "offsets": {"from": 600, "to": 900}, "p": 0.95},
                    {"text": ",", "offsets": {"from": 900, "to": 950}, "p": 0.99},
                    {"text": " again.", "offsets": {"from": 1000, "to": 1900}, "p": 0.7},
                    {"text": "[_TT_100]", "offsets": {"from": 2000, "to": 2000}, "p": 0.1}
                 ]},
                {"offsets": {"from": 2000, "to": 2400}, "text": " [BLANK]",
                 "tokens": [{"text": "[_BEG_]", "offsets": {"from": 2000, "to": 2000}}]},
                {"offsets": {"from": 2500, "to": 9000}, "text": " Past end.",
                 "tokens": [
                    {"text": " Past", "offsets": {"from": 2500, "to": 2800}, "p": 0.5},
                    {"text": " end.", "offsets": {"from": 2800, "to": 9000}, "p": 0.5}
                 ]}
            ]
        }))
        .unwrap()
    }

    #[test]
    fn whisper_tokens_merge_into_words_with_clamped_monotonic_times() {
        let raw = parse_whisper_json(&whisper_json(), 3000, TokenTiming::Offsets).unwrap();
        assert_eq!(raw.granularity, TimestampGranularity::Word);
        assert_eq!(raw.language, "en");
        let texts: Vec<_> = raw.words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["Hello", "world,", "again.", "Past", "end."]);
        assert_eq!((raw.words[0].start_ms, raw.words[0].end_ms), (100, 500));
        assert_eq!(raw.words[0].confidence_permille, Some(600));
        assert_eq!(raw.words.last().unwrap().end_ms, 3000, "clamped to source");
        assert_eq!(
            raw.segments.len(),
            2,
            "special-token-only segment is dropped"
        );
        assert_eq!(
            (raw.segments[1].first_word, raw.segments[1].end_word),
            (3, 5)
        );
        let transcript = Transcript::from_raw(&asset(3000), &engine(), raw).unwrap();
        assert_eq!(transcript.quote(0, 2).unwrap(), "Hello world,");
        assert!(transcript.quote(2, 2).is_none() && transcript.quote(0, 99).is_none());
        let (bytes, _) = encode(&transcript).unwrap();
        assert!(!String::from_utf8(bytes).unwrap().contains("/private/path"));
    }

    #[test]
    fn dtw_word_times_end_at_the_next_word_not_at_trailing_silence() {
        // Decoder offsets stretch this sentence to 25.56 s; DTW places it at 15.1–17.4 s.
        let json = serde_json::json!({"result": {"language": "en"}, "transcription": [
            {"offsets": {"from": 15080, "to": 25560}, "text": " Now he climbs out.",
             "tokens": [
                {"text": "[_BEG_]", "offsets": {"from": 15080, "to": 15080}, "t_dtw": -1},
                {"text": " Now", "offsets": {"from": 15080, "to": 15900}, "t_dtw": 1512},
                {"text": " he", "offsets": {"from": 15900, "to": 16450}, "t_dtw": 1534},
                {"text": " climbs", "offsets": {"from": 16450, "to": 20150}, "t_dtw": 1618},
                {"text": " out", "offsets": {"from": 20800, "to": 24600}, "t_dtw": 1656},
                {"text": ".", "offsets": {"from": 24870, "to": 25560}, "t_dtw": 1920}
             ]},
            {"offsets": {"from": 25560, "to": 27840}, "text": " He looks up.",
             "tokens": [
                {"text": " He", "offsets": {"from": 25560, "to": 25680}, "t_dtw": 2556},
                {"text": " looks", "offsets": {"from": 25680, "to": 26720}, "t_dtw": 2590},
                {"text": " up.", "offsets": {"from": 26720, "to": 27840}, "t_dtw": 2620}
             ]}
        ]});
        let bytes = serde_json::to_vec(&json).unwrap();
        let raw = parse_whisper_json(&bytes, 27_000, TokenTiming::Dtw).unwrap();
        let times: Vec<_> = raw.words.iter().map(|w| (w.start_ms, w.end_ms)).collect();
        assert_eq!(
            times,
            [
                (15120, 15340),
                (15340, 16180),
                (16180, 16560),
                (16560, 16560 + MAX_DTW_WORD_MS),
                (25560, 25900),
                (25900, 26200),
                (26200, 27000)
            ]
        );
        assert_eq!(raw.words[3].text, "out.");
        assert_eq!(
            (raw.segments[0].start_ms, raw.segments[0].end_ms),
            (15120, 18060)
        );
        assert_eq!(
            (raw.segments[1].start_ms, raw.segments[1].end_ms),
            (25560, 27000)
        );
        let offsets = parse_whisper_json(&bytes, 27_000, TokenTiming::Offsets).unwrap();
        assert_eq!(offsets.words[3].end_ms, 25560, "offsets keep the stretch");
        let mut engine = engine();
        engine.word_timing = Some("dtw:base.en".into());
        Transcript::from_raw(&asset(27_000), &engine, raw).unwrap();
        // A build without --dtw support must not be silently timed from offsets.
        let untimed = serde_json::to_vec(&serde_json::json!({"transcription": [
            {"offsets": {"from": 0, "to": 900}, "text": " Hi.",
             "tokens": [{"text": " Hi.", "offsets": {"from": 0, "to": 900}}]}
        ]}))
        .unwrap();
        assert!(parse_whisper_json(&untimed, 1000, TokenTiming::Dtw).is_err());
        let segments_only = serde_json::to_vec(&serde_json::json!({"transcription": [
            {"offsets": {"from": 0, "to": 900}, "text": " Hi."}
        ]}))
        .unwrap();
        assert!(parse_whisper_json(&segments_only, 1000, TokenTiming::Dtw).is_err());
    }

    #[test]
    fn missing_token_timestamps_fall_back_to_segment_units() {
        let json = serde_json::json!({"result": {"language": "en"}, "transcription": [
            {"offsets": {"from": 0, "to": 1000}, "text": " One two."},
            {"offsets": {"from": 1000, "to": 2000}, "text": " Three."}
        ]});
        let raw = parse_whisper_json(
            &serde_json::to_vec(&json).unwrap(),
            5000,
            TokenTiming::Offsets,
        )
        .unwrap();
        assert_eq!(raw.granularity, TimestampGranularity::Segment);
        assert_eq!(raw.words.len(), 2);
        assert_eq!(raw.words[0].text, "One two.");
        Transcript::from_raw(&asset(5000), &engine(), raw).unwrap();
        assert!(parse_whisper_json(b"not json", 1, TokenTiming::Offsets).is_err());
        assert!(parse_whisper_json(
            br#"{"transcription":[{"text":"x"}]}"#,
            1,
            TokenTiming::Offsets
        )
        .is_err());
    }

    #[test]
    fn unspaced_scripts_become_one_unit_per_token() {
        let json = serde_json::json!({"result": {"language": "ja"}, "transcription": [
            {"offsets": {"from": 0, "to": 1000}, "text": "こんにちは",
             "tokens": [{"text": "こん", "offsets": {"from": 0, "to": 400}},
                        {"text": "にちは", "offsets": {"from": 400, "to": 1000}}]}
        ]});
        let raw = parse_whisper_json(
            &serde_json::to_vec(&json).unwrap(),
            1000,
            TokenTiming::Offsets,
        )
        .unwrap();
        assert_eq!(raw.words.len(), 2);
    }

    #[test]
    fn validation_rejects_reordered_overlong_or_uncovered_words() {
        let good = Transcript::from_raw(
            &asset(10_000),
            &engine(),
            simulated_transcript("One two. Three four five.", 0, 5000),
        )
        .unwrap();
        assert_eq!(good.segments.len(), 2);
        let mut t = good.clone();
        t.words.swap(0, 1);
        assert!(validate_transcript(&t).is_err());
        let mut t = good.clone();
        t.words[4].end_ms = 20_000;
        assert!(validate_transcript(&t).is_err());
        let mut t = good.clone();
        t.segments[1].end_word = 4;
        assert!(validate_transcript(&t).is_err());
        let mut t = good.clone();
        t.words[0].text = " padded".into();
        assert!(validate_transcript(&t).is_err());
        let mut t = good;
        t.engine.model_sha256 = "zz".into();
        assert!(validate_transcript(&t).is_err());
    }
}
