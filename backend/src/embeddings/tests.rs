use super::{document_key, Embedder, WorkerConfig};
use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn config(dir: &tempfile::TempDir) -> WorkerConfig {
    WorkerConfig {
        model: "fixture".into(),
        script: dir.path().join("worker.py").to_str().unwrap().into(),
        backend: "gemma-mlx".into(),
        python: "python3".into(),
        cache: Some(dir.path().join("index")),
    }
}

const GOOD: &str = include_str!("../../tests/fixtures/embed_worker_mock.py");

/// Embed one document and return its cached vector.
fn document(embedder: &Embedder, text: &str) -> std::io::Result<Arc<[f32]>> {
    let key = document_key(text);
    embedder.embed_batch(&[(key, text)])?;

    Ok(embedder.cache().vector(&key).unwrap().into())
}

#[test]
fn failed_worker_frames_never_publish_bad_vectors() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(&dir);
    for header in ["READY 0", "READY 999999", "not ready"] {
        fs::write(&cfg.script, format!("print('{header}')")).unwrap();
        assert!(Embedder::start(cfg.clone()).is_err());
    }

    for row in ["1.0", "0., 0., 0.", "float('nan'), 1., 0."] {
        let script = format!(
            r#"import struct,sys
print('READY 3', flush=True)
sys.stdin.buffer.read(4)
values = [{row}]
sys.stdout.buffer.write(struct.pack('= %df' % len(values), *values))
"#
        );
        fs::write(&cfg.script, script).unwrap();
        let embedder = Embedder::start(cfg.clone()).unwrap();
        assert!(document(&embedder, "body").is_err(), "{row}");
        fs::write(&cfg.script, GOOD).unwrap();
        assert!(document(&embedder, "body").unwrap()[0] > 0.9);
    }
}

#[test]
fn idle_eviction_keeps_documents_and_checks_reloaded_dimensions() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(&dir);
    fs::write(&cfg.script, GOOD).unwrap();
    let embedder = Embedder::start(cfg.clone()).unwrap();
    let vector = document(&embedder, "body").unwrap();

    embedder.worker().expire();
    embedder.unload_idle();
    fs::write(&cfg.script, "print('READY 2')").unwrap();
    assert_eq!(
        embedder.cache().vector(&document_key("body")).as_deref(),
        Some(&*vector)
    );
    assert!(embedder.query("body").is_err());

    fs::write(&cfg.script, GOOD).unwrap();
    assert_eq!(*embedder.query("body").unwrap(), [0., 1., 0.]);
}

#[test]
fn repeated_queries_skip_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(&dir);
    fs::write(&cfg.script, GOOD).unwrap();
    let embedder = Embedder::start(cfg.clone()).unwrap();
    let first = embedder.query("body").unwrap();

    // Any later inference would have to reload this broken worker.
    embedder.worker().expire();
    embedder.unload_idle();
    fs::write(&cfg.script, "print('READY 2')").unwrap();

    assert_eq!(embedder.query("body").unwrap(), first);
    assert!(embedder.query("other").is_err());
}

#[test]
fn activity_reloads_an_idle_model_in_the_background() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(&dir);
    fs::write(&cfg.script, GOOD).unwrap();
    let embedder = Arc::new(Embedder::start(cfg).unwrap());

    embedder.worker().expire();
    embedder.unload_idle();
    assert!(!embedder.worker().loaded());

    embedder.warm();
    let started = Instant::now();
    while !embedder.worker().loaded() && started.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(embedder.worker().loaded());
}

#[test]
fn malformed_second_vector_discards_the_whole_batch() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(&dir);
    let script = r#"
import struct, sys
print("READY 3", flush=True)
sys.stdin.buffer.read(4)
sys.stdout.buffer.write(struct.pack("=6f", 0., 1., 0., 0., 0., 0.))
"#;
    fs::write(&cfg.script, script).unwrap();

    let embedder = Embedder::start(cfg.clone()).unwrap();
    let group = ["body", "broken"].map(|text| (document_key(text), text));
    let result = embedder.embed_batch(&group);
    assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::InvalidData);
    assert!(!embedder.cache().contains(&group[0].0));

    fs::write(&cfg.script, GOOD).unwrap();
    assert!(document(&embedder, "body").unwrap()[0] > 0.9);
}
