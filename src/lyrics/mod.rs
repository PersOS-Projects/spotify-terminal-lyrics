//! Lyrics lookup from LRCLIB and LRC parsing.

pub mod lrc;
pub mod lrclib;

pub use lrc::{format_clock, wrap};
pub use lrclib::{Client, Error, Lyrics};
