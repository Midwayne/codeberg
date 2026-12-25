use super::remote::{failed, required};
use super::vector_of;
use crate::embeddings::Cache;
use crate::index::Chunk;
use serde_json::{json, Value};
use std::env;
use std::{io, time::Duration};

// Points per upsert. Only the last request of an upload waits for Qdrant to
// apply it; updates to a collection apply in order, so that covers them all.
const BATCH: usize = 512;

pub(super) struct Qdrant {
    agent: ureq::Agent,
    url: String,
    name: String,
    key: Option<String>,
}

impl Qdrant {
    fn new(name: &str) -> io::Result<Self> {
        let base = required("CBERG_VECTORDB_URL")?;
        let url = format!("{}/collections/{name}", base.trim_end_matches('/'));
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(Duration::from_secs(30))
            .build();

        Ok(Self {
            agent,
            url,
            name: name.to_owned(),
            key: env::var("CBERG_VECTORDB_API_KEY").ok(),
        })
    }

    /// Connect to a collection, creating it when it does not exist yet.
    pub(super) fn open(name: &str, dims: usize) -> io::Result<Self> {
        let service = Self::new(name)?;

        match service.request("GET", "").call() {
            Ok(_) => {}
            Err(ureq::Error::Status(404, _)) => {
                service
                    .request("PUT", "")
                    .send_json(json!({
                        "vectors": { "size": dims, "distance": "Cosine" },
                    }))
                    .map_err(failed)?;
            }
            Err(e) => return Err(failed(e)),
        }

        Ok(service)
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    fn request(&self, method: &str, path: &str) -> ureq::Request {
        let request = self.agent.request(method, &format!("{}{path}", self.url));

        match &self.key {
            Some(key) => request.set("api-key", key),
            None => request,
        }
    }

    fn upsert(&self, rows: &[&Chunk], generation: &str, cache: &Cache) -> io::Result<()> {
        let batches = rows.chunks(BATCH).count();

        for (number, batch) in rows.chunks(BATCH).enumerate() {
            let points = batch
                .iter()
                .map(|chunk| {
                    Ok(json!({
                        "id": chunk.id,
                        "vector": vector_of(cache, chunk)?,
                        "payload": { "generation": generation },
                    }))
                })
                .collect::<io::Result<Vec<_>>>()?;

            let wait = number + 1 == batches;
            self.request("PUT", &format!("/points?wait={wait}"))
                .send_json(json!({ "points": points }))
                .map_err(failed)?;
        }

        Ok(())
    }

    fn delete(&self, selector: Value) -> io::Result<()> {
        self.request("POST", "/points/delete?wait=true")
            .send_json(selector)
            .map_err(failed)?;

        Ok(())
    }

    /// Upload every row under a new generation, then delete older points.
    pub(super) fn replace(&self, rows: &[&Chunk], cache: &Cache) -> io::Result<()> {
        let generation = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(failed)?
            .as_nanos()
            .to_string();

        self.upsert(rows, &generation, cache)?;

        let current = json!({ "key": "generation", "match": { "value": generation } });
        self.delete(json!({ "filter": { "must_not": [current] } }))
    }

    pub(super) fn update(
        &self,
        added: &[&Chunk],
        removed: &[u64],
        cache: &Cache,
    ) -> io::Result<()> {
        for batch in removed.chunks(1024) {
            self.delete(json!({ "points": batch }))?;
        }

        self.upsert(added, "incremental", cache)
    }

    pub(super) fn nearest(
        &self,
        vector: &[f32],
        limit: usize,
        allowed: Option<&[u64]>,
    ) -> io::Result<Vec<(u64, f32)>> {
        let mut results = vec![];
        let groups: Vec<Option<&[u64]>> = match allowed {
            Some(ids) => ids.chunks(8192).map(Some).collect(),
            None => vec![None],
        };

        for ids in groups {
            let mut body = json!({ "vector": vector, "limit": limit });
            if let Some(ids) = ids {
                body["filter"] = json!({ "must": [{ "has_id": ids }] });
            }

            let data: Value = self
                .request("POST", "/points/search")
                .send_json(body)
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
        results.truncate(limit);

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
