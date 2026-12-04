//! Local, bounded, human-approved video selection. Legacy toolkit APIs remain unchanged.
mod batch;
pub mod domain;
mod execution;
pub mod feedback;
pub mod media;
pub mod render;
pub mod review;
pub mod smart_feedback;
pub mod store;
pub mod text_cut;
pub mod transcript;
pub mod vision;
pub mod workflow;

pub use domain::*;
pub use transcript::{SpeechEngine, Transcript, WhisperCli};
pub use vision::{OpenAiVision, VisionProvider};
pub use workflow::Workspace;
