use super::remote::{failed, required};
use super::vector_of;
use crate::embeddings::Cache;
use crate::index::Chunk;
use crate::sync::lock;
use std::{io, sync::Mutex};

// Rows per bulk insert.
const BATCH: usize = 1000;

pub(super) struct PgVector {
    client: Box<Mutex<postgres::Client>>,
    table: String,
}

// The table name is a fixed prefix plus hexadecimal and digits, never user input.
impl PgVector {
    pub(super) fn open(table: String, dims: usize) -> io::Result<Self> {
        let mut db = connect()?;

        db.batch_execute(&format!(
            "CREATE EXTENSION IF NOT EXISTS vector;
             CREATE TABLE IF NOT EXISTS {table} (id BIGINT PRIMARY KEY, embedding vector({dims}));"
        ))
        .map_err(failed)?;

        // Without HNSW every search scans the table. Older pgvector lacks it.
        let index = format!(
            "CREATE INDEX IF NOT EXISTS {table}_embedding_hnsw
             ON {table} USING hnsw (embedding vector_cosine_ops)"
        );
        if db.batch_execute(&index).is_err() {
            eprintln!("pgvector: HNSW index unavailable; searches scan {table}");
        }

        // Filtered queries need a wider candidate list than the default 40.
        let _ = db.batch_execute("SET hnsw.ef_search = 256");

        Ok(Self {
            client: Box::new(Mutex::new(db)),
            table,
        })
    }

    pub(super) fn name(&self) -> &str {
        &self.table
    }

    fn write(&self, added: &[&Chunk], removed: Option<&[u64]>, cache: &Cache) -> io::Result<()> {
        let table = &self.table;
        let mut db = lock(&self.client);
        let mut tx = db.transaction().map_err(failed)?;

        match removed {
            None => tx.batch_execute(&format!("DELETE FROM {table}")),
            Some(ids) => {
                let ids: Vec<_> = ids.iter().map(|&id| id as i64).collect();
                tx.execute(&format!("DELETE FROM {table} WHERE id = ANY($1)"), &[&ids])
                    .map(drop)
            }
        }
        .map_err(failed)?;

        // One statement per batch instead of one round trip per row.
        let insert = tx
            .prepare(&format!(
                "INSERT INTO {table}
                 SELECT id, embedding::vector FROM unnest($1::bigint[], $2::text[]) AS t(id, embedding)
                 ON CONFLICT (id) DO UPDATE SET embedding = EXCLUDED.embedding"
            ))
            .map_err(failed)?;

        for batch in added.chunks(BATCH) {
            let ids: Vec<_> = batch.iter().map(|row| row.id as i64).collect();
            let vectors = batch
                .iter()
                .map(|row| Ok(serde_json::to_string(&vector_of(cache, row)?)?))
                .collect::<io::Result<Vec<_>>>()?;

            tx.execute(&insert, &[&ids, &vectors]).map_err(failed)?;
        }

        tx.commit().map_err(failed)
    }

    pub(super) fn replace(&self, rows: &[&Chunk], cache: &Cache) -> io::Result<()> {
        self.write(rows, None, cache)
    }

    pub(super) fn update(
        &self,
        added: &[&Chunk],
        removed: &[u64],
        cache: &Cache,
    ) -> io::Result<()> {
        self.write(added, Some(removed), cache)
    }

    /// Order by the distance expression itself so the planner can use HNSW.
    pub(super) fn nearest(
        &self,
        vector: &[f32],
        limit: usize,
        allowed: Option<&[u64]>,
    ) -> io::Result<Vec<(u64, f32)>> {
        let table = &self.table;
        let query = serde_json::to_string(vector)?;
        let filter = if allowed.is_some() {
            "WHERE id = ANY($2::bigint[])"
        } else {
            ""
        };

        let sql = format!(
            "SELECT id, 1 - (embedding <=> $1::text::vector) AS score
             FROM {table} {filter}
             ORDER BY embedding <=> $1::text::vector
             LIMIT {limit}"
        );

        let mut db = lock(&self.client);
        let rows = match allowed {
            Some(ids) => {
                let ids: Vec<_> = ids.iter().map(|&n| n as i64).collect();
                db.query(&sql, &[&query, &ids])
            }
            None => db.query(&sql, &[&query]),
        }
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

fn connect() -> io::Result<postgres::Client> {
    let tls = postgres_native_tls::MakeTlsConnector::new(
        native_tls::TlsConnector::new().map_err(failed)?,
    );

    postgres::Client::connect(&required("CBERG_POSTGRES_URL")?, tls).map_err(failed)
}

pub(super) fn clear(owned: impl Fn(&str) -> bool) -> io::Result<()> {
    let mut db = connect()?;
    let mut tx = db.transaction().map_err(failed)?;

    let sql = "SELECT tablename::text FROM pg_tables
               WHERE schemaname = current_schema() AND starts_with(tablename::text, 'codeberg_')";

    for row in tx.query(sql, &[]).map_err(failed)? {
        let name: String = row.try_get(0).map_err(failed)?;
        if owned(&name) {
            tx.batch_execute(&format!("DROP TABLE IF EXISTS {name}"))
                .map_err(failed)?;
        }
    }

    tx.commit().map_err(failed)
}
