mod architecture;
mod batch;
mod capabilities;
mod model_config;
mod model_id;
mod model_type;
mod tokenizer;

pub use architecture::*;
pub use batch::Batch;
pub use model_config::*;
pub use model_id::*;
pub use model_type::*;
pub use tokenizer::*;

use candle_core::Device;

use crate::{Caption, Classify, Complete, Embed, Split, StreamComplete, Summarize};

#[cfg(feature = "audio")]
use crate::{Synthesize, Transcribe};

pub trait Forward: Send + Sync {
    type Input;
    type Output;

    fn forward(&self, input: Self::Input) -> nim_error::Result<Self::Output>;
}

pub fn id(value: impl AsRef<str>) -> nim_error::Result<ModelId> {
    value.as_ref().parse::<ModelId>()
}

pub fn output_limit(model: &str, context: usize, prompt: usize, requested: Option<usize>) -> nim_error::Result<usize> {
    let remaining = context
        .checked_sub(prompt)
        .filter(|remaining| *remaining > 0)
        .ok_or_else(|| nim_error::Diagnostic::message(format!("{model} prompt exceeds the available context")))?;
    Ok(requested.unwrap_or(1024).min(remaining))
}

#[derive(Clone)]
pub struct Model {
    id: ModelId,
    device: Device,
    config: Option<ModelConfig>,
    tokenizer: Option<tokenizers::Tokenizer>,
    embedder: Option<std::sync::Arc<dyn Embed>>,
    classifier: Option<std::sync::Arc<dyn Classify>>,
    captioner: Option<std::sync::Arc<dyn Caption>>,
    summarizer: Option<std::sync::Arc<dyn Summarize>>,
    completer: Option<std::sync::Arc<dyn Complete>>,
    stream_completer: Option<std::sync::Arc<dyn StreamComplete>>,
    splitter: Option<std::sync::Arc<dyn Split>>,

    #[cfg(feature = "audio")]
    transcriber: Option<std::sync::Arc<dyn Transcribe>>,

    #[cfg(feature = "audio")]
    synthesizer: Option<std::sync::Arc<dyn Synthesize>>,
}

impl Model {
    pub fn error(&self, message: impl std::fmt::Display) -> nim_error::Diagnostic {
        nim_error::Diagnostic::message(message).field("model", self.id())
    }

    pub fn encode(&self, text: &[&str]) -> nim_error::Result<Batch> {
        let encodings = self
            .tokenizer()?
            .encode_batch(text.to_vec(), true)
            .map_err(nim_error::Diagnostic::message)?;
        Batch::new(encodings, self.device())
    }

    pub fn encode_one(&self, text: &str) -> nim_error::Result<tokenizers::Encoding> {
        self.tokenizer()?.encode(text, true).map_err(nim_error::Diagnostic::message)
    }

    pub fn id(&self) -> &ModelId {
        &self.id
    }

    pub fn device(&self) -> &Device {
        &self.device
    }

    pub fn config(&self) -> Option<&ModelConfig> {
        self.config.as_ref()
    }

    pub fn tokenizer(&self) -> nim_error::Result<&tokenizers::Tokenizer> {
        self.tokenizer
            .as_ref()
            .ok_or_else(|| nim_error::Diagnostic::message("tokenizer not found").field("model", self.id()))
    }

    pub fn cannot(&self, capability: &str) -> nim_error::Diagnostic {
        nim_error::Diagnostic::message(format!("{} cannot {capability}", self.id)).field("model", self.id())
    }

    pub fn as_embed(&self) -> Option<&dyn Embed> {
        self.embedder.as_deref()
    }

    pub fn try_embed(&self) -> nim_error::Result<&dyn Embed> {
        self.as_embed().ok_or_else(|| self.cannot("embed"))
    }

    pub fn as_classify(&self) -> Option<&dyn Classify> {
        self.classifier.as_deref()
    }

    pub fn try_classify(&self) -> nim_error::Result<&dyn Classify> {
        self.as_classify().ok_or_else(|| self.cannot("classify"))
    }

    pub fn as_complete(&self) -> Option<&dyn Complete> {
        self.completer.as_deref()
    }

    pub fn try_complete(&self) -> nim_error::Result<&dyn Complete> {
        self.as_complete().ok_or_else(|| self.cannot("complete"))
    }

    pub fn stream_completer(&self) -> nim_error::Result<std::sync::Arc<dyn StreamComplete>> {
        self.stream_completer.clone().ok_or_else(|| self.cannot("stream completion"))
    }

    pub fn as_split(&self) -> Option<&dyn Split> {
        self.splitter.as_deref()
    }

    pub fn try_split(&self) -> nim_error::Result<&dyn Split> {
        self.as_split().ok_or_else(|| self.cannot("split"))
    }

    pub fn as_summarize(&self) -> Option<&dyn Summarize> {
        self.summarizer.as_deref()
    }

    pub fn try_summarize(&self) -> nim_error::Result<&dyn Summarize> {
        self.as_summarize().ok_or_else(|| self.cannot("summarize"))
    }

    pub fn as_caption(&self) -> Option<&dyn Caption> {
        self.captioner.as_deref()
    }

    pub fn try_caption(&self) -> nim_error::Result<&dyn Caption> {
        self.as_caption().ok_or_else(|| self.cannot("caption"))
    }

    #[cfg(feature = "audio")]
    pub fn as_synthesize(&self) -> Option<&dyn Synthesize> {
        self.synthesizer.as_deref()
    }

    #[cfg(feature = "audio")]
    pub fn try_synthesize(&self) -> nim_error::Result<&dyn Synthesize> {
        self.as_synthesize().ok_or_else(|| self.cannot("synthesize"))
    }

    #[cfg(feature = "audio")]
    pub fn as_transcribe(&self) -> Option<&dyn Transcribe> {
        self.transcriber.as_deref()
    }

    #[cfg(feature = "audio")]
    pub fn try_transcribe(&self) -> nim_error::Result<&dyn Transcribe> {
        self.as_transcribe().ok_or_else(|| self.cannot("transcribe"))
    }
}

pub struct ModelBuilder {
    id: ModelId,
    device: Device,
    config: Option<ModelConfig>,
    tokenizer: Option<tokenizers::Tokenizer>,
    embedder: Option<std::sync::Arc<dyn Embed>>,
    classifier: Option<std::sync::Arc<dyn Classify>>,
    captioner: Option<std::sync::Arc<dyn Caption>>,
    summarizer: Option<std::sync::Arc<dyn Summarize>>,
    completer: Option<std::sync::Arc<dyn Complete>>,
    stream_completer: Option<std::sync::Arc<dyn StreamComplete>>,
    splitter: Option<std::sync::Arc<dyn Split>>,

    #[cfg(feature = "audio")]
    transcriber: Option<std::sync::Arc<dyn Transcribe>>,

    #[cfg(feature = "audio")]
    synthesizer: Option<std::sync::Arc<dyn Synthesize>>,
}

impl ModelBuilder {
    pub fn new(id: ModelId) -> Self {
        Self {
            id,
            device: {
                #[cfg(target_os = "macos")]
                {
                    Device::new_metal(0).unwrap_or(Device::Cpu)
                }
                #[cfg(not(target_os = "macos"))]
                Device::Cpu
            },
            config: None,
            tokenizer: None,
            embedder: None,
            classifier: None,
            captioner: None,
            summarizer: None,
            completer: None,
            stream_completer: None,
            splitter: None,
            #[cfg(feature = "audio")]
            transcriber: None,
            #[cfg(feature = "audio")]
            synthesizer: None,
        }
    }

    pub fn device(mut self, device: Device) -> Self {
        self.device = device;
        self
    }

    pub fn config(mut self, config: ModelConfig) -> Self {
        self.config = Some(config);
        self
    }

    pub fn tokenizer(mut self, tokenizer: tokenizers::Tokenizer) -> Self {
        self.tokenizer = Some(tokenizer);
        self
    }

    pub fn embedder(mut self, embedder: std::sync::Arc<dyn Embed>) -> Self {
        self.embedder = Some(embedder);
        self
    }

    pub fn classifier(mut self, classifier: std::sync::Arc<dyn Classify>) -> Self {
        self.classifier = Some(classifier);
        self
    }

    pub fn captioner(mut self, captioner: std::sync::Arc<dyn Caption>) -> Self {
        self.captioner = Some(captioner);
        self
    }

    pub fn summarizer(mut self, summarizer: std::sync::Arc<dyn Summarize>) -> Self {
        self.summarizer = Some(summarizer);
        self
    }

    pub fn completer(mut self, completer: std::sync::Arc<dyn Complete>) -> Self {
        self.completer = Some(completer);
        self
    }

    pub fn stream_completer(mut self, completer: std::sync::Arc<dyn StreamComplete>) -> Self {
        self.stream_completer = Some(completer);
        self
    }

    pub fn splitter(mut self, splitter: std::sync::Arc<dyn Split>) -> Self {
        self.splitter = Some(splitter);
        self
    }

    #[cfg(feature = "audio")]
    pub fn transcriber(mut self, transcriber: std::sync::Arc<dyn Transcribe>) -> Self {
        self.transcriber = Some(transcriber);
        self
    }

    #[cfg(feature = "audio")]
    pub fn synthesizer(mut self, synthesizer: std::sync::Arc<dyn Synthesize>) -> Self {
        self.synthesizer = Some(synthesizer);
        self
    }

    pub fn build(self) -> Model {
        Model {
            id: self.id,
            device: self.device,
            config: self.config,
            tokenizer: self.tokenizer,
            embedder: self.embedder,
            classifier: self.classifier,
            captioner: self.captioner,
            summarizer: self.summarizer,
            completer: self.completer,
            stream_completer: self.stream_completer,
            splitter: self.splitter,
            #[cfg(feature = "audio")]
            transcriber: self.transcriber,
            #[cfg(feature = "audio")]
            synthesizer: self.synthesizer,
        }
    }
}
