use std::env::var;
use std::io;
use std::ops::RangeInclusive;
use std::time::Duration;

#[derive(Clone)]
pub struct WorkerConfig {
    pub cache: Option<std::path::PathBuf>,
    pub python: String,
    pub script: String,
    pub backend: String,
    pub model: String,
}

impl WorkerConfig {
    pub(super) fn cache_identity(&self) -> String {
        let mut identity = format!("{}\0{}\0{}", self.backend, self.model, self.script);

        for path in [&self.model, &self.script] {
            if let Ok(metadata) = std::fs::metadata(path) {
                identity.push_str(&format!("{:?}:{}", metadata.modified(), metadata.len()));
            }
        }

        identity
    }

    pub fn from_env() -> io::Result<Option<Self>> {
        let model = var("CBERG_MODEL").unwrap_or_default();
        if model.is_empty()
            || matches!(
                var("CODEBERG_VECTOR")
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase()
                    .as_str(),
                "false" | "0" | "off" | "no"
            )
        {
            return Ok(None);
        }

        let backend = var("CBERG_EMBED_BACKEND")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "onnx".into());
        if !matches!(
            backend.as_str(),
            "onnx" | "mlx" | "llama" | "gemma-mlx" | "sentence-transformers"
        ) {
            return Err(io::Error::other("invalid CBERG_EMBED_BACKEND"));
        }

        let script = worker_script(&backend, &model)?;
        let python = var("CBERG_EMBED_PYTHON").unwrap_or_else(|_| "python3".into());

        Ok(Some(Self {
            cache: std::env::var_os("CBERG_INDEX_PATH")
                .filter(|p| !p.is_empty())
                .map(Into::into),
            python,
            script,
            backend,
            model,
        }))
    }
}

fn worker_script(backend: &str, model: &str) -> io::Result<String> {
    if backend != "onnx" {
        return var("CBERG_EMBED_WORKER").map_err(io::Error::other);
    }

    if !cfg!(feature = "onnx") {
        return Err(io::Error::other(
            "Enable ONNX with cargo build --features onnx or set CODEBERG_VECTOR=false",
        ));
    }

    Ok(std::path::Path::new(model)
        .with_file_name("tokenizer.json")
        .to_string_lossy()
        .into_owned())
}

fn setting(name: &str, default: u64, range: RangeInclusive<u64>) -> io::Result<u64> {
    let value = var(name)
        .ok()
        .filter(|s| !s.is_empty())
        .map_or(Ok(default), |s| s.parse())
        .map_err(io::Error::other)?;

    if !range.contains(&value) {
        return Err(io::Error::other(format!("invalid {name}")));
    }

    Ok(value)
}

pub(super) fn idle_timeout() -> io::Result<Duration> {
    setting("CBERG_EMBED_IDLE_SECONDS", 300, 0..=86_400).map(Duration::from_secs)
}

pub(super) fn request_timeout() -> io::Result<Duration> {
    setting("CBERG_EMBED_TIMEOUT_MS", 300_000, 1..=3_600_000).map(Duration::from_millis)
}

pub(super) fn batch_size() -> io::Result<usize> {
    setting("CBERG_EMBED_BATCH", 16, 1..=1024).map(|size| size as usize)
}
