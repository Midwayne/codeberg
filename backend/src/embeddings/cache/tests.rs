use super::*;

fn open(base: &Path) -> Cache {
    Cache::open(Some(base.to_owned()), "model", 2)
}

#[test]
fn damaged_records_cost_only_their_own_vector() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("index");
    std::fs::write(&base, b"legacy").unwrap();

    let mut cache = open(&base);
    cache.insert([1; 32], &[0., 1.]);
    cache.insert([2; 32], &[1., 0.]);
    cache.save([[1; 32], [2; 32]].iter()).unwrap();

    let path = cache.path.clone().unwrap();
    drop(cache);

    let mut bytes = std::fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&path, &bytes).unwrap();

    // Records are written in no particular order; exactly one survives.
    let recovered = open(&base);
    let (kept, value) = if recovered.contains(&[1; 32]) {
        ([1; 32], vec![0., 1.])
    } else {
        ([2; 32], vec![1., 0.])
    };
    assert_eq!(recovered.entries.len(), 1);
    assert_eq!(recovered.vector(&kept), Some(value.clone()));
    drop(recovered);

    // A partial record is ignored, and the legacy index is never touched.
    std::fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
    assert_eq!(open(&base).vector(&kept), Some(value));
    assert_eq!(std::fs::read(base).unwrap(), b"legacy");
}

#[test]
fn appended_vectors_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("index");

    let mut cache = open(&base);
    cache.insert([1; 32], &[0.5, 0.25]);
    cache.save([[1; 32]].iter()).unwrap();
    cache.insert([2; 32], &[0.25, 0.5]);
    cache.save([[1; 32], [2; 32]].iter()).unwrap();

    let reopened = open(&base);
    assert_eq!(reopened.vector(&[1; 32]), Some(vec![0.5, 0.25]));
    assert_eq!(reopened.vector(&[2; 32]), Some(vec![0.25, 0.5]));
}

#[test]
fn unused_vectors_are_kept_until_the_cap_then_least_recent_first() {
    let mut cache = Cache::open(None, "model", 1);
    let key = |n: usize| {
        let mut key = [0; 32];
        key[..8].copy_from_slice(&n.to_le_bytes());
        key
    };

    // A branch whose bodies all change keeps the previous branch's vectors.
    let old: Vec<_> = (0..MIN_SPARE).map(key).collect();
    for k in &old {
        cache.insert(*k, &[1.]);
    }
    cache.save(old.iter()).unwrap();

    let new: Vec<_> = (MIN_SPARE..MIN_SPARE + 10).map(key).collect();
    for k in &new {
        cache.insert(*k, &[1.]);
    }
    cache.save(new.iter()).unwrap();
    assert!(old.iter().all(|k| cache.contains(k)));

    // Past the cap, the vectors unused for longest go first.
    let newest: Vec<_> = (2 * MIN_SPARE..2 * MIN_SPARE + 20).map(key).collect();
    for k in &newest {
        cache.insert(*k, &[1.]);
    }
    cache.save(newest.iter()).unwrap();

    assert!(new.iter().all(|k| cache.contains(k)));
    assert_eq!(old.iter().filter(|k| !cache.contains(k)).count(), 10);
}

#[test]
fn a_previous_format_cache_is_imported_once() {
    use sha2::{Digest, Sha256};

    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("index");
    let legacy = with_suffix(&base, ".rust-v1");

    let mut bytes: Vec<u8> = Sha256::digest("codeberg-1\0model\x002").to_vec();
    let mut record = vec![7u8; 32];
    for value in [0.5f32, 0.25] {
        record.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&record);
    bytes.extend_from_slice(&Sha256::digest(&record));
    std::fs::write(&legacy, bytes).unwrap();

    let mut cache = open(&base);
    assert_eq!(cache.vector(&[7; 32]), Some(vec![0.5, 0.25]));
    cache.save([[7; 32]].iter()).unwrap();

    assert!(!legacy.exists());
    assert_eq!(open(&base).vector(&[7; 32]), Some(vec![0.5, 0.25]));
}

#[test]
fn another_models_file_is_replaced_rather_than_appended_to() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("index");

    let mut first = open(&base);
    first.insert([1; 32], &[0.5, 0.25]);
    first.save([[1; 32]].iter()).unwrap();
    drop(first);

    let mut other = Cache::open(Some(base.clone()), "other", 2);
    other.insert([2; 32], &[0.25, 0.5]);
    other.save([[2; 32]].iter()).unwrap();

    let reopened = Cache::open(Some(base), "other", 2);
    assert_eq!(reopened.vector(&[2; 32]), Some(vec![0.25, 0.5]));
}
