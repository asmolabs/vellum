use std::collections::HashSet;

use crate::db::{Database, DbBackend};
use mysql::prelude::Queryable as _;
use rusqlite::params;
use serde::Deserialize;
use vellum_domain::{SyncAction, SyncEvent, VellumError, VellumResult};

#[derive(Deserialize)]
struct BookCreatedEnvelope {
    payload: BookCreatedPayloadRef,
}

#[derive(Deserialize)]
struct BookCreatedPayloadRef {
    book: BookIdRef,
}

#[derive(Deserialize)]
struct BookIdRef {
    id: String,
}

fn sync_action_type(action: &SyncAction) -> &'static str {
    match action {
        SyncAction::BookCreated { .. } => "BOOK_CREATED",
        SyncAction::BookUpdated { .. } => "BOOK_UPDATED",
        SyncAction::BookDeleted { .. } => "BOOK_DELETED",
        SyncAction::ProgressUpdated { .. } => "PROGRESS_UPDATED",
    }
}

#[derive(Clone)]
pub struct SyncRepository {
    db: Database,
}

impl SyncRepository {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn record_event(&self, event: &SyncEvent) -> VellumResult<()> {
        let action_type = sync_action_type(&event.action);
        let payload = serde_json::to_string(&event.action).map_err(VellumError::Json)?;

        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.lock()?;
                conn.execute(
                    "INSERT INTO sync_events (id, client_id, timestamp, action_type, payload, synced_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                    params![
                        event.id,
                        event.client_id,
                        event.timestamp,
                        action_type,
                        payload
                    ],
                )
                .map_err(|e| VellumError::Database(e.to_string()))?;
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                client
                    .execute(
                        "INSERT INTO sync_events (id, client_id, timestamp, action_type, payload, synced_at)
                         VALUES ($1, $2, $3, $4, $5, NULL)",
                        &[
                            &event.id,
                            &event.client_id,
                            &event.timestamp,
                            &action_type,
                            &payload,
                        ],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                conn.exec_drop(
                    "INSERT INTO sync_events (id, client_id, timestamp, action_type, payload, synced_at)
                     VALUES (?, ?, ?, ?, ?, NULL)",
                    (
                        &event.id,
                        &event.client_id,
                        &event.timestamp,
                        action_type,
                        &payload,
                    ),
                )
                .map_err(|e| VellumError::Database(e.to_string()))?;
            }
        }
        Ok(())
    }

    pub fn record_events_batch(&self, events: &[SyncEvent]) -> VellumResult<()> {
        if events.is_empty() {
            return Ok(());
        }

        let mut prepared = Vec::with_capacity(events.len());
        for ev in events {
            let action_type = sync_action_type(&ev.action);
            let payload = serde_json::to_string(&ev.action).map_err(VellumError::Json)?;
            prepared.push((ev, action_type, payload));
        }

        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let mut conn = self.db.lock()?;
                let tx = conn
                    .transaction()
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                {
                    let mut stmt = tx
                        .prepare(
                            "INSERT OR IGNORE INTO sync_events (id, client_id, timestamp, action_type, payload, synced_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                        )
                        .map_err(|e| VellumError::Database(e.to_string()))?;
                    for (ev, action_type, payload) in &prepared {
                        stmt.execute(params![
                            ev.id,
                            ev.client_id,
                            ev.timestamp,
                            action_type,
                            payload
                        ])
                        .map_err(|e| VellumError::Database(e.to_string()))?;
                    }
                }
                tx.commit()
                    .map_err(|e| VellumError::Database(e.to_string()))?;
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                let mut tx = client
                    .transaction()
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                for (ev, action_type, payload) in &prepared {
                    tx.execute(
                        "INSERT INTO sync_events (id, client_id, timestamp, action_type, payload, synced_at)
                         VALUES ($1, $2, $3, $4, $5, NULL)
                         ON CONFLICT (id) DO NOTHING",
                        &[
                            &ev.id,
                            &ev.client_id,
                            &ev.timestamp,
                            action_type,
                            payload,
                        ],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                }
                tx.commit()
                    .map_err(|e| VellumError::Database(e.to_string()))?;
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                let mut tx = conn
                    .start_transaction(mysql::TxOpts::default())
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                for (ev, action_type, payload) in &prepared {
                    tx.exec_drop(
                        "INSERT IGNORE INTO sync_events (id, client_id, timestamp, action_type, payload, synced_at)
                         VALUES (?, ?, ?, ?, ?, NULL)",
                        (
                            &ev.id,
                            &ev.client_id,
                            &ev.timestamp,
                            *action_type,
                            payload,
                        ),
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                }
                tx.commit()
                    .map_err(|e| VellumError::Database(e.to_string()))?;
            }
        }
        Ok(())
    }

    pub fn get_created_book_ids(&self) -> VellumResult<HashSet<String>> {
        let payloads: Vec<String> = match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.read()?;
                let mut stmt = conn
                    .prepare("SELECT payload FROM sync_events WHERE action_type = 'BOOK_CREATED'")
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                let rows = stmt
                    .query_map([], |row| row.get::<_, String>(0))
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                let mut out = Vec::new();
                for r in rows {
                    out.push(r.map_err(|e| VellumError::Database(e.to_string()))?);
                }
                out
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                let rows = client
                    .query(
                        "SELECT payload FROM sync_events WHERE action_type = 'BOOK_CREATED'",
                        &[],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                rows.into_iter().map(|r| r.get(0)).collect()
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                conn.query("SELECT payload FROM sync_events WHERE action_type = 'BOOK_CREATED'")
                    .map_err(|e| VellumError::Database(e.to_string()))?
            }
        };

        let mut ids = HashSet::with_capacity(payloads.len());
        for payload in payloads {
            if let Ok(parsed) = serde_json::from_str::<BookCreatedEnvelope>(&payload) {
                ids.insert(parsed.payload.book.id);
            }
        }
        Ok(ids)
    }

    pub fn get_unsynced_events(&self) -> VellumResult<Vec<SyncEvent>> {
        let raw_rows: Vec<(String, String, String, String)> = match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.read()?;
                let mut stmt = conn
                    .prepare(
                        "SELECT id, client_id, timestamp, payload
                         FROM sync_events
                         WHERE synced_at IS NULL
                         ORDER BY timestamp ASC",
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                let rows = stmt
                    .query_map([], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                    })
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                let mut out = Vec::new();
                for r in rows {
                    out.push(r.map_err(|e| VellumError::Database(e.to_string()))?);
                }
                out
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                let rows = client
                    .query(
                        "SELECT id, client_id, timestamp, payload
                         FROM sync_events
                         WHERE synced_at IS NULL
                         ORDER BY timestamp ASC",
                        &[],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                rows.into_iter()
                    .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3)))
                    .collect()
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                conn.query(
                    "SELECT id, client_id, timestamp, payload
                     FROM sync_events
                     WHERE synced_at IS NULL
                     ORDER BY timestamp ASC",
                )
                .map_err(|e| VellumError::Database(e.to_string()))?
            }
        };

        let mut events = Vec::with_capacity(raw_rows.len());
        for (id, client_id, timestamp, payload_str) in raw_rows {
            let action: SyncAction =
                serde_json::from_str(&payload_str).map_err(VellumError::Json)?;
            events.push(SyncEvent {
                id,
                client_id,
                timestamp,
                action,
            });
        }
        Ok(events)
    }

    pub fn count_unsynced_events(&self) -> VellumResult<usize> {
        let count: i64 = match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.read()?;
                conn.query_row(
                    "SELECT COUNT(*) FROM sync_events WHERE synced_at IS NULL",
                    [],
                    |row| row.get(0),
                )
                .map_err(|e| VellumError::Database(e.to_string()))?
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                client
                    .query_one(
                        "SELECT COUNT(*) FROM sync_events WHERE synced_at IS NULL",
                        &[],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?
                    .get(0)
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                conn.query_first("SELECT COUNT(*) FROM sync_events WHERE synced_at IS NULL")
                    .map_err(|e| VellumError::Database(e.to_string()))?
                    .unwrap_or(0)
            }
        };
        Ok(count.max(0) as usize)
    }

    pub fn mark_events_synced(&self, ids: &[String], synced_at: &str) -> VellumResult<()> {
        if ids.is_empty() {
            return Ok(());
        }
        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.lock()?;
                let mut stmt = conn
                    .prepare("UPDATE sync_events SET synced_at = ?1 WHERE id = ?2")
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                for id in ids {
                    stmt.execute(params![synced_at, id])
                        .map_err(|e| VellumError::Database(e.to_string()))?;
                }
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                let mut tx = client
                    .transaction()
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                for id in ids {
                    tx.execute(
                        "UPDATE sync_events SET synced_at = $1 WHERE id = $2",
                        &[&synced_at, &id],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                }
                tx.commit()
                    .map_err(|e| VellumError::Database(e.to_string()))?;
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                for id in ids {
                    conn.exec_drop(
                        "UPDATE sync_events SET synced_at = ? WHERE id = ?",
                        (synced_at, id),
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                }
            }
        }
        Ok(())
    }

    pub fn is_delta_applied(&self, filename: &str) -> VellumResult<bool> {
        let count: i64 = match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.read()?;
                conn.query_row(
                    "SELECT COUNT(*) FROM applied_deltas WHERE filename = ?1",
                    params![filename],
                    |row| row.get(0),
                )
                .map_err(|e| VellumError::Database(e.to_string()))?
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                client
                    .query_one(
                        "SELECT COUNT(*) FROM applied_deltas WHERE filename = $1",
                        &[&filename],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?
                    .get(0)
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                conn.exec_first(
                    "SELECT COUNT(*) FROM applied_deltas WHERE filename = ?",
                    (filename,),
                )
                .map_err(|e| VellumError::Database(e.to_string()))?
                .unwrap_or(0)
            }
        };
        Ok(count > 0)
    }

    pub fn mark_delta_applied(&self, filename: &str, client_id: &str) -> VellumResult<()> {
        let now = chrono::Utc::now().to_rfc3339();
        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.lock()?;
                conn.execute(
                    "INSERT OR IGNORE INTO applied_deltas (filename, client_id, applied_at)
                     VALUES (?1, ?2, ?3)",
                    params![filename, client_id, now],
                )
                .map_err(|e| VellumError::Database(e.to_string()))?;
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                client
                    .execute(
                        "INSERT INTO applied_deltas (filename, client_id, applied_at)
                         VALUES ($1, $2, $3)
                         ON CONFLICT (filename) DO NOTHING",
                        &[&filename, &client_id, &now],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                conn.exec_drop(
                    "INSERT IGNORE INTO applied_deltas (filename, client_id, applied_at)
                     VALUES (?, ?, ?)",
                    (filename, client_id, &now),
                )
                .map_err(|e| VellumError::Database(e.to_string()))?;
            }
        }
        Ok(())
    }

    pub fn get_applied_deltas(&self) -> VellumResult<Vec<String>> {
        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.read()?;
                let mut stmt = conn
                    .prepare("SELECT filename FROM applied_deltas")
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                let rows = stmt
                    .query_map([], |row| row.get(0))
                    .map_err(|e| VellumError::Database(e.to_string()))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                Ok(rows)
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                let rows = client
                    .query("SELECT filename FROM applied_deltas", &[])
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                Ok(rows.into_iter().map(|r| r.get(0)).collect())
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                conn.query("SELECT filename FROM applied_deltas")
                    .map_err(|e| VellumError::Database(e.to_string()))
            }
        }
    }
}

impl vellum_domain::SyncStore for SyncRepository {
    fn record_event(&self, event: &SyncEvent) -> VellumResult<()> {
        SyncRepository::record_event(self, event)
    }
    fn record_events_batch(&self, events: &[SyncEvent]) -> VellumResult<()> {
        SyncRepository::record_events_batch(self, events)
    }
    fn get_created_book_ids(&self) -> VellumResult<HashSet<String>> {
        SyncRepository::get_created_book_ids(self)
    }
    fn get_unsynced_events(&self) -> VellumResult<Vec<SyncEvent>> {
        SyncRepository::get_unsynced_events(self)
    }
    fn count_unsynced_events(&self) -> VellumResult<usize> {
        SyncRepository::count_unsynced_events(self)
    }
    fn mark_events_synced(&self, ids: &[String], synced_at: &str) -> VellumResult<()> {
        SyncRepository::mark_events_synced(self, ids, synced_at)
    }
    fn is_delta_applied(&self, filename: &str) -> VellumResult<bool> {
        SyncRepository::is_delta_applied(self, filename)
    }
    fn mark_delta_applied(&self, filename: &str, client_id: &str) -> VellumResult<()> {
        SyncRepository::mark_delta_applied(self, filename, client_id)
    }
    fn get_applied_deltas(&self) -> VellumResult<Vec<String>> {
        SyncRepository::get_applied_deltas(self)
    }
}
