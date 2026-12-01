use super::Model;

impl crate::Embed for Model {
    fn embed<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<f32>>>> + Send + 'a>> {
        Box::pin(async move { self.try_embed()?.embed(model, input).await })
    }

    fn embed_with<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: &'a crate::EmbedOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<f32>>>> + Send + 'a>> {
        Box::pin(async move { self.try_embed()?.embed_with(model, input, options).await })
    }
}

impl crate::Classify for Model {
    fn classify<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: crate::ClassifyOptions<'a>,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<crate::Classification>>>> + Send + 'a>> {
        Box::pin(async move { self.try_classify()?.classify(model, input, options).await })
    }
}

impl crate::Complete for Model {
    fn complete<'a>(
        &'a self,
        model: &'a Model,
        chat: nim_chat::Chat,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::Response<nim_chat::ChatAgentMessage>>> + Send + 'a>>
    {
        Box::pin(async move { self.try_complete()?.complete(model, chat).await })
    }
}

impl crate::Split for Model {
    fn split<'a>(
        &'a self,
        model: &'a Model,
        input: &'a str,
        options: crate::SplitOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<crate::TextOutput>>> + Send + 'a>> {
        Box::pin(async move { self.try_split()?.split(model, input, options).await })
    }

    fn split_delimited<'a>(
        &'a self,
        model: &'a Model,
        input: &'a str,
        options: crate::SplitOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<crate::Word>>> + Send + 'a>> {
        Box::pin(async move { self.try_split()?.split_delimited(model, input, options).await })
    }
}

impl crate::Summarize for Model {
    fn summarize<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: crate::SummarizeOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<crate::TextOutput>>> + Send + 'a>> {
        Box::pin(async move { self.try_summarize()?.summarize(model, input, options).await })
    }
}

impl crate::Caption for Model {
    fn caption<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: crate::CaptionOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<crate::TextOutput>>> + Send + 'a>> {
        Box::pin(async move { self.try_caption()?.caption(model, input, options).await })
    }
}

#[cfg(feature = "audio")]
impl crate::Synthesize for Model {
    fn synthesize<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a str],
        options: crate::SynthesizeOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<u8>>> + Send + 'a>> {
        Box::pin(async move { self.try_synthesize()?.synthesize(model, input, options).await })
    }
}

#[cfg(feature = "audio")]
impl crate::Transcribe for Model {
    fn transcribe<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: crate::TranscribeOptions<'a>,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<crate::TextOutput>>> + Send + 'a>> {
        Box::pin(async move { self.try_transcribe()?.transcribe(model, input, options).await })
    }
}
