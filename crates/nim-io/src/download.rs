use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Download {
    value: u64,
    total: Option<u64>,
    repository: String,
    filename: String,
    started_at: Instant,
    updated_at: Instant,
}

impl Download {
    pub fn new(repository: &str, filename: &str) -> Self {
        let now = Instant::now();

        Self {
            value: 0,
            total: None,
            repository: repository.to_string(),
            filename: filename.to_string(),
            started_at: now,
            updated_at: now,
        }
    }

    pub fn start(&self) {
        tracing::info!(
            target: "nim.io.download",
            repository = %self.repository,
            filename = %self.filename,
            downloaded_bytes = self.value,
            total_bytes = self.total,
            elapsed_seconds = self.started_at.elapsed().as_secs_f64(),
            "model download started",
        );
    }

    pub fn reset(&mut self, total: Option<u64>) {
        self.total = total;
        self.value = 0;
    }

    pub fn update(&mut self, bytes: usize) {
        self.value = self.value.saturating_add(bytes as u64);

        if !tracing::enabled!(target: "nim.io.download", tracing::Level::INFO) {
            return;
        }

        let now = Instant::now();

        if now.duration_since(self.updated_at) >= Duration::from_secs(1) {
            self.updated_at = now;
            tracing::info!(
                target: "nim.io.download",
                repository = %self.repository,
                filename = %self.filename,
                bytes = self.value,
                total_bytes = self.total,
                percent = self.percent(),
                elapsed_seconds = self.started_at.elapsed().as_secs_f64(),
                "model download progress",
            );
        }
    }

    pub fn complete(&self) {
        tracing::info!(
            target: "nim.io.download",
            repository = %self.repository,
            filename = %self.filename,
            bytes = self.value,
            total_bytes = self.total,
            percent = self.percent(),
            elapsed_seconds = self.started_at.elapsed().as_secs_f64(),
            "model download complete",
        );
    }

    pub fn failed(&self) {
        tracing::debug!(
            target: "nim.io.download",
            repository = %self.repository,
            filename = %self.filename,
            bytes = self.value,
            total_bytes = self.total,
            elapsed_seconds = self.started_at.elapsed().as_secs_f64(),
            "model download failed",
        );
    }

    pub fn cached(&self) {
        tracing::debug!(
            target: "nim.io.download",
            repository = %self.repository,
            filename = %self.filename,
            "model cache hit",
        );
    }

    pub fn percent(&self) -> Option<f64> {
        self.total
            .filter(|total| *total > 0)
            .map(|total| self.value as f64 / total as f64 * 100.0)
    }
}
