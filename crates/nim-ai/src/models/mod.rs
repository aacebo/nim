mod architecture;
mod batch;
mod model_config;
mod model_id;
mod model_ref;
mod model_type;
mod tokenizer;

pub use architecture::*;
pub use batch::Batch;
pub use model_config::*;
pub use model_id::*;
pub use model_ref::*;
pub use model_type::*;
pub use tokenizer::*;

use candle_core::Device;

use crate::{Caption, Classify, Complete, Context, Embed, Split, Summarize};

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

pub fn refer(value: impl AsRef<str>) -> nim_error::Result<ModelRef> {
    value.as_ref().parse::<ModelRef>()
}

pub fn output_limit(model: &str, context: usize, prompt: usize, requested: Option<usize>) -> nim_error::Result<usize> {
    let remaining = context
        .checked_sub(prompt)
        .filter(|remaining| *remaining > 0)
        .ok_or_else(|| nim_error::Diagnostic::message(format!("{model} prompt exceeds the available context")))?;

    Ok(requested.unwrap_or(1024).min(remaining))
}

/// A loaded model plus the tokenizer and device it needs to see text. Lends a [`Context`] per
/// call, so one set of weights serves every capability the model has.
pub struct Model {
    name: ModelRef,
    device: Device,
    config: Option<ModelConfig>,
    tokenizer: Option<tokenizers::Tokenizer>,
    embedder: Option<std::sync::Arc<dyn Embed>>,
    classifier: Option<std::sync::Arc<dyn Classify>>,
    captioner: Option<std::sync::Arc<dyn Caption>>,
    summarizer: Option<std::sync::Arc<dyn Summarize>>,
    completer: Option<std::sync::Arc<dyn Complete>>,
    splitter: Option<std::sync::Arc<dyn Split>>,

    #[cfg(feature = "audio")]
    transcriber: Option<std::sync::Arc<dyn Transcribe>>,

    #[cfg(feature = "audio")]
    synthesizer: Option<std::sync::Arc<dyn Synthesize>>,
}

impl Model {
    pub fn context(&self) -> Context<'_> {
        Context::new(self)
    }

    pub fn name(&self) -> &ModelRef {
        &self.name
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
            .ok_or_else(|| nim_error::Diagnostic::message("tokenizer not found").field("model", self.name()))
    }

    pub fn cannot(&self, capability: &str) -> nim_error::Diagnostic {
        nim_error::Diagnostic::message(format!("{} cannot {capability}", self.name)).field("model", self.name())
    }

    pub fn as_embed(&self) -> Option<&dyn Embed> {
        self.embedder.as_deref()
    }

    pub fn as_classify(&self) -> Option<&dyn Classify> {
        self.classifier.as_deref()
    }

    pub fn as_complete(&self) -> Option<&dyn Complete> {
        self.completer.as_deref()
    }

    pub fn as_split(&self) -> Option<&dyn Split> {
        self.splitter.as_deref()
    }

    pub fn as_summarize(&self) -> Option<&dyn Summarize> {
        self.summarizer.as_deref()
    }

    pub fn as_caption(&self) -> Option<&dyn Caption> {
        self.captioner.as_deref()
    }

    #[cfg(feature = "audio")]
    pub fn as_synthesize(&self) -> Option<&dyn Synthesize> {
        self.synthesizer.as_deref()
    }

    #[cfg(feature = "audio")]
    pub fn as_transcribe(&self) -> Option<&dyn Transcribe> {
        self.transcriber.as_deref()
    }
}

pub struct ModelBuilder {
    name: ModelRef,
    device: Device,
    config: Option<ModelConfig>,
    tokenizer: Option<tokenizers::Tokenizer>,
    embedder: Option<std::sync::Arc<dyn Embed>>,
    classifier: Option<std::sync::Arc<dyn Classify>>,
    captioner: Option<std::sync::Arc<dyn Caption>>,
    summarizer: Option<std::sync::Arc<dyn Summarize>>,
    completer: Option<std::sync::Arc<dyn Complete>>,
    splitter: Option<std::sync::Arc<dyn Split>>,

    #[cfg(feature = "audio")]
    transcriber: Option<std::sync::Arc<dyn Transcribe>>,

    #[cfg(feature = "audio")]
    synthesizer: Option<std::sync::Arc<dyn Synthesize>>,
}

impl ModelBuilder {
    pub fn new(name: ModelRef) -> Self {
        Self {
            name,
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
            name: self.name,
            device: self.device,
            config: self.config,
            tokenizer: self.tokenizer,
            embedder: self.embedder,
            classifier: self.classifier,
            captioner: self.captioner,
            summarizer: self.summarizer,
            completer: self.completer,
            splitter: self.splitter,
            #[cfg(feature = "audio")]
            transcriber: self.transcriber,
            #[cfg(feature = "audio")]
            synthesizer: self.synthesizer,
        }
    }
}
