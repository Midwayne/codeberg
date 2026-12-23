use ort::{session::Session, value::Tensor};
use std::{io, path::Path};
use tokenizers::Tokenizer;

pub(super) struct Model {
    tokenizer: Tokenizer,
    session: Session,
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
            .filter(|n| *n > 0)
            .unwrap_or(2);
        let builder = Session::builder()
            .map_err(invalid)?
            .with_intra_threads(threads)
            .map_err(invalid)?;
        let builder = if cfg!(target_os = "macos")
            && std::env::var("CBERG_EMBED_COREML").as_deref() == Ok("1")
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
        let encodings = texts
            .iter()
            .map(|text| self.tokenizer.encode(*text, true).map_err(invalid))
            .collect::<io::Result<Vec<_>>>()?;
        let lengths: Vec<_> = encodings.iter().map(|e| e.len().min(512)).collect();
        if lengths.contains(&0) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let n = *lengths.iter().max().ok_or(io::ErrorKind::InvalidInput)?;
        let mut tokens = vec![0i64; n * texts.len()];
        let mut mask = vec![0i64; tokens.len()];
        for (i, (encoding, &len)) in encodings.iter().zip(&lengths).enumerate() {
            let ids = encoding.get_ids();
            for j in 0..len {
                tokens[i * n + j] = i64::from(ids[j]);
                mask[i * n + j] = 1;
            }
            tokens[i * n + len - 1] = i64::from(ids[ids.len() - 1]);
        }
        let mut inputs = Vec::new();
        for input in &self.session.inputs {
            let values = match input.name.as_str() {
                "input_ids" => tokens.clone(),
                "attention_mask" => mask.clone(),
                "token_type_ids" => vec![0; tokens.len()],
                _ => return Err(invalid("unrecognized ONNX model input")),
            };
            let tensor = Tensor::from_array(([texts.len(), n], values)).map_err(invalid)?;
            inputs.push((input.name.clone(), tensor));
        }
        let outputs = self.session.run(inputs).map_err(invalid)?;
        let (shape, values) = outputs[0].try_extract_tensor::<f32>().map_err(invalid)?;
        if shape.len() != 3
            || shape[0] != texts.len() as i64
            || shape[1] != n as i64
            || !(1..=16384).contains(&shape[2])
        {
            return Err(invalid("unexpected ONNX hidden state shape"));
        }
        let width = shape[2] as usize;
        let mut result = Vec::with_capacity(texts.len());
        for (example, len) in values.chunks_exact(n * width).zip(lengths) {
            let mut sums = vec![0.0_f64; width];
            for row in example.chunks_exact(width).take(len) {
                for (sum, &v) in sums.iter_mut().zip(row) {
                    *sum += f64::from(v);
                }
            }
            result.push(sums.into_iter().map(|v| (v / len as f64) as f32).collect());
        }
        Ok(result)
    }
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
