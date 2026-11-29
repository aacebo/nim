use std::path::{Path, PathBuf};
use std::sync::Arc;

use candle_core::{DType, Device};
use candle_nn::VarBuilder;
use nim_ai::resources::{Asset, AssetData, Repository};

pub async fn repository(model: &nim_ai::models::ModelRef) -> nim_error::Result<Arc<dyn Repository>> {
    use nim_ai::models::ModelRef;
    use nim_ai::resources::Uri;

    match model {
        ModelRef::Hub(id) => {
            #[cfg(feature = "hf")]
            {
                use nim_ai::resources::DataSource;

                nim_io::hf::HuggingFace.load(id).await
            }
            #[cfg(not(feature = "hf"))]
            {
                let _ = id;
                Err(nim_error::Diagnostic::message("Hugging Face support is disabled"))
            }
        }
        ModelRef::Resource(resource) => match &resource.uri {
            Uri::Local(path) => Ok(Arc::new(nim_io::fs::FileSystemRepository::new(path))),
            Uri::Http(_) => {
                #[cfg(feature = "http")]
                {
                    Ok(Arc::new(nim_io::http::HttpRepository::new(resource.uri.clone())))
                }
                #[cfg(not(feature = "http"))]
                {
                    Err(nim_error::Diagnostic::message("HTTP support is disabled"))
                }
            }
        },
    }
}

pub async fn gguf(repo: &dyn Repository, model: &nim_ai::models::ModelRef) -> nim_error::Result<String> {
    let known = match model.to_string().as_str() {
        crate::qwen2::QUANTIZED_MODEL => Some(crate::qwen2::WEIGHTS),
        crate::qwen3::QUANTIZED_MODEL => Some(crate::qwen3::WEIGHTS),
        crate::qwen3::COMPLETION_QUANTIZED_MODEL => Some(crate::qwen3::COMPLETION_WEIGHTS),
        _ => None,
    };

    if let Some(name) = known {
        return Ok(name.to_string());
    }

    let mut directories = vec![PathBuf::new()];
    let mut files = Vec::new();

    while let Some(directory) = directories.pop() {
        let assets = match repo.read(&directory).await? {
            AssetData::Directory(assets) => assets,
            AssetData::File(_) => {
                return Err(nim_error::Diagnostic::message(format!(
                    "{} is not a directory",
                    directory.display()
                )));
            }
        };

        for asset in assets {
            match asset {
                Asset::Directory(directory) => directories.push(directory.path().to_path_buf()),
                Asset::File(file) => {
                    let name = file.path().to_string_lossy().to_string();

                    if name.to_ascii_lowercase().ends_with(".gguf") && !name.contains("-of-") {
                        files.push(name);
                    }
                }
            }
        }
    }

    files
        .into_iter()
        .min_by_key(|name| {
            let name = name.to_ascii_lowercase();
            let rank = if name.ends_with("q4_k_m.gguf") {
                0
            } else if name.ends_with("q8_0.gguf") {
                1
            } else {
                2
            };

            (rank, name)
        })
        .ok_or_else(|| nim_error::Diagnostic::message(format!("{model} has no supported GGUF weights")))
}

pub async fn resolve(repo: &dyn Repository, name: &str) -> nim_error::Result<PathBuf> {
    Ok(repo.resolve(Path::new(name)).await?.path()?.to_path_buf())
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
        return nim_ai::models::from_file(resolve(repo, "tokenizer.json").await?);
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

        return nim_ai::models::from_bpe(vocab, merges, added.as_deref(), special.as_deref());
    }

    let lowercase = if repo.exists(Path::new("tokenizer_config.json")).await {
        let value: serde_json::Value = json(repo, "tokenizer_config.json").await?;
        value.get("do_lower_case").and_then(|v| v.as_bool()).unwrap_or(false)
    } else {
        false
    };

    nim_ai::models::from_vocab(resolve(repo, "vocab.txt").await?, lowercase)
}

pub async fn vars(repo: &dyn Repository, device: &Device) -> nim_error::Result<VarBuilder<'static>> {
    let paths = if repo.exists(Path::new("model.safetensors.index.json")).await {
        #[derive(serde::Deserialize)]
        struct Index {
            weight_map: std::collections::BTreeMap<String, String>,
        }

        let index: Index = json(repo, "model.safetensors.index.json").await?;
        let files = index.weight_map.into_values().collect::<std::collections::BTreeSet<_>>();

        if files.is_empty() {
            return Err(nim_error::Diagnostic::message("safetensors index contains no weights"));
        }

        let mut paths = Vec::new();

        for file in files {
            paths.push(resolve(repo, &file).await?);
        }

        paths
    } else if repo.exists(Path::new("model.safetensors")).await {
        vec![resolve(repo, "model.safetensors").await?]
    } else {
        Vec::new()
    };

    if !paths.is_empty() {
        return Ok(unsafe { VarBuilder::from_mmaped_safetensors(&paths, DType::F32, device) }?);
    }

    Ok(VarBuilder::from_pth(
        resolve(repo, "pytorch_model.bin").await?,
        DType::F32,
        device,
    )?)
}

pub fn device() -> nim_error::Result<Device> {
    #[cfg(target_os = "macos")]
    {
        Ok(Device::new_metal(0)?)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(Device::Cpu)
    }
}
