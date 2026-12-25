use super::{Worker, WorkerConfig};
use std::{fs, time::Duration};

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

#[test]
fn failed_worker_frames_never_publish_bad_vectors() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(&dir);
    for header in ["READY 0", "READY 999999", "not ready"] {
        fs::write(&cfg.script, format!("print('{header}')")).unwrap();
        assert!(Worker::start(cfg.clone()).is_err());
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
        let mut worker = Worker::start(cfg.clone()).unwrap();
        assert!(worker.document("body").is_err(), "{row}");
        fs::write(&cfg.script, GOOD).unwrap();
        assert!(worker.document("body").unwrap()[0] > 0.9);
    }
}

#[test]
fn idle_eviction_keeps_documents_and_checks_reloaded_dimensions() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(&dir);
    fs::write(&cfg.script, GOOD).unwrap();
    let mut worker = Worker::start(cfg.clone()).unwrap();
    let document = worker.document("body").unwrap();

    worker.idle = Duration::from_secs(1);
    worker.last -= Duration::from_secs(2);
    worker.unload_idle();
    fs::write(&cfg.script, "print('READY 2')").unwrap();
    assert_eq!(worker.document("body").unwrap(), document);
    assert!(worker.query("body").is_err());

    fs::write(&cfg.script, GOOD).unwrap();
    assert_eq!(worker.query("body").unwrap(), [0., 1., 0.]);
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

    let mut worker = Worker::start(cfg.clone()).unwrap();
    let group = ["body", "broken"].map(|text| (super::document_key(text), text));
    let result = worker.cache_batch(&group);
    assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::InvalidData);

    fs::write(&cfg.script, GOOD).unwrap();
    assert!(worker.document("body").unwrap()[0] > 0.9);
}
