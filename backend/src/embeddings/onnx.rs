use ort::{session::Session, value::Tensor};
use std::{io, path::Path};
use tokenizers::Tokenizer;

pub(super) struct Model {
    tokenizer: Tokenizer,
    session: Session,
}

const MAX_TOKENS: usize = 512;

// Generous for code and prose: a 3,072-byte prefix gave the same first 511
// tokens as the whole text for 300 source files with the Qwen3 tokenizer.
const BYTES_PER_TOKEN: usize = 6;

/// The first `bytes` of `text`, cut on a character boundary.
fn prefix(text: &str, bytes: usize) -> &str {
    &text[..text.floor_char_boundary(bytes.min(text.len()))]
}

struct EncodedBatch {
    tokens: Vec<i64>,
    mask: Vec<i64>,
    lengths: Vec<usize>,
    sequence_len: usize,
}

/// Load the runtime library once. A missing library panics inside `ort`.
pub(super) fn runtime_loads() -> bool {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));

    let loaded =
        std::panic::catch_unwind(|| ort::init().commit()).is_ok_and(|result| result.is_ok());

    std::panic::set_hook(hook);
    loaded
}

/// Exported models name their inputs inconsistently (`input_ids`, `input_ids:0`,
/// `attention_mask`, `mask`); classify them by substring like the C adapter.
enum InputKind {
    Ids,
    Mask,
    Types,
}

impl InputKind {
    fn of(name: &str) -> Self {
        let name = name.to_ascii_lowercase();

        if name.contains("token_type") {
            Self::Types
        } else if name.contains("attention") || name.contains("mask") {
            Self::Mask
        } else {
            Self::Ids
        }
    }
}

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

impl Model {
    pub fn load(path: &str) -> io::Result<Self> {
        let tokenizer = Tokenizer::from_file(Path::new(path).with_file_name("tokenizer.json"))
            .map_err(invalid)?;

        let threads = std::env::var("CBERG_EMBED_THREADS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|sequence_len| *sequence_len > 0)
            .unwrap_or(2);

        let builder = Session::builder()
            .map_err(invalid)?
            .with_intra_threads(threads)
            .map_err(invalid)?;
        let builder = if cfg!(target_os = "macos") && crate::settings::enabled("CBERG_EMBED_COREML")
        {
            builder
                .with_execution_providers([
                    ort::execution_providers::CoreMLExecutionProvider::default().build(),
                ])
                .map_err(invalid)?
        } else {
            builder
        };

        let session = builder.commit_from_file(path).map_err(invalid)?;
        Ok(Self { tokenizer, session })
    }

    pub fn batch(&mut self, texts: &[&str]) -> io::Result<Vec<Vec<f32>>> {
        let EncodedBatch {
            tokens,
            mask,
            lengths,
            sequence_len,
        } = self.encode(texts)?;

        let mut inputs = Vec::new();
        for input in &self.session.inputs {
            let values = match InputKind::of(&input.name) {
                InputKind::Ids => tokens.clone(),
                InputKind::Mask => mask.clone(),
                InputKind::Types => vec![0; tokens.len()],
            };
            let tensor =
                Tensor::from_array(([texts.len(), sequence_len], values)).map_err(invalid)?;
            inputs.push((input.name.clone(), tensor));
        }

        let outputs = self.session.run(inputs).map_err(invalid)?;
        let (shape, values) = outputs[0].try_extract_tensor::<f32>().map_err(invalid)?;

        if shape.len() != 3
            || shape[0] != texts.len() as i64
            || shape[1] != sequence_len as i64
            || !(1..=16384).contains(&shape[2])
        {
            return Err(invalid("unexpected ONNX hidden state shape"));
        }

        Ok(mean_pool(values, lengths, sequence_len, shape[2] as usize))
    }

    fn encode(&self, texts: &[&str]) -> io::Result<EncodedBatch> {
        // Only the first MAX_TOKENS tokens are used, so tokenize only a prefix
        // long enough to produce them.
        let prefixes: Vec<_> = texts
            .iter()
            .map(|text| prefix(text, MAX_TOKENS * BYTES_PER_TOKEN))
            .collect();
        let encodings = self
            .tokenizer
            .encode_batch(prefixes, true)
            .map_err(invalid)?;

        let lengths: Vec<_> = encodings.iter().map(|e| e.len().min(MAX_TOKENS)).collect();
        if lengths.contains(&0) {
            return Err(io::ErrorKind::InvalidData.into());
        }

        let sequence_len = *lengths.iter().max().ok_or(io::ErrorKind::InvalidInput)?;
        let mut tokens = vec![0i64; sequence_len * texts.len()];
        let mut mask = vec![0i64; tokens.len()];

        for (i, (encoding, &len)) in encodings.iter().zip(&lengths).enumerate() {
            let ids = encoding.get_ids();
            for j in 0..len {
                tokens[i * sequence_len + j] = i64::from(ids[j]);
                mask[i * sequence_len + j] = 1;
            }

            // Truncation must preserve the final separator token.
            tokens[i * sequence_len + len - 1] = i64::from(ids[ids.len() - 1]);
        }

        Ok(EncodedBatch {
            tokens,
            mask,
            lengths,
            sequence_len,
        })
    }
}

fn mean_pool(
    values: &[f32],
    lengths: Vec<usize>,
    sequence_len: usize,
    width: usize,
) -> Vec<Vec<f32>> {
    let mut result = Vec::with_capacity(lengths.len());

    for (example, len) in values.chunks_exact(sequence_len * width).zip(lengths) {
        let mut sums = vec![0.0_f64; width];
        for row in example.chunks_exact(width).take(len) {
            for (sum, &v) in sums.iter_mut().zip(row) {
                *sum += f64::from(v);
            }
        }

        result.push(sums.into_iter().map(|v| (v / len as f64) as f32).collect());
    }

    result
}

// Production allows CPU fallback. Validate the packaged provider separately so
// fallback cannot hide missing CoreML support in an Apple release.
#[cfg(test)]
#[test]
#[ignore = "requires the macOS ONNX Runtime shared library"]
fn coreml_registration() {
    Session::builder()
        .unwrap()
        .with_execution_providers(
            [ort::execution_providers::CoreMLExecutionProvider::default()
                .build()
                .error_on_failure()],
        )
        .expect("packaged ONNX Runtime must register CoreML");
}
