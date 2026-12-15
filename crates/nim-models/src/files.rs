use std::path::{Path, PathBuf};
use std::time::Instant;

use nim_ai::Repository;

pub async fn resolve(repo: &dyn Repository, name: &str) -> nim_error::Result<PathBuf> {
    let resource = if name.ends_with(".safetensors") || name.ends_with(".bin") || name.ends_with(".bpk") {
        wait_for("loading model weights", name, repo.resolve(Path::new(name))).await?
    } else {
        repo.resolve(Path::new(name)).await?
    };

    Ok(resource.path()?.to_path_buf())
}

pub async fn wait_for<T>(stage: &str, name: &str, operation: impl Future<Output = nim_error::Result<T>>) -> nim_error::Result<T> {
    let started = Instant::now();
    tracing::info!(target: "nim_ai::models", stage, name, "model loading started");
    let result = operation.await;

    match &result {
        Ok(_) => {
            tracing::info!(target: "nim_ai::models", stage, name, elapsed_seconds = started.elapsed().as_secs(), "model loading step finished")
        }
        Err(error) => {
            tracing::warn!(target: "nim_ai::models", stage, name, elapsed_seconds = started.elapsed().as_secs(), error = %error.source(), "model loading step failed")
        }
    }

    result
}

pub async fn json<T: serde::de::DeserializeOwned>(repo: &dyn Repository, name: &str) -> nim_error::Result<T> {
    let data = repo.read(Path::new(name)).await?;
    let bytes = data
        .bytes()
        .ok_or_else(|| nim_error::Diagnostic::message(format!("{name} is not a file")))?;
    Ok(serde_json::from_slice(bytes)?)
}

pub async fn tokenizer(repo: &dyn Repository) -> nim_error::Result<tokenizers::Tokenizer> {
    if repo.exists(Path::new("tokenizer.json")).await {
        return nim_ai::from_file(resolve(repo, "tokenizer.json").await?);
    }

    if repo.exists(Path::new("vocab.json")).await {
        let vocab = resolve(repo, "vocab.json").await?;
        let merges = resolve(repo, "merges.txt").await?;
        let added = if repo.exists(Path::new("added_tokens.json")).await {
            Some(resolve(repo, "added_tokens.json").await?)
        } else {
            None
        };

        let special = if repo.exists(Path::new("special_tokens_map.json")).await {
            Some(resolve(repo, "special_tokens_map.json").await?)
        } else {
            None
        };

        return nim_ai::from_bpe(vocab, merges, added.as_deref(), special.as_deref());
    }

    let lowercase = if repo.exists(Path::new("tokenizer_config.json")).await {
        let value: serde_json::Value = json(repo, "tokenizer_config.json").await?;
        value.get("do_lower_case").and_then(|v| v.as_bool()).unwrap_or(false)
    } else {
        false
    };

    nim_ai::from_vocab(resolve(repo, "vocab.txt").await?, lowercase)
}
