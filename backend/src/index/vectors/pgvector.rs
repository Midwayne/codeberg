use super::remote::{failed, required};
use super::MAX_HITS;
use crate::index::Chunk;
use std::{io, sync::Mutex};

pub(super) struct PgVector {
    client: Box<Mutex<postgres::Client>>,
    table: String,
}

impl PgVector {
    pub(super) fn publish(table: String, rows: &[&Chunk], dims: usize) -> io::Result<Self> {
        let mut db = connect()?;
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

        Ok(Self {
            client: Box::new(Mutex::new(db)),
            table,
        })
    }

    pub(super) fn nearest(&self, vector: &[f32], allowed: &[u64]) -> io::Result<Vec<(u64, f32)>> {
        let Self { client, table } = self;
        let query = serde_json::to_string(vector)?;
        let ids: Vec<_> = allowed.iter().map(|n| *n as i64).collect();

        let sql = format!(
            "SELECT id, 1 - (embedding <=> $1::text::vector) AS score
             FROM {table}
             WHERE id = ANY($2::bigint[])
             ORDER BY score DESC
             LIMIT {MAX_HITS}"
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

fn connect() -> io::Result<postgres::Client> {
    let tls = postgres_native_tls::MakeTlsConnector::new(
        native_tls::TlsConnector::new().map_err(failed)?,
    );

    postgres::Client::connect(&required("CBERG_POSTGRES_URL")?, tls).map_err(failed)
}

pub(super) fn clear(prefix: &str, owned: impl Fn(&str) -> bool) -> io::Result<()> {
    let mut db = connect()?;
    let mut tx = db.transaction().map_err(failed)?;

    let sql = "SELECT tablename::text FROM pg_tables
               WHERE schemaname = current_schema() AND starts_with(tablename::text, $1)";

    for row in tx.query(sql, &[&prefix]).map_err(failed)? {
        let name: String = row.try_get(0).map_err(failed)?;
        if owned(&name) {
            tx.batch_execute(&format!("DROP TABLE IF EXISTS {name}"))
                .map_err(failed)?;
        }
    }

    tx.commit().map_err(failed)
}
