//! Lowkey core: everything that is not UI. Model catalog + downloads, microphone capture at 16 kHz, and a
//! recognizer worker that turns audio into streaming text with TinyASR.
pub mod audio;
pub mod catalog;
pub mod models;
pub mod recognizer;
pub mod resample;

pub use catalog::{Catalog, Language, Pack};
pub use models::{DownloadProgress, ModelDir};
pub use recognizer::{Recognizer, RecognizerEvent, Transcript};

/// Sample rate every model expects.
pub const SAMPLE_RATE: u32 = tinyasr::SAMPLE_RATE;
