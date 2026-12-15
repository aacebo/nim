use burn::signal::{StftOptions, stft};
use burn::tensor::{Device, Tensor, TensorData};
use rustfft::{FftPlanner, num_complex::Complex32};

pub fn mel(samples: &[f32], filters: &[Vec<f32>], window: &[f32], sample_rate: usize) -> nim_error::Result<Vec<Vec<f32>>> {
    let size = window.len();
    let hop = sample_rate / 100;

    if samples.is_empty()
        || size == 0
        || hop == 0
        || filters.len() != size / 2 + 1
        || filters.first().is_none_or(Vec::is_empty)
        || filters.iter().any(|row| row.len() != filters[0].len())
    {
        return Err(nim_error::Diagnostic::message("invalid audio spectrogram configuration"));
    }

    let padding = size / 2;
    let mut padded = Vec::with_capacity(samples.len() + padding * 2);

    for index in (1..=padding).rev() {
        padded.push(samples[index.min(samples.len() - 1)]);
    }

    padded.extend_from_slice(samples);

    for index in 0..padding {
        padded.push(samples[samples.len().saturating_sub(index + 2)]);
    }

    let bins = size / 2 + 1;
    let count = 1 + (padded.len() - size) / hop;
    let powers = if size.is_power_of_two() && hop <= size {
        let device = Device::cpu();
        let input = Tensor::<2>::from_data(TensorData::new(padded, [1, samples.len() + padding * 2]), &device);
        let window = Tensor::<1>::from_data(TensorData::new(window.to_vec(), [size]), &device);
        let options = StftOptions {
            n_fft: size,
            hop_length: hop,
            win_length: None,
            center: false,
            onesided: true,
        };
        stft(input, Some(window), options)
            .square()
            .sum_dim(3)
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec::<f32>()
            .map_err(nim_error::Diagnostic::message)?
    } else {
        let fft = FftPlanner::new().plan_fft_forward(size);
        let mut powers = Vec::with_capacity(count * bins);

        for offset in (0..=padded.len() - size).step_by(hop) {
            let mut input = window
                .iter()
                .enumerate()
                .map(|(index, value)| Complex32::new(padded[offset + index] * value, 0.0))
                .collect::<Vec<_>>();
            fft.process(&mut input);
            powers.extend(input[..bins].iter().map(|value| value.norm_sqr()));
        }

        powers
    };

    let mut frames = Vec::with_capacity(count);

    for power in powers.chunks_exact(bins) {
        let mut mel = vec![0.0; filters[0].len()];

        for (value, weights) in power.iter().zip(filters) {
            for (mel, weight) in mel.iter_mut().zip(weights) {
                *mel += value * weight;
            }
        }

        frames.push(mel);
    }

    let maximum = frames.iter().flatten().copied().fold(f32::MIN, f32::max).max(1e-10).log10() * 10.0;

    for value in frames.iter_mut().flatten() {
        *value = (10.0 * value.max(1e-10).log10()).max(maximum - 80.0);
    }

    Ok(frames)
}
