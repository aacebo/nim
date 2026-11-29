mod captioner;
mod config;
mod model;
mod processor;

pub use captioner::AudioCapCaptioner;
pub use config::AudioCapConfig;

use nim_ai::clients::hf::HuggingFace;
use nim_ai::models::ModelId;
use nim_ai::models::Tokenizer;
use nim_ai::resources::{DataSource, Repository};

pub async fn tokenizer() -> nim_error::Result<Tokenizer> {
    use std::path::Path;

    let id = "wsntxxn/audiocaps-simple-tokenizer".parse::<ModelId>()?;
    let repo = HuggingFace.load(&id)?;
    Tokenizer::from_file(repo.resolve(Path::new("tokenizer.json")).await?.local_path()?)
}
