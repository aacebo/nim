use burn::tensor::{Device, Int, Tensor, TensorData, activation, module, ops::AvgPoolOptions};

use crate::bf16_storage::StoredWeight;
use crate::cnn8rnn::model::{Conv, Gru, Norm};
use crate::encoder::{EncoderLinear, as_f32};
use crate::weights::Weights;

use super::config::AudioCapConfig;
use super::processor::AudioCapProcessor;

pub struct AudioCapModel {
    device: Device,
    processor: AudioCapProcessor,
    norm: Norm,
    blocks: Vec<Block>,
    encoder: Vec<(Gru, Gru)>,
    words: StoredWeight<2>,
    temporal: StoredWeight<2>,
    attention: EncoderLinear,
    attention_vector: StoredWeight<1>,
    context: EncoderLinear,
    features: EncoderLinear,
    decoder: Gru,
    classifier: EncoderLinear,
    decoder_size: usize,
}

struct Block {
    first: Conv,
    first_norm: Norm,
    second: Conv,
    second_norm: Norm,
}

impl AudioCapModel {
    pub fn new(weights: &Weights, config: &AudioCapConfig, device: Device) -> nim_error::Result<Self> {
        let filter = as_f32(
            weights
                .parameter("melspec_extractor.mel_scale.fb", [513, 64], false)?
                .value()?,
        )
        .try_into_data()
        .map_err(nim_error::Diagnostic::message)?
        .try_to_vec::<f32>()
        .map_err(nim_error::Diagnostic::message)?;
        let window = as_f32(
            weights
                .parameter("melspec_extractor.spectrogram.window", [1024], false)?
                .value()?,
        )
        .try_into_data()
        .map_err(nim_error::Diagnostic::message)?
        .try_to_vec::<f32>()
        .map_err(nim_error::Diagnostic::message)?;
        let base = "cap_model.encoder.cnn";
        let mut blocks = Vec::new();

        for (index, (input, output)) in [(1, 64), (64, 128), (128, 256), (256, 512), (512, 1024), (1024, 2048)]
            .into_iter()
            .enumerate()
        {
            let name = format!("{base}.conv_block{}", index + 1);
            blocks.push(Block {
                first: Conv::new(weights, &format!("{name}.conv1.weight"), input, output)?,
                first_norm: Norm::new(weights, &format!("{name}.bn1"), output)?,
                second: Conv::new(weights, &format!("{name}.conv2.weight"), output, output)?,
                second_norm: Norm::new(weights, &format!("{name}.bn2"), output)?,
            });
        }

        let mut encoder = Vec::new();
        let size = config.encoder_rnn_hidden_size;
        let name = "cap_model.encoder.rnn.network";

        for layer in 0..config.encoder_rnn_num_layers {
            let input = if layer == 0 { 2048 } else { size * 2 };
            encoder.push((
                Gru::new(weights, name, &format!("_l{layer}"), input, size)?,
                Gru::new(weights, name, &format!("_l{layer}_reverse"), input, size)?,
            ));
        }

        let decoder = "cap_model.decoder";
        Ok(Self {
            device,
            processor: AudioCapProcessor::new(filter.as_chunks::<64>().0.iter().map(|row| row.to_vec()).collect(), window),
            norm: Norm::new(weights, &format!("{base}.bn0"), 64)?,
            blocks,
            encoder,
            words: weights.parameter(
                &format!("{decoder}.word_embedding.weight"),
                [config.vocab_size, config.decoder_emb_dim],
                true,
            )?,
            temporal: weights.parameter(
                &format!("{decoder}.temporal_embedding.weight"),
                [4, config.decoder_emb_dim],
                true,
            )?,
            attention: EncoderLinear::new(
                weights,
                &format!("{decoder}.attn.h2attn"),
                config.attn_emb_dim + config.decoder_d_model,
                512,
            )?,
            attention_vector: weights.parameter(&format!("{decoder}.attn.v"), [512], false)?,
            context: EncoderLinear::new(
                weights,
                &format!("{decoder}.ctx_proj"),
                config.attn_emb_dim,
                config.decoder_emb_dim,
            )?,
            features: EncoderLinear::new(
                weights,
                &format!("{decoder}.fc_proj"),
                config.fc_emb_dim,
                config.decoder_emb_dim,
            )?,
            decoder: Gru::new(
                weights,
                &format!("{decoder}.model"),
                "_l0",
                config.decoder_emb_dim * 3,
                config.decoder_d_model,
            )?,
            classifier: EncoderLinear::new(
                weights,
                &format!("{decoder}.classifier"),
                config.decoder_d_model,
                config.vocab_size,
            )?,
            decoder_size: config.decoder_d_model,
        })
    }

    pub fn chunks(&self, bytes: &[u8], config: &AudioCapConfig) -> nim_error::Result<Vec<Vec<Vec<f32>>>> {
        self.processor.chunks(bytes, config)
    }

    pub fn encode(&self, features: Vec<Vec<f32>>) -> nim_error::Result<Tensor<3>> {
        let frames = features.len();

        if frames < 32 {
            return Err(nim_error::Diagnostic::message("audio is too short for the captioning model"));
        }

        let values = features.into_iter().flatten().collect::<Vec<_>>();
        let mut output = Tensor::<4>::from_data(TensorData::new(values, [1, 1, frames, 64]), &self.device);
        output = self.norm.forward(output.swap_dims(1, 3))?.swap_dims(1, 3);

        for (index, block) in self.blocks.iter().enumerate() {
            output = activation::relu(block.first_norm.forward(block.first.forward(output)?)?);
            output = activation::relu(block.second_norm.forward(block.second.forward(output)?)?);

            if index < 5 {
                output = module::avg_pool2d(output, AvgPoolOptions::new([2, 2]));
            }
        }

        let [batch, channels, frames, _] = output.dims();
        let mut output = output.mean_dim(3).reshape([batch, channels, frames]).swap_dims(1, 2);

        for (forward, backward) in &self.encoder {
            let left = forward.forward(output.clone())?;
            let right = backward.forward(output.flip([1]))?.flip([1]);
            output = Tensor::cat(vec![left, right], 2);
        }

        Ok(output)
    }

    pub fn logits(&self, audio: &Tensor<3>, tokens: &[u32]) -> nim_error::Result<Tensor<2>> {
        if tokens.is_empty() {
            return Err(nim_error::Diagnostic::message("caption decoder received no tokens"));
        }

        let [batch, frames, _] = audio.dims();

        if batch != 1 {
            return Err(nim_error::Diagnostic::message("caption decoder expects one audio input"));
        }

        let audio = audio.clone().to_device(&self.device);
        let mut state = Tensor::<2>::zeros([batch, self.decoder_size], &self.device);
        let features = self.features.forward(audio.clone().mean_dim(1))?;

        for (index, token) in tokens.iter().enumerate() {
            let (table, id) = if index == 0 {
                (&self.temporal, 3)
            } else {
                (&self.words, *token)
            };

            if id as usize >= table.dims()[0] {
                return Err(nim_error::Diagnostic::message("caption token is out of range"));
            }

            let ids = Tensor::<2, Int>::from_data(TensorData::new(vec![id as i64], [1, 1]), &self.device);
            let token = module::embedding(as_f32(table.value()?), ids).squeeze_dim::<2>(1);
            let query = state.clone().unsqueeze_dim::<3>(1).repeat_dim(1, frames);
            let attention = activation::tanh(self.attention.forward(Tensor::cat(vec![audio.clone(), query], 2))?);
            let scores = attention
                .matmul(as_f32(self.attention_vector.value()?).reshape([1, 512, 1]))
                .swap_dims(1, 2);
            let context = activation::softmax(scores, 2).matmul(audio.clone());
            let context = self.context.forward(context)?.squeeze_dim::<2>(1);
            let input = Tensor::cat(vec![token, context, features.clone().squeeze_dim::<2>(1)], 1);
            state = self.decoder.step(input, state)?;
        }

        let logits = self.classifier.forward(state.unsqueeze_dim::<3>(1))?;
        Ok(logits.squeeze_dim::<2>(1))
    }
}
