use crate::index::Chunk;
use std::collections::{BTreeSet, HashMap};

const STOP: &str =
    "a an and are as at be by can do does for from has have how i if in into is it its of
    on or that the their then this to was what when where which while who why will with
    find locate retrieve where's whose there them they should must only not no up out than
    so such these those via per each every any all both after before during";

/// Lowercase identifier tokens: each whole word, then its camelCase and
/// digit parts. One buffer is reused, so tokenizing allocates nothing.
fn tokens(text: &str, mut emit: impl FnMut(&str)) {
    let mut buffer = String::new();
    let mut lower = |part: &str| {
        buffer.clear();
        buffer.push_str(part);
        buffer.make_ascii_lowercase();
        emit(&buffer);
    };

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
                    lower(word);
                }
                lower(&word[start..i]);
                start = i;
            }
        }
        lower(&word[start..]);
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
        };
    }
}

struct Document<'a> {
    length: usize,
    counts: HashMap<&'a str, f64>,
}

impl<'a> Document<'a> {
    fn from_body(body: &str, terms: &'a BTreeSet<String>) -> Self {
        let mut counts = HashMap::new();
        let mut length = 0;

        tokens(body, |word| {
            length += 1;

            if let Some(term) = terms.get(word) {
                *counts.entry(term.as_str()).or_default() += 1.0;
            }
        });

        Self { length, counts }
    }

    fn score(&self, term: &str, idf: f64, average: f64) -> f64 {
        let Some(&frequency) = self.counts.get(term) else {
            return 0.0;
        };

        let norm = 1.2 * (0.25 + 0.75 * self.length as f64 / average);

        idf * frequency * 2.2 / (frequency + norm)
    }
}

fn bm25(hits: &[(f32, &Chunk)], terms: &BTreeSet<String>) -> Vec<f64> {
    let documents: Vec<_> = hits
        .iter()
        .map(|(_, chunk)| Document::from_body(chunk.body(), terms))
        .collect();

    let mut frequencies = HashMap::new();
    let mut total = 0;

    for document in &documents {
        total += document.length;

        for &term in document.counts.keys() {
            *frequencies.entry(term).or_insert(0.0) += 1.0;
        }
    }

    let count = hits.len() as f64;
    let average = (total as f64 / count).max(1.0);
    let mut scores = vec![0.0; hits.len()];

    for term in terms {
        let Some(&frequency) = frequencies.get(term.as_str()) else {
            continue;
        };

        let idf = (1.0 + (count - frequency + 0.5) / (frequency + 0.5)).ln();

        for (score, document) in scores.iter_mut().zip(&documents) {
            *score += document.score(term, idf, average);
        }
    }

    scores
}

// Blend only for ordering. The API and min_score use the original similarity.
pub(super) fn reorder(hits: &mut Vec<(f32, &Chunk)>, query: &str) {
    hits.truncate(64);
    if hits.len() < 2 {
        return;
    }

    let mut terms = BTreeSet::new();
    tokens(query, |word| {
        if word.len() > 1 && !STOP.split_whitespace().any(|stop| stop == word) {
            terms.insert(word.to_owned());
        }
    });

    if terms.is_empty() {
        return;
    }

    let mut dense: Vec<_> = hits.iter().map(|(score, _)| f64::from(*score)).collect();
    let mut lexical = bm25(hits, &terms);
    normalize(&mut dense);
    normalize(&mut lexical);

    let mut order: Vec<_> = hits
        .iter()
        .enumerate()
        .map(|(i, &hit)| (0.7 * dense[i] + 0.3 * lexical[i], hit))
        .collect();

    order.sort_by(|left, right| right.0.total_cmp(&left.0));
    *hits = order.into_iter().map(|(_, hit)| hit).collect();
}
