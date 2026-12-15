use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use nim_ai::{Asset, AssetData, ModelId, Repository};

#[derive(Clone, Debug)]
pub struct Entry {
    pub dtype: u32,
    pub shape: Vec<usize>,
    offset: u64,
    length: usize,
}

#[derive(Clone, Debug)]
pub enum Value {
    Unsigned(u64),
    Signed(i64),
    Float(f64),
    String(String),
    Bool(bool),
}

pub struct Reader {
    pub metadata: BTreeMap<String, Value>,
    pub tensors: BTreeMap<String, Entry>,
    file: std::fs::File,
}

impl Reader {
    pub fn open(path: impl AsRef<Path>) -> nim_error::Result<Self> {
        let mut file = std::fs::File::open(path)?;
        let length = file.metadata()?.len();
        let mut magic = [0; 4];
        file.read_exact(&mut magic)?;

        if &magic != b"GGUF" {
            return Err(nim_error::Diagnostic::message("invalid GGUF magic"));
        }

        let version = read_u32(&mut file)?;

        if !(2..=3).contains(&version) {
            return Err(nim_error::Diagnostic::message(format!("unsupported GGUF version {version}")));
        }

        let tensor_count = read_u64(&mut file)?;
        let metadata_count = read_u64(&mut file)?;

        if tensor_count > length / 24 || metadata_count > length / 12 {
            return Err(nim_error::Diagnostic::message("invalid GGUF entry count"));
        }

        let mut metadata = BTreeMap::new();
        let mut keys = BTreeSet::new();

        for _ in 0..metadata_count {
            let name = read_string(&mut file, length)?;
            let dtype = read_u32(&mut file)?;
            let keep = name == "general.architecture"
                || name == "general.alignment"
                || name.starts_with("qwen2.")
                || name.starts_with("qwen3.");

            if !keys.insert(name.clone()) {
                return Err(nim_error::Diagnostic::message(format!("duplicate GGUF metadata `{name}`")));
            }

            if let Some(value) = read_value(&mut file, length, dtype, keep)? {
                metadata.insert(name, value);
            }
        }

        let alignment = match metadata.get("general.alignment") {
            None => 32,
            Some(Value::Unsigned(value)) if *value > 0 && value.is_power_of_two() => *value,
            _ => return Err(nim_error::Diagnostic::message("invalid GGUF alignment")),
        };
        let mut tensors = BTreeMap::new();

        for _ in 0..tensor_count {
            let name = read_string(&mut file, length)?;
            let rank = read_u32(&mut file)?;

            if rank == 0 || rank > 4 {
                return Err(nim_error::Diagnostic::message(format!("unsupported GGUF rank for `{name}`")));
            }

            let mut shape = Vec::with_capacity(rank as usize);
            let mut elements = 1usize;

            for _ in 0..rank {
                let dim = usize::try_from(read_u64(&mut file)?).map_err(nim_error::Diagnostic::message)?;
                elements = elements
                    .checked_mul(dim)
                    .filter(|_| dim != 0)
                    .ok_or_else(|| nim_error::Diagnostic::message(format!("invalid GGUF shape for `{name}`")))?;
                shape.push(dim);
            }

            shape.reverse();
            let dtype = read_u32(&mut file)?;
            let offset = read_u64(&mut file)?;
            let (block, bytes) = layout(dtype)
                .ok_or_else(|| nim_error::Diagnostic::message(format!("unsupported GGUF tensor type {dtype} for `{name}`")))?;

            if !elements.is_multiple_of(block) || offset % alignment != 0 {
                return Err(nim_error::Diagnostic::message(format!(
                    "invalid GGUF block layout for `{name}`"
                )));
            }

            let tensor_length = (elements / block)
                .checked_mul(bytes)
                .ok_or_else(|| nim_error::Diagnostic::message(format!("GGUF tensor `{name}` is too large")))?;

            if tensors
                .insert(
                    name.clone(),
                    Entry {
                        dtype,
                        shape,
                        offset,
                        length: tensor_length,
                    },
                )
                .is_some()
            {
                return Err(nim_error::Diagnostic::message(format!("duplicate GGUF tensor `{name}`")));
            }
        }

        let position = file.stream_position()?;
        let data = position
            .checked_add(alignment - 1)
            .map(|n| n & !(alignment - 1))
            .filter(|n| *n <= length)
            .ok_or_else(|| nim_error::Diagnostic::message("invalid GGUF data offset"))?;
        let mut ranges = Vec::with_capacity(tensors.len());

        for (name, tensor) in &mut tensors {
            tensor.offset = data
                .checked_add(tensor.offset)
                .ok_or_else(|| nim_error::Diagnostic::message(format!("GGUF tensor `{name}` offset overflows")))?;
            let end = tensor
                .offset
                .checked_add(tensor.length as u64)
                .filter(|end| *end <= length)
                .ok_or_else(|| nim_error::Diagnostic::message(format!("GGUF tensor `{name}` is truncated")))?;
            ranges.push((tensor.offset, end));
        }

        ranges.sort_unstable();

        if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
            return Err(nim_error::Diagnostic::message("GGUF tensor ranges overlap"));
        }

        Ok(Self { metadata, tensors, file })
    }

    pub fn validate(&self, config: &super::config::Config, architecture: &str) -> nim_error::Result<()> {
        if !matches!(self.metadata.get("general.architecture"), Some(Value::String(value)) if value == architecture) {
            return Err(nim_error::Diagnostic::message(format!(
                "GGUF architecture does not match `{architecture}`"
            )));
        }

        let fields = [
            ("block_count", config.num_hidden_layers),
            ("embedding_length", config.hidden_size),
            ("feed_forward_length", config.intermediate_size),
            ("attention.head_count", config.num_attention_heads),
            ("attention.head_count_kv", config.num_key_value_heads),
        ];

        for (name, expected) in fields {
            let key = format!("{architecture}.{name}");

            if !matches!(self.metadata.get(&key), Some(Value::Unsigned(value)) if *value == expected as u64) {
                return Err(nim_error::Diagnostic::message(format!(
                    "GGUF `{key}` does not match configuration"
                )));
            }
        }

        let key = format!("{architecture}.context_length");

        if !matches!(self.metadata.get(&key), Some(Value::Unsigned(value)) if *value > 0 && usize::try_from(*value).is_ok()) {
            return Err(nim_error::Diagnostic::message(format!("GGUF `{key}` is missing or invalid")));
        }

        for (name, expected) in [
            ("rope.freq_base", config.rope_theta),
            ("attention.layer_norm_rms_epsilon", config.rms_norm_eps),
        ] {
            let key = format!("{architecture}.{name}");

            if let Some(value) = self.metadata.get(&key)
                && !matches!(value, Value::Float(value) if value.is_finite() && (*value - expected).abs() <= expected.abs() * 1e-5)
            {
                return Err(nim_error::Diagnostic::message(format!(
                    "GGUF `{key}` does not match configuration"
                )));
            }
        }

        if architecture == "qwen3" {
            for name in ["attention.key_length", "attention.value_length"] {
                let key = format!("{architecture}.{name}");

                if let Some(value) = self.metadata.get(&key)
                    && !matches!(value, Value::Unsigned(value) if *value == config.head_dim as u64)
                {
                    return Err(nim_error::Diagnostic::message(format!(
                        "GGUF `{key}` does not match configuration"
                    )));
                }
            }
        }

        let key = format!("{architecture}.rope.scaling.type");

        if let Some(value) = self.metadata.get(&key)
            && !matches!(value, Value::String(value) if value == "none")
        {
            return Err(nim_error::Diagnostic::message(format!("unsupported GGUF `{key}`")));
        }

        let head_dim = if architecture == "qwen3" {
            config.head_dim
        } else {
            config.hidden_size.checked_div(config.num_attention_heads).unwrap_or(0)
        };
        let key = format!("{architecture}.rope.dimension_count");

        if let Some(value) = self.metadata.get(&key)
            && !matches!(value, Value::Unsigned(value) if *value == head_dim as u64)
        {
            return Err(nim_error::Diagnostic::message(format!("unsupported GGUF `{key}`")));
        }

        let hidden = config.hidden_size;
        let query = config
            .num_attention_heads
            .checked_mul(head_dim)
            .ok_or_else(|| nim_error::Diagnostic::message("GGUF attention shape overflows"))?;
        let key = config
            .num_key_value_heads
            .checked_mul(head_dim)
            .ok_or_else(|| nim_error::Diagnostic::message("GGUF attention shape overflows"))?;
        self.expect_tensor("token_embd.weight", &[config.vocab_size, hidden], false)?;
        self.expect_tensor("output_norm.weight", &[hidden], true)?;

        if self.tensors.contains_key("output.weight") {
            self.expect_tensor("output.weight", &[config.vocab_size, hidden], false)?;
        }

        for index in 0..config.num_hidden_layers {
            let prefix = format!("blk.{index}");

            for (name, rows, width) in [
                ("attn_q", query, hidden),
                ("attn_k", key, hidden),
                ("attn_v", key, hidden),
                ("attn_output", hidden, query),
                ("ffn_gate", config.intermediate_size, hidden),
                ("ffn_up", config.intermediate_size, hidden),
                ("ffn_down", hidden, config.intermediate_size),
            ] {
                self.expect_tensor(&format!("{prefix}.{name}.weight"), &[rows, width], false)?;
            }

            for name in ["attn_norm", "ffn_norm"] {
                self.expect_tensor(&format!("{prefix}.{name}.weight"), &[hidden], true)?;
            }

            if architecture == "qwen3" {
                for name in ["attn_q_norm", "attn_k_norm"] {
                    self.expect_tensor(&format!("{prefix}.{name}.weight"), &[head_dim], true)?;
                }
            }

            if architecture == "qwen2" || config.attention_bias {
                for (name, size) in [("attn_q", query), ("attn_k", key), ("attn_v", key)] {
                    self.expect_tensor(&format!("{prefix}.{name}.bias"), &[size], true)?;
                }
            }

            if architecture == "qwen3" && config.attention_bias {
                self.expect_tensor(&format!("{prefix}.attn_output.bias"), &[hidden], true)?;
            }
        }

        Ok(())
    }

    fn expect_tensor(&self, name: &str, shape: &[usize], floating: bool) -> nim_error::Result<()> {
        let tensor = self
            .tensors
            .get(name)
            .ok_or_else(|| nim_error::Diagnostic::message(format!("missing GGUF tensor `{name}`")))?;

        if tensor.shape != shape {
            return Err(nim_error::Diagnostic::message(format!(
                "GGUF tensor `{name}` has an invalid shape"
            )));
        }

        if floating && !matches!(tensor.dtype, 0 | 1 | 30) {
            return Err(nim_error::Diagnostic::message(format!(
                "GGUF tensor `{name}` must be floating point"
            )));
        }

        if !floating && !matches!(tensor.dtype, 0 | 1 | 30) {
            let (block, bytes) = layout(tensor.dtype)
                .ok_or_else(|| nim_error::Diagnostic::message(format!("unsupported GGUF tensor `{name}`")))?;

            let elements = shape
                .iter()
                .try_fold(1usize, |count, dimension| count.checked_mul(*dimension));

            if shape.last().is_none_or(|width| !width.is_multiple_of(block))
                || elements.is_none_or(|count| count > u32::MAX as usize)
                || elements
                    .and_then(|count| (count / block).checked_mul(bytes))
                    .is_none_or(|count| count > u32::MAX as usize)
            {
                return Err(nim_error::Diagnostic::message(format!(
                    "unsupported GGUF tensor layout for `{name}`"
                )));
            }
        }

        Ok(())
    }

    fn validate_device(&self, device: &burn::tensor::Device) -> nim_error::Result<()> {
        if self.tensors.values().any(|entry| entry.dtype == 1) && !device.supports_dtype(burn::tensor::DType::F16) {
            return Err(nim_error::Diagnostic::message("device does not support GGUF FP16 tensors"));
        }

        if self.tensors.values().any(|entry| !matches!(entry.dtype, 0 | 1 | 30))
            && !device.supports_dtype(burn::tensor::DType::U32)
        {
            return Err(nim_error::Diagnostic::message("device does not support GGUF packed tensors"));
        }

        if self.tensors.values().any(|entry| !matches!(entry.dtype, 0 | 1 | 30)) {
            super::packed::validate_device(device)?;
        }

        Ok(())
    }

    pub fn context_limit(&self, architecture: &str, maximum: usize) -> nim_error::Result<usize> {
        let key = format!("{architecture}.context_length");
        match self.metadata.get(&key) {
            Some(Value::Unsigned(value)) if *value > 0 => {
                Ok(usize::try_from(*value).map_err(nim_error::Diagnostic::message)?.min(maximum))
            }
            _ => Err(nim_error::Diagnostic::message(format!("GGUF `{key}` is missing or invalid"))),
        }
    }

    pub fn read(&mut self, name: &str) -> nim_error::Result<Vec<u8>> {
        let entry = self
            .tensors
            .get(name)
            .ok_or_else(|| nim_error::Diagnostic::message(format!("missing GGUF tensor `{name}`")))?;
        self.file.seek(SeekFrom::Start(entry.offset))?;
        let mut bytes = vec![0; entry.length];
        self.file.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

pub async fn resolve(
    repo: &dyn Repository,
    id: &ModelId,
    config: &super::config::Config,
    architecture: &str,
    device: &burn::tensor::Device,
) -> nim_error::Result<PathBuf> {
    let known = match id.to_string().as_str() {
        crate::qwen2::QUANTIZED_MODEL => Some(crate::qwen2::WEIGHTS),
        crate::qwen3::QUANTIZED_MODEL => Some(crate::qwen3::WEIGHTS),
        crate::qwen3::COMPLETION_QUANTIZED_MODEL => Some(crate::qwen3::COMPLETION_WEIGHTS),
        _ => None,
    };
    let mut directories = vec![PathBuf::new()];
    let mut files = Vec::new();

    while let Some(directory) = directories.pop() {
        match repo.read(&directory).await? {
            AssetData::Directory(entries) => {
                for entry in entries {
                    match entry {
                        Asset::Directory(directory) => directories.push(directory.path().to_path_buf()),
                        Asset::File(file) => {
                            let path = file.path().to_string_lossy().to_string();
                            let lower = path.to_ascii_lowercase();

                            if lower.ends_with(".gguf") && !lower.contains("-of-") {
                                files.push(path);
                            }
                        }
                    }
                }
            }
            AssetData::File(_) => return Err(nim_error::Diagnostic::message("GGUF repository path is not a directory")),
        }
    }

    files.sort_by_key(|name| {
        let lower = name.to_ascii_lowercase();
        let rank = if known == Some(name.as_str()) {
            0
        } else if lower.ends_with("q4_k_m.gguf") {
            1
        } else if lower.ends_with("q8_0.gguf") {
            2
        } else {
            3
        };
        (rank, lower)
    });
    let mut failures = Vec::new();

    for name in files {
        let path = match crate::files::resolve(repo, &name).await {
            Ok(path) => path,
            Err(error) => {
                failures.push(format!("{name}: {error}"));
                continue;
            }
        };
        let check = path.clone();
        let config = config.clone();
        let architecture = architecture.to_owned();
        let device = device.clone();
        let result = tokio::task::spawn_blocking(move || {
            let reader = Reader::open(check)?;
            reader.validate(&config, &architecture)?;
            reader.validate_device(&device)
        })
        .await
        .map_err(nim_error::Diagnostic::message)?;

        match result {
            Ok(_) => return Ok(path),
            Err(error) => failures.push(format!("{name}: {error}")),
        }
    }

    Err(nim_error::Diagnostic::message(format!(
        "{id} has no supported GGUF weights{}",
        if failures.is_empty() {
            String::new()
        } else {
            format!(": {}", failures.join("; "))
        }
    )))
}

fn layout(dtype: u32) -> Option<(usize, usize)> {
    match dtype {
        0 => Some((1, 4)),
        1 | 30 => Some((1, 2)),
        2 => Some((32, 18)),
        3 => Some((32, 20)),
        6 => Some((32, 22)),
        7 => Some((32, 24)),
        8 => Some((32, 34)),
        10 => Some((256, 84)),
        11 => Some((256, 110)),
        12 => Some((256, 144)),
        13 => Some((256, 176)),
        14 => Some((256, 210)),
        _ => None,
    }
}

fn read_u32(file: &mut std::fs::File) -> nim_error::Result<u32> {
    let mut bytes = [0; 4];
    file.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

fn read_u64(file: &mut std::fs::File) -> nim_error::Result<u64> {
    let mut bytes = [0; 8];
    file.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}

fn skip(file: &mut std::fs::File, length: u64, bytes: u64) -> nim_error::Result<()> {
    let position = file.stream_position()?;
    let end = position
        .checked_add(bytes)
        .filter(|end| *end <= length)
        .ok_or_else(|| nim_error::Diagnostic::message("truncated GGUF metadata"))?;
    file.seek(SeekFrom::Start(end))?;
    Ok(())
}

fn read_string(file: &mut std::fs::File, length: u64) -> nim_error::Result<String> {
    let size = read_u64(file)?;

    if size > 16 * 1024 * 1024 || size > length.saturating_sub(file.stream_position()?) {
        return Err(nim_error::Diagnostic::message("invalid GGUF string length"));
    }

    let mut bytes = vec![0; size as usize];
    file.read_exact(&mut bytes)?;
    String::from_utf8(bytes).map_err(nim_error::Diagnostic::message)
}

fn read_value(file: &mut std::fs::File, length: u64, dtype: u32, keep: bool) -> nim_error::Result<Option<Value>> {
    if dtype == 9 {
        let element = read_u32(file)?;
        let count = read_u64(file)?;

        if count > length {
            return Err(nim_error::Diagnostic::message("invalid GGUF array length"));
        }

        if element == 9 {
            return Err(nim_error::Diagnostic::message("nested GGUF arrays are unsupported"));
        }

        let width = match element {
            0 | 1 | 7 => Some(1u64),
            2 | 3 => Some(2),
            4..=6 => Some(4),
            10..=12 => Some(8),
            _ => None,
        };

        if let Some(width) = width {
            let bytes = count
                .checked_mul(width)
                .ok_or_else(|| nim_error::Diagnostic::message("GGUF array length overflows"))?;
            skip(file, length, bytes)?;
            return Ok(None);
        }

        for _ in 0..count {
            read_value(file, length, element, false)?;
        }

        return Ok(None);
    }

    if dtype == 8 {
        if keep {
            return Ok(Some(Value::String(read_string(file, length)?)));
        }

        let size = read_u64(file)?;
        skip(file, length, size)?;
        return Ok(None);
    }

    let size = match dtype {
        0 | 1 | 7 => 1,
        2 | 3 => 2,
        4..=6 => 4,
        10..=12 => 8,
        _ => {
            return Err(nim_error::Diagnostic::message(format!(
                "unsupported GGUF metadata type {dtype}"
            )));
        }
    };
    let mut bytes = [0u8; 8];
    file.read_exact(&mut bytes[..size])?;

    if !keep {
        return Ok(None);
    }

    let value = match dtype {
        0 => Value::Unsigned(bytes[0] as u64),
        1 => Value::Signed((bytes[0] as i8) as i64),
        2 => Value::Unsigned(u16::from_le_bytes(bytes[..2].try_into().unwrap()) as u64),
        3 => Value::Signed(i16::from_le_bytes(bytes[..2].try_into().unwrap()) as i64),
        4 => Value::Unsigned(u32::from_le_bytes(bytes[..4].try_into().unwrap()) as u64),
        5 => Value::Signed(i32::from_le_bytes(bytes[..4].try_into().unwrap()) as i64),
        6 => Value::Float(f32::from_le_bytes(bytes[..4].try_into().unwrap()) as f64),
        7 if bytes[0] <= 1 => Value::Bool(bytes[0] != 0),
        10 => Value::Unsigned(u64::from_le_bytes(bytes)),
        11 => Value::Signed(i64::from_le_bytes(bytes)),
        12 => Value::Float(f64::from_le_bytes(bytes)),
        _ => return Err(nim_error::Diagnostic::message("invalid GGUF metadata value")),
    };
    Ok(Some(value))
}
