use crate::cache::Cache;
use sha2::{Digest, Sha256};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::{Child, ChildStdout, Command, Stdio},
};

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
        let backend = var("CBERG_EMBED_BACKEND").unwrap_or_default();
        if !matches!(
            backend.as_str(),
            "mlx" | "llama" | "gemma-mlx" | "sentence-transformers"
        ) {
            return Err(io::Error::other(
                "Rust currently requires a worker embedding backend or CODEBERG_VECTOR=false",
            ));
        }
        let script = var("CBERG_EMBED_WORKER").map_err(io::Error::other)?;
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

pub struct Worker {
    pub cache: Cache,
    child: Child,
    output: BufReader<ChildStdout>,
    dim: usize,
    task_protocol: bool,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Worker {
    pub fn start(config: WorkerConfig) -> io::Result<Self> {
        let mut identity = format!("{}\0{}\0{}", config.backend, config.model, config.script);
        for path in [&config.model, &config.script] {
            if let Ok(m) = std::fs::metadata(path) {
                identity.push_str(&format!("{:?}:{}", m.modified(), m.len()));
            }
        }
        let mut child = Command::new(config.python)
            .args([config.script, config.backend.clone(), config.model])
            .env("CBERG_EMBED_BACKEND", &config.backend)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut worker = Self {
            child,
            output,
            dim: 0,
            cache: Cache::open(None, "", 0),
            task_protocol: matches!(
                config.backend.as_str(),
                "gemma-mlx" | "sentence-transformers"
            ),
        };
        let mut header = String::new();
        worker.output.by_ref().take(64).read_line(&mut header)?;
        worker.dim = header
            .trim()
            .strip_prefix("READY ")
            .and_then(|s| s.parse().ok())
            .filter(|v| (1..=16384).contains(v))
            .ok_or(io::ErrorKind::InvalidData)?;
        worker.cache = Cache::open(config.cache, &identity, worker.dim);
        Ok(worker)
    }

    pub fn document(&mut self, text: &str) -> io::Result<std::sync::Arc<[f32]>> {
        let key = Sha256::digest(text.as_bytes()).into();
        if let Some(values) = self.cache.get(&key) {
            return Ok(values);
        }
        let values: std::sync::Arc<[f32]> = self.embed(text, false)?.into();
        self.cache.insert(key, values.clone());
        Ok(values)
    }

    pub fn embed(&mut self, text: &str, query: bool) -> io::Result<Vec<f32>> {
        let count = if query && self.task_protocol {
            0x80000001u32
        } else {
            1
        };
        let stdin = self.child.stdin.as_mut().unwrap();
        stdin.write_all(&count.to_ne_bytes())?;
        stdin.write_all(&(text.len() as u32).to_ne_bytes())?;
        stdin.write_all(text.as_bytes())?;
        stdin.flush()?;

        let mut buffer = vec![0u8; self.dim * 4];
        self.output.read_exact(&mut buffer)?;
        let mut values: Vec<_> = buffer
            .as_chunks::<4>()
            .0
            .iter()
            .map(|v| f32::from_ne_bytes(*v))
            .collect();
        let norm = values.iter().map(|x| x * x).sum::<f32>().sqrt();
        if !norm.is_finite() || norm == 0.0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        for value in &mut values {
            *value /= norm
        }
        Ok(values)
    }
}
