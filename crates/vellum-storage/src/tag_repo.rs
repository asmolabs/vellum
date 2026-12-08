use crate::db::{Database, DbBackend};
use mysql::prelude::Queryable as _;
use rusqlite::{params, OptionalExtension};
use std::collections::BTreeMap;
use vellum_domain::{Tag, VellumError, VellumResult};

#[derive(Clone)]
pub struct TagRepository {
    db: Database,
}

impl TagRepository {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn save(&self, tag: &Tag) -> VellumResult<Tag> {
        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.lock()?;
                conn.execute(
                    "INSERT OR IGNORE INTO tags (name) VALUES (?1)",
                    params![tag.name],
                )
                .map_err(|e| VellumError::Database(e.to_string()))?;
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                client
                    .execute(
                        "INSERT INTO tags (name) VALUES ($1) ON CONFLICT (name) DO NOTHING",
                        &[&tag.name],
                    )
                    .map_err(|e| VellumError::Database(e.to_string()))?;
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                conn.exec_drop("INSERT IGNORE INTO tags (name) VALUES (?)", (&tag.name,))
                    .map_err(|e| VellumError::Database(e.to_string()))?;
            }
        }
        Ok(tag.clone())
    }

    pub fn find_by_id(&self, name: &str) -> VellumResult<Option<Tag>> {
        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.read()?;
                conn.query_row(
                    "SELECT name FROM tags WHERE name = ?1",
                    params![name],
                    |row| Ok(Tag::new(row.get::<_, String>(0)?)),
                )
                .optional()
                .map_err(|e| VellumError::Database(e.to_string()))
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                let row = client
                    .query_opt("SELECT name FROM tags WHERE name = $1", &[&name])
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                Ok(row.map(|r| Tag::new(r.get::<_, String>(0))))
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                let found: Option<String> = conn
                    .exec_first("SELECT name FROM tags WHERE name = ?", (name,))
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                Ok(found.map(Tag::new))
            }
        }
    }

    pub fn find_tags_with_book_counts(&self) -> VellumResult<BTreeMap<String, usize>> {
        let sql = "SELECT bt.tag_name, COUNT(bt.book_id) AS cnt
                   FROM book_tags bt
                   JOIN books b ON b.id = bt.book_id
                   GROUP BY bt.tag_name
                   ORDER BY bt.tag_name ASC";
        match self.db.backend() {
            DbBackend::Sqlite(_) => {
                let conn = self.db.read()?;
                let mut stmt = conn
                    .prepare(sql)
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                let rows = stmt
                    .query_map([], |row| {
                        let name: String = row.get(0)?;
                        let cnt: i64 = row.get(1)?;
                        Ok((name, cnt.max(0) as usize))
                    })
                    .map_err(|e| VellumError::Database(e.to_string()))?;

                let mut map = BTreeMap::new();
                for row in rows {
                    let (name, count) = row.map_err(|e| VellumError::Database(e.to_string()))?;
                    map.insert(name, count);
                }
                Ok(map)
            }
            DbBackend::Postgres(_) => {
                let mut client = self.db.lock_postgres()?;
                let rows = client
                    .query(sql, &[])
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                let mut map = BTreeMap::new();
                for row in rows {
                    let name: String = row.get(0);
                    let cnt: i64 = row.get(1);
                    map.insert(name, cnt.max(0) as usize);
                }
                Ok(map)
            }
            DbBackend::Mysql(_) => {
                let mut conn = self.db.mysql_conn()?;
                let rows: Vec<(String, i64)> = conn
                    .query(sql)
                    .map_err(|e| VellumError::Database(e.to_string()))?;
                let mut map = BTreeMap::new();
                for (name, cnt) in rows {
                    map.insert(name, cnt.max(0) as usize);
                }
                Ok(map)
            }
        }
    }
}

impl vellum_domain::TagStore for TagRepository {
    fn save(&self, tag: &Tag) -> VellumResult<Tag> {
        TagRepository::save(self, tag)
    }
    fn find_by_id(&self, name: &str) -> VellumResult<Option<Tag>> {
        TagRepository::find_by_id(self, name)
    }
    fn find_tags_with_book_counts(&self) -> VellumResult<BTreeMap<String, usize>> {
        TagRepository::find_tags_with_book_counts(self)
    }
}
