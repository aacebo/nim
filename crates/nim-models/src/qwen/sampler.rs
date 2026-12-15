pub struct QwenSampler {
    temperature: f64,
    top_p: f64,
    top_k: Option<usize>,
}

impl QwenSampler {
    pub fn new(temperature: f64, top_p: f64) -> Self {
        Self::with_top_k(temperature, top_p, None)
    }

    pub fn sample(&mut self, logits: &[f32]) -> nim_error::Result<u32> {
        if !self.temperature.is_finite()
            || self.temperature < 0.0
            || !self.top_p.is_finite()
            || self.top_p <= 0.0
            || self.top_p > 1.0
            || self.top_k == Some(0)
        {
            return Err(nim_error::Diagnostic::message(
                "invalid sampling temperature, top-p, or top-k",
            ));
        }

        if logits.iter().any(|value| value.is_nan() || *value == f32::INFINITY) {
            return Err(nim_error::Diagnostic::message("sampling received invalid logits"));
        }

        if self.temperature == 0.0 {
            let index = logits
                .iter()
                .enumerate()
                .filter(|(_, value)| value.is_finite())
                .max_by(|(left_index, left), (right_index, right)| {
                    left.total_cmp(right).then_with(|| right_index.cmp(left_index))
                })
                .map(|(index, _)| index)
                .ok_or_else(|| nim_error::Diagnostic::message("sampling received no finite logits"))?;

            return u32::try_from(index).map_err(nim_error::Diagnostic::from);
        }

        let mut values = logits
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, value)| value.is_finite())
            .collect::<Vec<_>>();
        values.sort_unstable_by(|left, right| right.1.total_cmp(&left.1).then_with(|| left.0.cmp(&right.0)));

        if values.is_empty() {
            return Err(nim_error::Diagnostic::message("sampling received no finite logits"));
        }

        let maximum = values[0].1 as f64;
        let mut probabilities = values
            .iter()
            .map(|(_, value)| ((*value as f64 - maximum) / self.temperature).exp())
            .collect::<Vec<_>>();
        let total = probabilities.iter().sum::<f64>();

        if let Some(k) = self.top_k {
            values.truncate(k);
            probabilities.truncate(k);
        }

        let mut cumulative = 0.0;
        let mut keep = probabilities.len();

        for (index, probability) in probabilities.iter().enumerate() {
            cumulative += *probability / total;

            if cumulative >= self.top_p {
                keep = index + 1;
                break;
            }
        }

        probabilities.truncate(keep);
        let mut sample = rand::random::<f64>() * probabilities.iter().sum::<f64>();

        for ((index, _), probability) in values.iter().zip(probabilities) {
            sample -= probability;

            if sample <= 0.0 {
                return u32::try_from(*index).map_err(nim_error::Diagnostic::from);
            }
        }

        u32::try_from(values[keep - 1].0).map_err(nim_error::Diagnostic::from)
    }

    pub fn with_top_k(temperature: f64, top_p: f64, top_k: Option<usize>) -> Self {
        Self {
            temperature,
            top_p,
            top_k,
        }
    }
}

pub fn repeat_penalty(logits: &mut [f32], penalty: f32, history: &[u32]) {
    for id in history.iter().copied().collect::<std::collections::HashSet<_>>() {
        if let Some(value) = logits.get_mut(id as usize) {
            if *value < 0.0 {
                *value *= penalty;
            } else {
                *value /= penalty;
            }
        }
    }
}
