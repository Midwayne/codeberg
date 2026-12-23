mod deadline;
pub(crate) use deadline::shutdown_workers;
#[cfg(feature = "onnx")]
mod onnx;
use crate::cache::Cache;
use sha2::{Digest, Sha256};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::{ChildStdin, ChildStdout, Command, Stdio},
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

struct Process {
    input: ChildStdin,
    deadline: deadline::Deadline,
    output: BufReader<ChildStdout>,
    dim: usize,
    task_protocol: bool,
}

impl Worker {
    pub fn start(config: WorkerConfig) -> io::Result<Self> {
        let mut identity = format!("{}\0{}\0{}", config.backend, config.model, config.script);
        for path in [&config.model, &config.script] {
            if let Ok(m) = std::fs::metadata(path) {
                identity.push_str(&format!("{:?}:{}", m.modified(), m.len()));
            }
        }
        let runtime = Runtime::open(&config)?;
        let dim = runtime.dimension();
        let idle = std::env::var("CBERG_EMBED_IDLE_SECONDS")
            .ok()
            .filter(|v| !v.is_empty())
            .map_or(Ok(300), |v| v.parse::<u64>())
            .map_err(io::Error::other)?;
        if idle > 86400 {
            return Err(io::Error::other("invalid CBERG_EMBED_IDLE_SECONDS"));
        }
        let cache = Cache::open(config.cache.clone(), &identity, dim);
        Ok(Self {
            config,
            runtime: Some(runtime),
            dim,
            cache,
            last: std::time::Instant::now(),
            idle,
        })
    }

    pub fn dimension(&self) -> usize {
        self.dim
    }

    pub fn unload_idle(&mut self) {
        if self.idle != 0 && self.last.elapsed().as_secs() >= self.idle {
            self.runtime = None
        }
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

    pub fn prefill<'a>(
        &mut self,
        texts: impl Iterator<Item = &'a str>,
        stopped: &std::sync::Mutex<bool>,
    ) -> io::Result<()> {
        let size = std::env::var("CBERG_EMBED_BATCH")
            .ok()
            .filter(|s| !s.is_empty())
            .map_or(Ok(16), |s| s.parse::<usize>())
            .map_err(io::Error::other)?;
        if !(1..=1024).contains(&size) {
            return Err(io::Error::other("invalid CBERG_EMBED_BATCH"));
        }
        let mut seen = std::collections::HashSet::new();
        let mut missing = Vec::new();
        for text in texts {
            let key: [u8; 32] = Sha256::digest(text.as_bytes()).into();
            if seen.insert(key) && self.cache.get(&key).is_none() {
                missing.push((key, text))
            }
        }
        missing.sort_by_key(|(_, text)| text.len());
        for group in missing.chunks(size) {
            if *stopped.lock().unwrap() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let inputs: Vec<_> = group.iter().map(|(_, text)| *text).collect();
            let vectors = self.batch(&inputs, false)?;
            for ((key, _), vector) in group.iter().zip(vectors) {
                self.cache.insert(*key, vector.into());
            }
        }
        Ok(())
    }

    pub fn embed(&mut self, text: &str, query: bool) -> io::Result<Vec<f32>> {
        self.batch(&[text], query)?
            .pop()
            .ok_or_else(|| io::ErrorKind::InvalidData.into())
    }

    fn batch(&mut self, texts: &[&str], query: bool) -> io::Result<Vec<Vec<f32>>> {
        if self.runtime.is_none() {
            let runtime = Runtime::open(&self.config)?;
            if runtime.dimension() != self.dim {
                return Err(io::ErrorKind::InvalidData.into());
            }
            self.runtime = Some(runtime);
        }
        let result = match self.runtime.as_mut().unwrap() {
            Runtime::Process(p) => p.batch(texts, query),
            #[cfg(feature = "onnx")]
            Runtime::Onnx(m, _) => m.batch(texts),
        };
        self.last = std::time::Instant::now();
        if result.is_err() {
            self.runtime = None
        }
        let mut rows = result?;
        if rows.len() != texts.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        for values in &mut rows {
            if values.len() != self.dim {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let norm = values.iter().map(|x| x * x).sum::<f32>().sqrt();
            if !norm.is_finite() || norm == 0.0 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            for value in values {
                *value /= norm
            }
        }
        Ok(rows)
    }
}

pub struct Worker {
    config: WorkerConfig,
    pub cache: Cache,
    runtime: Option<Runtime>,
    dim: usize,
    last: std::time::Instant,
    idle: u64,
}

enum Runtime {
    Process(Process),
    #[cfg(feature = "onnx")]
    Onnx(Box<onnx::Model>, usize),
}

impl Runtime {
    fn open(config: &WorkerConfig) -> io::Result<Self> {
        #[cfg(feature = "onnx")]
        if config.backend == "onnx" {
            let mut model = std::panic::catch_unwind(|| onnx::Model::load(&config.model))
                .map_err(|_| {
                    io::Error::other("cannot load ONNX Runtime, check ORT_DYLIB_PATH")
                })??;
            let dim = model.batch(&["code"])?[0].len();
            return Ok(Self::Onnx(Box::new(model), dim));
        }
        Ok(Self::Process(Process::start(config.clone())?))
    }
    fn dimension(&self) -> usize {
        match self {
            Self::Process(p) => p.dim,
            #[cfg(feature = "onnx")]
            Self::Onnx(_, dim) => *dim,
        }
    }
}

impl Process {
    fn start(config: WorkerConfig) -> io::Result<Self> {
        let timeout = std::env::var("CBERG_EMBED_TIMEOUT_MS")
            .ok()
            .filter(|s| !s.is_empty())
            .map_or(Ok(300_000), |s| s.parse::<u64>())
            .map_err(io::Error::other)?;
        if !(1..=3_600_000).contains(&timeout) {
            return Err(io::Error::other("invalid CBERG_EMBED_TIMEOUT_MS"));
        }
        let mut child = deadline::spawn(
            Command::new(config.python)
                .args([config.script, config.backend.clone(), config.model])
                .env("CBERG_EMBED_BACKEND", &config.backend)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped()),
        )?;
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut worker = Self {
            input: child.stdin.take().unwrap(),
            deadline: deadline::Deadline::start(child, std::time::Duration::from_millis(timeout))?,
            output,
            dim: 0,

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
        worker.deadline.active(false)?;
        Ok(worker)
    }
    fn batch(&mut self, texts: &[&str], query: bool) -> io::Result<Vec<Vec<f32>>> {
        let count = texts.len() as u32
            | if query && self.task_protocol {
                1 << 31
            } else {
                0
            };
        self.deadline.active(true)?;
        let stdin = &mut self.input;
        stdin.write_all(&count.to_ne_bytes())?;
        for text in texts {
            let len = u32::try_from(text.len()).map_err(io::Error::other)?;
            stdin.write_all(&len.to_ne_bytes())?;
            stdin.write_all(text.as_bytes())?;
        }
        stdin.flush()?;
        let mut rows = Vec::with_capacity(texts.len());
        let mut buffer = vec![0; self.dim * 4];
        for _ in texts {
            self.output.read_exact(&mut buffer)?;
            rows.push(
                buffer
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|v| f32::from_ne_bytes(*v))
                    .collect(),
            );
        }
        self.deadline.active(false)?;
        Ok(rows)
    }
}
