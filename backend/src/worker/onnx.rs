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
        let session = Session::builder()
            .map_err(invalid)?
            .with_intra_threads(threads)
            .map_err(invalid)?
            .commit_from_file(path)
            .map_err(invalid)?;
        Ok(Self { tokenizer, session })
    }

    pub fn embed(&mut self, text: &str) -> io::Result<Vec<f32>> {
        let encoding = self.tokenizer.encode(text, true).map_err(invalid)?;
        let ids = encoding.get_ids();
        if ids.is_empty() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let n = ids.len().min(512);
        let mut tokens: Vec<i64> = ids[..n].iter().copied().map(i64::from).collect();
        // Preserve the final separator when truncating long input.
        tokens[n - 1] = i64::from(ids[ids.len() - 1]);
        let mut inputs = Vec::new();
        for input in &self.session.inputs {
            let values = match input.name.as_str() {
                "input_ids" => tokens.clone(),
                "attention_mask" => vec![1; n],
                "token_type_ids" => vec![0; n],
                _ => return Err(invalid("unrecognized ONNX model input")),
            };
            let tensor = Tensor::from_array(([1usize, n], values)).map_err(invalid)?;
            inputs.push((input.name.clone(), tensor));
        }
        let outputs = self.session.run(inputs).map_err(invalid)?;
        let (shape, values) = outputs[0].try_extract_tensor::<f32>().map_err(invalid)?;
        if shape.len() != 3
            || shape[0] != 1
            || shape[1] != n as i64
            || !(1..=16384).contains(&shape[2])
        {
            return Err(invalid("unexpected ONNX hidden state shape"));
        }
        let mut sums = vec![0.0_f64; shape[2] as usize];
        for row in values.chunks_exact(sums.len()) {
            for (sum, &value) in sums.iter_mut().zip(row) {
                *sum += f64::from(value)
            }
        }
        Ok(sums.into_iter().map(|v| (v / n as f64) as f32).collect())
    }
}
