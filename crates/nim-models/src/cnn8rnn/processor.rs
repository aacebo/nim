use std::io::Cursor;

use super::config::Cnn8RnnConfig;

pub struct Cnn8RnnProcessor {
    filters: Vec<Vec<f32>>,
    window: Vec<f32>,
}

impl Cnn8RnnProcessor {
    pub fn new(filters: Vec<Vec<f32>>, window: Vec<f32>) -> Self {
        Self { filters, window }
    }

    pub fn features(&self, bytes: &[u8], config: &Cnn8RnnConfig) -> nim_error::Result<(Vec<Vec<f32>>, f64)> {
        let (samples, sample_rate) = decode(bytes)?;

        if sample_rate == 0 {
            return Err(nim_error::Diagnostic::message("audio sample rate is zero"));
        }

        let duration = samples.len() as f64 / sample_rate as f64;
        let samples = resample((samples, sample_rate), config.sample_rate)?;

        if samples.is_empty() {
            return Err(nim_error::Diagnostic::message("audio is too short after resampling"));
        }

        let frames = crate::audio::mel(&samples, &self.filters, &self.window, config.sample_rate)?;

        Ok((frames, duration))
    }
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
    Ok((
        samples
            .chunks_exact(channels)
            .map(|frame| frame.iter().sum::<f32>() / channels as f32)
            .collect(),
        spec.sample_rate,
    ))
}

fn resample((samples, source): (Vec<f32>, u32), target: usize) -> nim_error::Result<Vec<f32>> {
    if source == 0 {
        return Err(nim_error::Diagnostic::message("audio sample rate is zero"));
    }

    if source as usize == target {
        return Ok(samples);
    }

    let length = samples
        .len()
        .checked_mul(target)
        .ok_or_else(|| nim_error::Diagnostic::message("resampled audio length overflows"))?
        / source as usize;
    Ok((0..length)
        .map(|index| {
            let position = index as f64 * source as f64 / target as f64;
            let before = position.floor() as usize;
            let after = (before + 1).min(samples.len() - 1);
            let amount = (position - before as f64) as f32;

            samples[before] * (1.0 - amount) + samples[after] * amount
        })
        .collect())
}
