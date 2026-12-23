use crate::index::Chunk;
use std::collections::BTreeSet;
use std::collections::HashMap;

const STOP:&str="a an and are as at be by can do does for from has have how i if in into is it its of on or that the their then this to was what when where which while who why will with find locate retrieve where's whose there them they should must only not no up out than so such these those via per each every any all both after before during";

fn tokens(text: &str, mut emit: impl FnMut(String)) {
    for word in text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
    {
        let bytes = word.as_bytes();
        let mut start = 0;
        for i in 1..bytes.len() {
            let prev = bytes[i - 1];
            let next = bytes[i];
            let split = prev.is_ascii_digit() != next.is_ascii_digit()
                || (next.is_ascii_uppercase()
                    && (prev.is_ascii_lowercase()
                        || bytes.get(i + 1).is_some_and(u8::is_ascii_lowercase)));
            if split {
                if start == 0 {
                    emit(word.to_ascii_lowercase())
                }
                emit(word[start..i].to_ascii_lowercase());
                start = i;
            }
        }
        emit(word[start..].to_ascii_lowercase());
    }
}

fn normalize(values: &mut [f64]) {
    let min = values.iter().copied().fold(f64::INFINITY, f64::min);
    let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    for v in values {
        *v = if min == max {
            0.0
        } else {
            (*v - min) / (max - min)
        }
    }
}

// BM25 statistics are local to the top 64 dense hits. Keep similarity intact
// for min_score and the public response, using the blend only for ordering.
pub(super) fn reorder(hits: &mut Vec<(f32, &Chunk)>, query: &str) {
    hits.truncate(64);
    if hits.len() < 2 {
        return;
    }
    let mut terms = BTreeSet::new();
    tokens(query, |s| {
        if s.len() > 1 && !STOP.split_whitespace().any(|word| word == s) {
            terms.insert(s);
        }
    });
    if terms.is_empty() {
        return;
    }
    let mut documents = Vec::new();
    let mut total = 0;
    let mut frequencies = HashMap::new();
    for (_, chunk) in hits.iter() {
        let mut counts = HashMap::new();
        let mut length = 0;
        tokens(&chunk.body, |s| {
            length += 1;
            if let Some(term) = terms.get(&s) {
                *counts.entry(term).or_insert(0.0) += 1.0;
            }
        });
        for &term in counts.keys() {
            *frequencies.entry(term).or_insert(0.0) += 1.0;
        }
        total += length;
        documents.push((length, counts));
    }
    let n = hits.len() as f64;
    let average = (total as f64 / n).max(1.0);
    let mut bm25 = vec![0.0; hits.len()];
    for term in &terms {
        let Some(&df) = frequencies.get(term) else {
            continue;
        };
        let idf = (1.0 + (n - df + 0.5) / (df + 0.5)).ln();
        for (i, (len, counts)) in documents.iter().enumerate() {
            if let Some(&tf) = counts.get(term) {
                let norm = 1.2 * (0.25 + 0.75 * (*len as f64) / average);
                bm25[i] += idf * tf * 2.2 / (tf + norm);
            }
        }
    }
    let mut dense: Vec<_> = hits.iter().map(|h| h.0 as f64).collect();
    normalize(&mut dense);
    normalize(&mut bm25);
    let mut order: Vec<_> = (0..hits.len())
        .map(|i| (0.7 * dense[i] + 0.3 * bm25[i], hits[i]))
        .collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    *hits = order.into_iter().map(|(_, h)| h).collect();
}
