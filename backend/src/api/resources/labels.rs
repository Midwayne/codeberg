//! Fixed component labels for sampled processes. Command arguments are read
//! to recognize workers but never leave the collector.

use std::ffi::OsString;
use sysinfo::Process;

/// Browsers and URL openers the launcher starts are not Codeberg's own cost.
pub(super) fn excluded(process: &Process) -> bool {
    let name = base_name(process).to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);

    matches!(
        name,
        "ps" | "open"
            | "xdg-open"
            | "firefox"
            | "chrome"
            | "chromium"
            | "chromium-browser"
            | "safari"
    ) || ["google chrome", "microsoft edge"]
        .iter()
        .any(|browser| name == *browser || name.starts_with(&format!("{browser} helper")))
}

fn base_name(process: &Process) -> String {
    let name = process
        .exe()
        .and_then(|exe| exe.file_name())
        .map(|name| name.to_string_lossy().into_owned());

    name.unwrap_or_else(|| process.name().to_string_lossy().into_owned())
}

pub(super) fn label(process: &Process, web: bool) -> String {
    if web {
        return "Web server & learning".into();
    }

    let name = base_name(process);
    let arguments: Vec<_> = process.cmd().iter().map(OsString::as_os_str).collect();
    let text = |index: usize| {
        arguments
            .get(index)
            .map(|a| a.to_string_lossy().into_owned())
    };

    let search = arguments
        .windows(2)
        .any(|pair| pair[0] == "-m" && pair[1] == "searx.webapp");
    if search || name.contains("searxng") {
        return "Web search — SearXNG".into();
    }

    if let Some(at) = arguments
        .iter()
        .position(|arg| arg.to_string_lossy().ends_with("embedding_worker.py"))
    {
        let backend = text(at + 1).unwrap_or_else(|| crate::settings::word("CBERG_EMBED_BACKEND"));
        let model =
            text(at + 2).unwrap_or_else(|| std::env::var("CBERG_MODEL").unwrap_or_default());
        return embedding(&model, &backend);
    }

    match name.as_str() {
        "codeberg" => "Launcher".into(),
        "codeberg-d" => "Daemon".into(),
        "cberg-index" => "Indexer".into(),
        _ => name,
    }
}

fn embedding(model: &str, backend: &str) -> String {
    let lower = model.to_ascii_lowercase();
    let mut details = Vec::new();

    if lower.contains("qwen3") {
        details.push("Qwen3");
    }
    if lower.contains("embeddinggemma-2") {
        details.push("EmbeddingGemma 2");
    }

    match backend {
        "mlx" | "gemma-mlx" => details.push("MLX"),
        "llama" => details.push("llama.cpp"),
        "sentence-transformers" => details.push("Sentence Transformers"),
        _ => {}
    }

    if details.is_empty() {
        "Embedding worker".into()
    } else {
        format!("Embedding worker — {}", details.join("/"))
    }
}
