use crate::db::{Database, DbBackend};
use mysql::prelude::Queryable as _;
use rusqlite::{params, OptionalExtension};
use vellum_domain::{Param, VellumError, VellumResult};

#[derive(Clone)]
pub struct ParamRepository {
    db: Database,
}

impl ParamRepository {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn find_by_plugin_id_and_key(
        &self,
        plugin_id: &str,
        key: &str,
    ) -> VellumResult<Option<Param>> {
        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.read()?;
                conn.query_row(
                    "SELECT id, plugin_id, key, value, COALESCE(updated_at, '')
                     FROM params WHERE plugin_id = ?1 AND key = ?2",
                    params![plugin_id, key],
                    |row| {
                        Ok(Param {
                            id: row.get(0)?,
                            plugin_id: row.get(1)?,
                            key: row.get(2)?,
                            value: row.get(3)?,
                            updated_at: row.get(4)?,
                        })
                    },
                )
                .optional()
                .map_err(|e| VellumError::Database(e.to_string()))
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                let row = client
                    .query_opt(
                        "SELECT id, plugin_id, key, value, COALESCE(updated_at, '')
                         FROM params WHERE plugin_id = $1 AND key = $2",
                        &[&plugin_id, &key],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                Ok(row.map(|r| Param {
                    id: r.get(0),
                    plugin_id: r.get(1),
                    key: r.get(2),
                    value: r.get(3),
                    updated_at: r.get(4),
                }))
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                let row: Option<(String, String, String, String, String)> = conn
                    .exec_first(
                        "SELECT id, plugin_id, `key`, `value`, COALESCE(updated_at, '')
                         FROM params WHERE plugin_id = ? AND `key` = ?",
                        (plugin_id, key),
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                Ok(row.map(|(id, plugin_id, key, value, updated_at)| Param {
                    id,
                    plugin_id,
                    key,
                    value,
                    updated_at,
                }))
            }
        }
    }

    pub fn save(&self, param: &Param) -> VellumResult<Param> {
        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.lock()?;
                conn.execute(
                    "INSERT INTO params (id, plugin_id, key, value, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(id) DO UPDATE SET
                        plugin_id = excluded.plugin_id,
                        key = excluded.key,
                        value = excluded.value,
                        updated_at = excluded.updated_at",
                    params![
                        param.id,
                        param.plugin_id,
                        param.key,
                        param.value,
                        param.updated_at
                    ],
                )
                .map_err(|e| VellumError::Database(e.to_string()))?;
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                client
                    .execute(
                        "INSERT INTO params (id, plugin_id, key, value, updated_at)
                         VALUES ($1, $2, $3, $4, $5)
                         ON CONFLICT(id) DO UPDATE SET
                            plugin_id = EXCLUDED.plugin_id,
                            key = EXCLUDED.key,
                            value = EXCLUDED.value,
                            updated_at = EXCLUDED.updated_at",
                        &[
                            &param.id,
                            &param.plugin_id,
                            &param.key,
                            &param.value,
                            &param.updated_at,
                        ],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                conn.exec_drop(
                    "INSERT INTO params (id, plugin_id, `key`, `value`, updated_at)
                     VALUES (?, ?, ?, ?, ?)
                     ON DUPLICATE KEY UPDATE
                        plugin_id = VALUES(plugin_id),
                        `key` = VALUES(`key`),
                        `value` = VALUES(`value`),
                        updated_at = VALUES(updated_at)",
                    (
                        &param.id,
                        &param.plugin_id,
                        &param.key,
                        &param.value,
                        &param.updated_at,
                    ),
                )
                .map_err(|e| VellumError::Database(e.to_string()))?;
            }
        }
        Ok(param.clone())
    }

    pub fn get_value(&self, key: &str) -> VellumResult<Option<String>> {
        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.read()?;
                conn.query_row(
                    "SELECT value FROM params WHERE key = ?1 ORDER BY rowid DESC LIMIT 1",
                    params![key],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| VellumError::Database(e.to_string()))
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                let row = client
                    .query_opt(
                        "SELECT value FROM params WHERE key = $1 ORDER BY updated_at DESC NULLS LAST LIMIT 1",
                        &[&key],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                Ok(row.map(|r| r.get(0)))
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                conn.exec_first(
                    "SELECT `value` FROM params WHERE `key` = ? ORDER BY updated_at DESC LIMIT 1",
                    (key,),
                )
                .map_err(|e| VellumError::Database(e.to_string()))
            }
        }
    }

    pub fn set_value(&self, key: &str, value: &str) -> VellumResult<()> {
        let now = chrono::Utc::now().to_rfc3339();
        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.lock()?;
                let existing: Option<String> = conn
                    .query_row(
                        "SELECT id FROM params WHERE key = ?1 ORDER BY rowid DESC LIMIT 1",
                        params![key],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|e| VellumError::Database(e.to_string()))?;

                if let Some(id) = existing {
                    conn.execute(
                        "UPDATE params SET value = ?1, updated_at = ?2 WHERE id = ?3",
                        params![value, now, id],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                } else {
                    let id = uuid::Uuid::new_v4().to_string();
                    conn.execute(
                        "INSERT INTO params (id, plugin_id, key, value, updated_at) VALUES (?1, 'app', ?2, ?3, ?4)",
                        params![id, key, value, now],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                }
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                let existing = client
                    .query_opt(
                        "SELECT id FROM params WHERE key = $1 ORDER BY updated_at DESC NULLS LAST LIMIT 1",
                        &[&key],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                if let Some(row) = existing {
                    let id: String = row.get(0);
                    client
                        .execute(
                            "UPDATE params SET value = $1, updated_at = $2 WHERE id = $3",
                            &[&value, &now, &id],
                        )
                        .map_err(|e| VellumError::Database(e.to_string()))?;
                } else {
                    let id = uuid::Uuid::new_v4().to_string();
                    client
                        .execute(
                            "INSERT INTO params (id, plugin_id, key, value, updated_at) VALUES ($1, 'app', $2, $3, $4)",
                            &[&id, &key, &value, &now],
                        )
                        .map_err(|e| VellumError::Database(e.to_string()))?;
                }
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                let existing: Option<String> = conn
                    .exec_first(
                        "SELECT id FROM params WHERE `key` = ? ORDER BY updated_at DESC LIMIT 1",
                        (key,),
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                if let Some(id) = existing {
                    conn.exec_drop(
                        "UPDATE params SET `value` = ?, updated_at = ? WHERE id = ?",
                        (value, &now, id),
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                } else {
                    let id = uuid::Uuid::new_v4().to_string();
                    conn.exec_drop(
                        "INSERT INTO params (id, plugin_id, `key`, `value`, updated_at) VALUES (?, 'app', ?, ?, ?)",
                        (id, key, value, &now),
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                }
            }
        }
        Ok(())
    }
}

impl vellum_domain::ParamStore for ParamRepository {
    fn get_value(&self, key: &str) -> VellumResult<Option<String>> {
        ParamRepository::get_value(self, key)
    }
    fn set_value(&self, key: &str, value: &str) -> VellumResult<()> {
        ParamRepository::set_value(self, key, value)
    }
    fn find_by_plugin_id_and_key(&self, plugin_id: &str, key: &str) -> VellumResult<Option<Param>> {
        ParamRepository::find_by_plugin_id_and_key(self, plugin_id, key)
    }
    fn save(&self, param: &Param) -> VellumResult<Param> {
        ParamRepository::save(self, param)
    }
}
