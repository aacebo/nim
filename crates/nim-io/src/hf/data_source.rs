use nim_ai::models::ModelId;
use nim_ai::resources::DataSource;

use crate::hf::HuggingFaceRepository;

pub struct HuggingFace;

impl DataSource for HuggingFace {
    type Repository = HuggingFaceRepository;

    fn load(&self, id: &ModelId) -> nim_error::Result<Self::Repository> {
        HuggingFaceRepository::new(id)
    }
}
