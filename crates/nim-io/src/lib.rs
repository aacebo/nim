mod data_source;
mod download;
pub mod fs;

#[cfg(feature = "hf")]
pub mod hf;

#[cfg(feature = "http")]
pub mod http;

pub use data_source::DefaultDataSource;
pub use download::*;
