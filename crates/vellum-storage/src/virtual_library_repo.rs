use crate::db::{Database, DbBackend};
use mysql::prelude::Queryable as _;
use rusqlite::{params, OptionalExtension};
use vellum_domain::{VellumError, VellumResult, VirtualLibrary, VirtualLibraryStore};

/// Dépôt multi-backend pour la persistance des bibliothèques virtuelles.
#[derive(Clone)]
pub struct VirtualLibraryRepository {
    db: Database,
}

impl VirtualLibraryRepository {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn save(&self, vl: &VirtualLibrary) -> VellumResult<()> {
        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.lock()?;
                conn.execute(
                    "INSERT INTO virtual_libraries (id, name, query, color, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(id) DO UPDATE SET
                        name = excluded.name,
                        query = excluded.query,
                        color = excluded.color",
                    params![vl.id, vl.name, vl.query, vl.color, vl.created_at],
                )
                .map_err(|e| VellumError::Database(e.to_string()))?;
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                client
                    .execute(
                        "INSERT INTO virtual_libraries (id, name, query, color, created_at)
                         VALUES ($1, $2, $3, $4, $5)
                         ON CONFLICT(id) DO UPDATE SET
                            name = EXCLUDED.name,
                            query = EXCLUDED.query,
                            color = EXCLUDED.color",
                        &[&vl.id, &vl.name, &vl.query, &vl.color, &vl.created_at],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                conn.exec_drop(
                    "INSERT INTO virtual_libraries (id, name, query, color, created_at)
                     VALUES (?, ?, ?, ?, ?)
                     ON DUPLICATE KEY UPDATE
                        name = VALUES(name),
                        query = VALUES(query),
                        color = VALUES(color)",
                    (&vl.id, &vl.name, &vl.query, &vl.color, &vl.created_at),
                )
                .map_err(|e| VellumError::Database(e.to_string()))?;
            }
        }
        Ok(())
    }

    pub fn find_all(&self) -> VellumResult<Vec<VirtualLibrary>> {
        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.read()?;
                let mut stmt = conn
                    .prepare(
                        "SELECT id, name, query, color, created_at
                         FROM virtual_libraries
                         ORDER BY name COLLATE NOCASE ASC",
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                let rows = stmt
                    .query_map([], |row| {
                        Ok(VirtualLibrary {
                            id: row.get(0)?,
                            name: row.get(1)?,
                            query: row.get(2)?,
                            color: row.get(3)?,
                            created_at: row.get(4)?,
                        })
                    })
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                let mut list = Vec::new();
                for item in rows {
                    list.push(item.map_err(|e| VellumError::Database(e.to_string()))?);
                }
                Ok(list)
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                let rows = client
                    .query(
                        "SELECT id, name, query, color, created_at
                         FROM virtual_libraries
                         ORDER BY LOWER(name) ASC",
                        &[],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                Ok(rows
                    .into_iter()
                    .map(|r| VirtualLibrary {
                        id: r.get(0),
                        name: r.get(1),
                        query: r.get(2),
                        color: r.get(3),
                        created_at: r.get(4),
                    })
                    .collect())
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                let rows: Vec<(String, String, String, Option<String>, String)> = conn
                    .query(
                        "SELECT id, name, query, color, created_at
                         FROM virtual_libraries
                         ORDER BY LOWER(name) ASC",
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                Ok(rows
                    .into_iter()
                    .map(|(id, name, query, color, created_at)| VirtualLibrary {
                        id,
                        name,
                        query,
                        color,
                        created_at,
                    })
                    .collect())
            }
        }
    }

    pub fn find_by_id(&self, id: &str) -> VellumResult<Option<VirtualLibrary>> {
        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.read()?;
                conn.query_row(
                    "SELECT id, name, query, color, created_at
                     FROM virtual_libraries
                     WHERE id = ?1",
                    params![id],
                    |row| {
                        Ok(VirtualLibrary {
                            id: row.get(0)?,
                            name: row.get(1)?,
                            query: row.get(2)?,
                            color: row.get(3)?,
                            created_at: row.get(4)?,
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
                        "SELECT id, name, query, color, created_at
                         FROM virtual_libraries
                         WHERE id = $1",
                        &[&id],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                Ok(row.map(|r| VirtualLibrary {
                    id: r.get(0),
                    name: r.get(1),
                    query: r.get(2),
                    color: r.get(3),
                    created_at: r.get(4),
                }))
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                let row: Option<(String, String, String, Option<String>, String)> = conn
                    .exec_first(
                        "SELECT id, name, query, color, created_at
                         FROM virtual_libraries
                         WHERE id = ?",
                        (id,),
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                Ok(
                    row.map(|(id, name, query, color, created_at)| VirtualLibrary {
                        id,
                        name,
                        query,
                        color,
                        created_at,
                    }),
                )
            }
        }
    }

    pub fn delete(&self, id: &str) -> VellumResult<bool> {
        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.lock()?;
                let deleted = conn
                    .execute("DELETE FROM virtual_libraries WHERE id = ?1", params![id])
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                Ok(deleted > 0)
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                let deleted = client
                    .execute("DELETE FROM virtual_libraries WHERE id = $1", &[&id])
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                Ok(deleted > 0)
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                conn.exec_drop("DELETE FROM virtual_libraries WHERE id = ?", (id,))
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                Ok(conn.affected_rows() > 0)
            }
        }
    }
}

impl VirtualLibraryStore for VirtualLibraryRepository {
    fn save(&self, vl: &VirtualLibrary) -> VellumResult<()> {
        Self::save(self, vl)
    }

    fn find_all(&self) -> VellumResult<Vec<VirtualLibrary>> {
        Self::find_all(self)
    }

    fn find_by_id(&self, id: &str) -> VellumResult<Option<VirtualLibrary>> {
        Self::find_by_id(self, id)
    }

    fn delete(&self, id: &str) -> VellumResult<bool> {
        Self::delete(self, id)
    }
}
