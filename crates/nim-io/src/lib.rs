pub mod fs;

#[cfg(feature = "hf")]
pub mod hf;

#[cfg(feature = "http")]
pub mod http;

mod download;

pub use download::*;
