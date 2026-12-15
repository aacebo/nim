#[derive(Debug, Clone, serde::Deserialize)]
pub struct WhisperConfig {
    #[serde(flatten)]
    model: WhisperModelConfig,
    pub decoder_start_token_id: u32,
    pub eos_token_id: u32,
    pub begin_suppress_tokens: Vec<u32>,
    pub forced_decoder_ids: Vec<(usize, u32)>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct WhisperModelConfig {
    pub num_mel_bins: usize,
    pub max_source_positions: usize,
    pub d_model: usize,
    pub encoder_attention_heads: usize,
    pub encoder_layers: usize,
    pub vocab_size: usize,
    pub max_target_positions: usize,
    pub decoder_attention_heads: usize,
    pub decoder_layers: usize,
    #[serde(default)]
    pub suppress_tokens: Vec<u32>,
}

impl WhisperConfig {
    pub fn model(&self) -> &WhisperModelConfig {
        &self.model
    }

    pub fn validate(&self) -> nim_error::Result<()> {
        let vocab = self.model.vocab_size;

        if vocab == 0
            || self.decoder_start_token_id as usize >= vocab
            || self.eos_token_id as usize >= vocab
            || self.begin_suppress_tokens.iter().any(|token| *token as usize >= vocab)
            || self.model.suppress_tokens.iter().any(|token| *token as usize >= vocab)
            || self.forced_decoder_ids.iter().any(|(_, token)| *token as usize >= vocab)
        {
            return Err(nim_error::Diagnostic::message(
                "invalid Whisper generation token configuration",
            ));
        }

        Ok(())
    }
}
