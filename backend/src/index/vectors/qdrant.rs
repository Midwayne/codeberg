use super::remote::{failed, required};
use super::MAX_HITS;
use crate::index::Chunk;
use serde_json::{json, Value};
use std::env;
use std::{io, time::Duration};

pub(super) struct Qdrant {
    agent: ureq::Agent,
    url: String,
    key: Option<String>,
}

impl Qdrant {
    pub(super) fn new(name: &str) -> io::Result<Self> {
        let base = required("CBERG_VECTORDB_URL")?;
        let url = format!("{}/collections/{name}", base.trim_end_matches('/'));
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(Duration::from_secs(30))
            .build();

        Ok(Self {
            agent,
            url,
            key: env::var("CBERG_VECTORDB_API_KEY").ok(),
        })
    }

    fn request(&self, method: &str, path: &str) -> ureq::Request {
        let request = self.agent.request(method, &format!("{}{path}", self.url));

        if let Some(key) = &self.key {
            request.set("api-key", key)
        } else {
            request
        }
    }

    pub(super) fn publish(&self, rows: &[&Chunk], dims: usize) -> io::Result<()> {
        match self.request("GET", "").call() {
            Ok(_) => {}
            Err(ureq::Error::Status(404, _)) => {
                self.request("PUT", "")
                    .send_json(json!({
                        "vectors": { "size": dims, "distance": "Cosine" },
                    }))
                    .map_err(failed)?;
            }
            Err(e) => return Err(failed(e)),
        }

        let generation = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(failed)?
            .as_nanos()
            .to_string();

        for batch in rows.chunks(64) {
            let points: Vec<_> = batch
                .iter()
                .map(|chunk| {
                    json!({
                        "id": chunk.id,
                        "vector": chunk.vector.as_ref(),
                        "payload": { "generation": generation },
                    })
                })
                .collect();

            self.request("PUT", "/points?wait=true")
                .send_json(json!({ "points": points }))
                .map_err(failed)?;
        }

        let current = json!({ "key": "generation", "match": { "value": generation } });

        self.request("POST", "/points/delete?wait=true")
            .send_json(json!({ "filter": { "must_not": [current] } }))
            .map_err(failed)?;

        Ok(())
    }

    pub(super) fn nearest(&self, vector: &[f32], allowed: &[u64]) -> io::Result<Vec<(u64, f32)>> {
        let mut results = vec![];

        for ids in allowed.chunks(8192) {
            let data: Value = self
                .request("POST", "/points/search")
                .send_json(json!({
                    "vector": vector,
                    "limit": MAX_HITS,
                    "filter": { "must": [{ "has_id": ids }] },
                }))
                .map_err(failed)?
                .into_json()
                .map_err(failed)?;

            for hit in data["result"]
                .as_array()
                .ok_or(io::ErrorKind::InvalidData)?
            {
                let id = hit["id"].as_u64().ok_or(io::ErrorKind::InvalidData)?;
                let score = hit["score"].as_f64().ok_or(io::ErrorKind::InvalidData)?;
                results.push((id, score as f32));
            }
        }

        results.sort_by(|a, b| b.1.total_cmp(&a.1));
        results.truncate(MAX_HITS);

        Ok(results)
    }
}

pub(super) fn clear(owned: impl Fn(&str) -> bool) -> io::Result<()> {
    let mut list = Qdrant::new("")?;
    list.url.pop();

    let response: Value = list
        .request("GET", "")
        .call()
        .map_err(failed)?
        .into_json()
        .map_err(failed)?;

    let collections = response["result"]["collections"]
        .as_array()
        .ok_or_else(|| failed(()))?;

    for name in collections
        .iter()
        .filter_map(|item| item["name"].as_str())
        .filter(|s| owned(s))
    {
        Qdrant::new(name)?
            .request("DELETE", "")
            .call()
            .map_err(failed)?;
    }

    Ok(())
}
