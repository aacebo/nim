use std::io::Cursor;

use burn::tensor::{Device, Tensor, TensorData};
use rustfft::{FftPlanner, num_complex::Complex32};

use super::WhisperConfig;

const SAMPLE_RATE: u32 = 16_000;
const CHUNK_SAMPLES: usize = 30 * SAMPLE_RATE as usize;

#[derive(serde::Deserialize)]
pub struct WhisperProcessor {
    mel_filters: Vec<Vec<f32>>,
}

impl WhisperProcessor {
    pub fn tensors(&self, bytes: &[u8], config: &WhisperConfig, device: &Device) -> nim_error::Result<Vec<Tensor<3>>> {
        let samples = resample(decode(bytes)?)?;

        if samples.is_empty() {
            return Err(nim_error::Diagnostic::message("audio is too short after resampling"));
        }

        let filters: Vec<f32> = self.mel_filters.iter().flatten().copied().collect();

        samples
            .chunks(CHUNK_SAMPLES)
            .map(|samples| {
                let mel = log_mel(samples, &filters, config.model().num_mel_bins)?;
                let source_frames = mel.len() / config.model().num_mel_bins;
                let frames = source_frames.min(3000);
                let mel = mel
                    .chunks(source_frames)
                    .flat_map(|row| row[..frames].iter().copied())
                    .collect();

                Ok(Tensor::from_data(
                    TensorData::new(mel, [1, config.model().num_mel_bins, frames]),
                    device,
                ))
            })
            .collect()
    }
}

fn log_mel(samples: &[f32], filters: &[f32], bins: usize) -> nim_error::Result<Vec<f32>> {
    const FFT: usize = 400;
    const HOP: usize = 160;
    const FREQUENCIES: usize = 201;
    const PAD_FRAMES: usize = 1500;

    if bins == 0 || bins.checked_mul(FREQUENCIES) != Some(filters.len()) {
        return Err(nim_error::Diagnostic::message("invalid Whisper mel filters"));
    }

    let frames = (samples.len() / HOP).next_multiple_of(PAD_FRAMES) + PAD_FRAMES;
    let mut padded = samples.to_vec();
    padded.resize(frames * HOP, 0.0);
    let window = (0..FFT)
        .map(|index| 0.5 * (1.0 - (std::f32::consts::TAU * index as f32 / FFT as f32).cos()))
        .collect::<Vec<_>>();
    let fft = FftPlanner::new().plan_fft_forward(FFT);
    let mut values = vec![0.0; frames * bins];
    let mut input = vec![Complex32::default(); FFT];

    for frame in 0..frames {
        let offset = frame * HOP;

        for index in 0..FFT {
            input[index] = Complex32::new(padded.get(offset + index).copied().unwrap_or(0.0) * window[index], 0.0);
        }

        fft.process(&mut input);
        let mut power = input[..FREQUENCIES].iter().map(|value| value.norm_sqr()).collect::<Vec<_>>();

        for value in &mut power[1..FFT / 2] {
            *value *= 2.0;
        }

        for bin in 0..bins {
            let sum = power
                .iter()
                .zip(&filters[bin * FREQUENCIES..(bin + 1) * FREQUENCIES])
                .map(|(value, filter)| value * filter)
                .sum::<f32>();
            values[bin * frames + frame] = sum.max(1e-10).log10();
        }
    }

    let maximum = values.iter().copied().fold(f32::NEG_INFINITY, f32::max) - 8.0;

    for value in &mut values {
        *value = value.max(maximum) / 4.0 + 1.0;
    }

    Ok(values)
}

fn decode(bytes: &[u8]) -> nim_error::Result<(Vec<f32>, u32)> {
    let mut reader = hound::WavReader::new(Cursor::new(bytes))?;
    let spec = reader.spec();

    if spec.sample_format != hound::SampleFormat::Int || spec.bits_per_sample != 16 || !(1..=2).contains(&spec.channels) {
        return Err(nim_error::Diagnostic::message("expected mono or stereo 16-bit PCM WAV"));
    }

    let samples: Vec<f32> = reader
        .samples::<i16>()
        .map(|sample| sample.map(|sample| sample as f32 / i16::MAX as f32))
        .collect::<Result<_, _>>()?;

    if samples.is_empty() {
        return Err(nim_error::Diagnostic::message("audio is empty"));
    }

    let channels = spec.channels as usize;
    let samples = samples
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect();

    Ok((samples, spec.sample_rate))
}

fn resample((samples, source_rate): (Vec<f32>, u32)) -> nim_error::Result<Vec<f32>> {
    if source_rate == 0 {
        return Err(nim_error::Diagnostic::message("audio sample rate is zero"));
    }

    if source_rate == SAMPLE_RATE {
        return Ok(samples);
    }

    let length = samples
        .len()
        .checked_mul(SAMPLE_RATE as usize)
        .ok_or_else(|| nim_error::Diagnostic::message("resampled audio length overflows"))?
        / source_rate as usize;

    Ok((0..length)
        .map(|index| {
            let position = index as f64 * source_rate as f64 / SAMPLE_RATE as f64;
            let before = position.floor() as usize;
            let after = (before + 1).min(samples.len() - 1);
            let amount = (position - before as f64) as f32;

            samples[before] * (1.0 - amount) + samples[after] * amount
        })
        .collect())
}
