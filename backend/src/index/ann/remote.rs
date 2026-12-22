use super::*;
use sha2::{Digest, Sha256};
use std::{env, sync::Mutex, time::Duration};

// Remote indexes use a separate namespace because the legacy daemon assigns
// different numeric chunk IDs. Only embeddings and local IDs leave the host.
pub(super) enum Remote {
    Qdrant(Qdrant),
    Postgres {
        client: Box<Mutex<postgres::Client>>,
        table: String,
    },
}

pub(in crate::index) fn backend() -> &'static str {
    match env::var("CBERG_INDEX_BACKEND").as_deref() {
        Ok("qdrant") => "qdrant",
        Ok("postgres" | "pgvector") => "pgvector",
        Ok("usearch" | "") | Err(_) => "usearch",
        _ => "unsupported",
    }
}

fn required(key: &str) -> io::Result<String> {
    env::var(key)
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::other(format!("missing {key}")))
}

fn failed<T>(_: T) -> io::Error {
    // Avoid including a URL or credentials in the daemon logs.
    io::Error::other("remote vector operation failed")
}

impl Remote {
    pub(super) fn publish(index: &Index, dims: usize, repos: &[Repo]) -> io::Result<Option<Self>> {
        if backend() == "usearch" {
            return Ok(None);
        }
        let mut digest = Sha256::new();
        for r in repos {
            digest.update(r.root.as_os_str().as_encoded_bytes());
            digest.update([0]);
        }
        digest.update(env::var("CBERG_INDEX_PATH").unwrap_or_default());
        let name = format!(
            "codeberg_rust_{:.16}_{dims}",
            format!("{:x}", digest.finalize())
        );
        let rows: Vec<_> = index.files.values().flat_map(|file| &file.chunks).collect();
        let remote = match backend() {
            "qdrant" => {
                let service = Qdrant::new(&name)?;
                service.publish(&rows, dims)?;
                Remote::Qdrant(service)
            }
            "pgvector" => Self::postgres(name, &rows, dims)?,
            _ => return Err(io::Error::other("invalid CBERG_INDEX_BACKEND")),
        };
        Ok(Some(remote))
    }

    fn postgres(table: String, rows: &[&Chunk], dims: usize) -> io::Result<Self> {
        let tls = postgres_native_tls::MakeTlsConnector::new(
            native_tls::TlsConnector::new().map_err(failed)?,
        );
        let mut db =
            postgres::Client::connect(&required("CBERG_POSTGRES_URL")?, tls).map_err(failed)?;
        let mut tx = db.transaction().map_err(failed)?;
        // The identifier consists solely of a fixed prefix, hexadecimal and digits.
        tx.batch_execute(&format!(
            "CREATE EXTENSION IF NOT EXISTS vector;
 CREATE TABLE IF NOT EXISTS {table} (id BIGINT PRIMARY KEY, embedding vector({dims}));
 DELETE FROM {table};"
        ))
        .map_err(failed)?;
        let insert = tx
            .prepare(&format!(
                "INSERT INTO {table} VALUES ($1, $2::text::vector)"
            ))
            .map_err(failed)?;
        for row in rows {
            let values = serde_json::to_string(row.vector.as_ref())?;
            tx.execute(&insert, &[&(row.id as i64), &values])
                .map_err(failed)?;
        }
        tx.commit().map_err(failed)?;
        Ok(Self::Postgres {
            client: Box::new(Mutex::new(db)),
            table,
        })
    }

    pub(super) fn nearest(&self, vector: &[f32], allowed: &[u64]) -> io::Result<Vec<(u64, f32)>> {
        if allowed.is_empty() {
            return Ok(vec![]);
        }
        match self {
            Self::Qdrant(q) => q.nearest(vector, allowed),
            Self::Postgres { client, table } => {
                let query = serde_json::to_string(vector)?;
                let ids: Vec<_> = allowed.iter().map(|n| *n as i64).collect();
                let sql = format!(
                    "SELECT id,1-(embedding <=> $1::text::vector) AS score FROM {table}
 WHERE id=ANY($2::bigint[]) ORDER BY score DESC LIMIT 64"
                );
                let rows = client
                    .lock()
                    .unwrap()
                    .query(&sql, &[&query, &ids])
                    .map_err(failed)?;
                rows.iter()
                    .map(|row| {
                        let id: i64 = row.try_get(0).map_err(failed)?;
                        let score: f64 = row.try_get(1).map_err(failed)?;
                        Ok((id as u64, score as f32))
                    })
                    .collect()
            }
        }
    }
}

pub(super) struct Qdrant {
    agent: ureq::Agent,
    url: String,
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

    fn publish(&self, rows: &[&Chunk], dims: usize) -> io::Result<()> {
        match self.request("GET", "").call() {
            Ok(_) => {}
            Err(ureq::Error::Status(404, _)) => {
                self.request("PUT", "")
                    .send_json(json!({"vectors":{"size":dims,"distance":"Cosine"}}))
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
            let points:Vec<_>=batch.iter().map(|c|json!({"id":c.id,"vector":c.vector.as_ref(),"payload":{"generation":generation}})).collect();
            self.request("PUT", "/points?wait=true")
                .send_json(json!({"points":points}))
                .map_err(failed)?;
        }
        self.request("POST", "/points/delete?wait=true")
            .send_json(json!({
            "filter":{"must_not":[{"key":"generation","match":{"value":generation}}]}
            }))
            .map_err(failed)?;
        Ok(())
    }

    fn nearest(&self, vector: &[f32], allowed: &[u64]) -> io::Result<Vec<(u64, f32)>> {
        let mut results = vec![];
        for ids in allowed.chunks(8192) {
            let data: Value = self
                .request("POST", "/points/search")
                .send_json(json!({
                "vector":vector,"limit":64,"filter":{"must":[{"has_id":ids}]}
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
        results.truncate(64);
        Ok(results)
    }
}
