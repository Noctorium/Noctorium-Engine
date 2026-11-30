//! Finds songs and their audio, as fast as the services allow.
//!
//! Two programs do the finding: a NewPipe Extractor worker that stays running (`extractor/`, Kotlin), and yt-dlp,
//! kept one step from answering. This is what decides between them, checks what they say, ranks what they find
//! and remembers it.

#[cfg(target_os = "android")]
mod android;
pub mod engine;
pub mod newpipe;
pub mod rank;
pub mod serve;
pub mod stream;
pub mod track;
pub mod ytdlp;

pub use engine::{Engine, Options};
pub use stream::Stream;
pub use track::{Provider, Track};
