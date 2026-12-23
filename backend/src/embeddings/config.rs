use std::io;

#[derive(Clone)]
pub struct WorkerConfig {
    pub cache: Option<std::path::PathBuf>,
    pub python: String,
    pub script: String,
    pub backend: String,
    pub model: String,
}

impl WorkerConfig {
    pub fn from_env() -> io::Result<Option<Self>> {
        use std::env::var;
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
        let script = if backend == "onnx" {
            if !cfg!(feature = "onnx") {
                return Err(io::Error::other(
                    "Enable ONNX with cargo build --features onnx or set CODEBERG_VECTOR=false",
                ));
            }
            std::path::Path::new(&model)
                .with_file_name("tokenizer.json")
                .to_string_lossy()
                .into_owned()
        } else {
            var("CBERG_EMBED_WORKER").map_err(io::Error::other)?
        };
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
