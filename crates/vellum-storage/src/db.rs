use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use tracing::info;
use vellum_domain::{VellumError, VellumResult};

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
    path: PathBuf,
}

impl Database {
    pub fn open(path: impl AsRef<Path>) -> VellumResult<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                std::fs::create_dir_all(parent)?;
            }
        }

        info!("Initializing SQLite database at {}", path.display());
        let conn = Connection::open(&path).map_err(|e| VellumError::Database(e.to_string()))?;

        // Configure WAL mode & pragmas for concurrent reads, caching, and Litestream replication
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;
             PRAGMA cache_size = -64000;
             PRAGMA mmap_size = 268435456;
             PRAGMA temp_store = MEMORY;",
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;

        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            path,
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> VellumResult<Self> {
        let conn =
            Connection::open_in_memory().map_err(|e| VellumError::Database(e.to_string()))?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .map_err(|e| VellumError::Database(e.to_string()))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            path: PathBuf::from(":memory:"),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn lock(&self) -> VellumResult<MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|e| VellumError::Database(format!("Mutex lock poisoned: {e}")))
    }

    fn init_schema(&self) -> VellumResult<()> {
        let conn = self.lock()?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS books (
                id TEXT PRIMARY KEY NOT NULL,
                title TEXT NOT NULL,
                author TEXT NOT NULL,
                publisher TEXT,
                publish_date TEXT,
                isbn TEXT,
                series TEXT,
                series_index REAL,
                description TEXT,
                cover_path TEXT,
                added_at TEXT,
                current_chapter_index INTEGER DEFAULT 0,
                total_chapters INTEGER DEFAULT 0,
                progress_percent REAL DEFAULT 0.0,
                last_read_at TEXT,
                is_finished INTEGER DEFAULT 0,
                rating INTEGER
            );

            CREATE TABLE IF NOT EXISTS book_formats (
                id TEXT PRIMARY KEY NOT NULL,
                book_id TEXT NOT NULL,
                format TEXT NOT NULL,
                filename TEXT NOT NULL,
                filepath TEXT NOT NULL,
                filesize INTEGER NOT NULL,
                FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS tags (
                name TEXT PRIMARY KEY NOT NULL
            );

            CREATE TABLE IF NOT EXISTS book_tags (
                book_id TEXT NOT NULL,
                tag_name TEXT NOT NULL,
                PRIMARY KEY (book_id, tag_name),
                FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE,
                FOREIGN KEY (tag_name) REFERENCES tags(name) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS params (
                id TEXT PRIMARY KEY NOT NULL,
                plugin_id TEXT NOT NULL,
                key TEXT NOT NULL,
                value TEXT NOT NULL,
                updated_at TEXT
            );

            CREATE TABLE IF NOT EXISTS sync_events (
                id TEXT PRIMARY KEY NOT NULL,
                client_id TEXT NOT NULL,
                timestamp TEXT NOT NULL,
                action_type TEXT NOT NULL,
                payload TEXT NOT NULL,
                synced_at TEXT
            );

            CREATE TABLE IF NOT EXISTS applied_deltas (
                filename TEXT PRIMARY KEY NOT NULL,
                client_id TEXT NOT NULL,
                applied_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS virtual_libraries (
                id TEXT PRIMARY KEY NOT NULL,
                name TEXT NOT NULL UNIQUE,
                query TEXT NOT NULL,
                color TEXT,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS custom_columns (
                id TEXT PRIMARY KEY NOT NULL,
                key TEXT NOT NULL UNIQUE,
                label TEXT NOT NULL,
                column_type TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS book_custom_values (
                book_id TEXT NOT NULL,
                column_id TEXT NOT NULL,
                value TEXT NOT NULL,
                PRIMARY KEY (book_id, column_id),
                FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE,
                FOREIGN KEY (column_id) REFERENCES custom_columns(id) ON DELETE CASCADE
            );

            -- Performance indexes for 10,000+ book collections
            CREATE INDEX IF NOT EXISTS idx_book_formats_book_id ON book_formats(book_id);
            CREATE INDEX IF NOT EXISTS idx_book_tags_tag_name ON book_tags(tag_name);
            CREATE INDEX IF NOT EXISTS idx_books_added_at ON books(added_at DESC);
            CREATE INDEX IF NOT EXISTS idx_books_series ON books(series);
            CREATE INDEX IF NOT EXISTS idx_books_author ON books(author);
            CREATE INDEX IF NOT EXISTS idx_params_key ON params(key);
            -- Pending sync events are fetched by (synced_at IS NULL) ORDER BY timestamp
            CREATE INDEX IF NOT EXISTS idx_sync_events_pending ON sync_events(synced_at, timestamp);
            -- Deleting a custom column cascades through its values
            CREATE INDEX IF NOT EXISTS idx_book_custom_values_column ON book_custom_values(column_id);",
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;

        // Automatic migration for existing databases without 'isbn' column
        let has_isbn: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('books') WHERE name = 'isbn'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map(|c| c > 0)
            .unwrap_or(false);

        if !has_isbn {
            conn.execute("ALTER TABLE books ADD COLUMN isbn TEXT;", [])
                .map_err(|e| VellumError::Database(e.to_string()))?;
        }

        // Automatic migration for existing databases without 'series' columns
        let has_series: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('books') WHERE name = 'series'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map(|c| c > 0)
            .unwrap_or(false);

        if !has_series {
            conn.execute("ALTER TABLE books ADD COLUMN series TEXT;", [])
                .map_err(|e| VellumError::Database(e.to_string()))?;
            conn.execute("ALTER TABLE books ADD COLUMN series_index REAL;", [])
                .map_err(|e| VellumError::Database(e.to_string()))?;
        }

        // Full-Text Search (FTS5) virtual table with automatic sync triggers
        conn.execute_batch(
            "CREATE VIRTUAL TABLE IF NOT EXISTS books_fts USING fts5(
                book_id UNINDEXED,
                title,
                author,
                publisher,
                series,
                isbn,
                description,
                tokenize='unicode61 remove_diacritics 2'
            );

            CREATE TRIGGER IF NOT EXISTS books_fts_ai AFTER INSERT ON books BEGIN
                INSERT INTO books_fts(book_id, title, author, publisher, series, isbn, description)
                VALUES (
                    new.id,
                    new.title,
                    new.author,
                    COALESCE(new.publisher, ''),
                    COALESCE(new.series, ''),
                    COALESCE(new.isbn, ''),
                    COALESCE(new.description, '')
                );
            END;

            CREATE TRIGGER IF NOT EXISTS books_fts_au AFTER UPDATE ON books BEGIN
                DELETE FROM books_fts WHERE book_id = old.id;
                INSERT INTO books_fts(book_id, title, author, publisher, series, isbn, description)
                VALUES (
                    new.id,
                    new.title,
                    new.author,
                    COALESCE(new.publisher, ''),
                    COALESCE(new.series, ''),
                    COALESCE(new.isbn, ''),
                    COALESCE(new.description, '')
                );
            END;

            CREATE TRIGGER IF NOT EXISTS books_fts_ad AFTER DELETE ON books BEGIN
                DELETE FROM books_fts WHERE book_id = old.id;
            END;

            CREATE VIRTUAL TABLE IF NOT EXISTS book_content_fts USING fts5(
                book_id UNINDEXED,
                chapter_index UNINDEXED,
                chapter_title,
                content,
                tokenize='unicode61 remove_diacritics 2'
            );",
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;

        // Fast FTS check & backfill only if counts diverge
        let fts_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM books_fts", [], |r| r.get(0))
            .unwrap_or(0);
        let books_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM books", [], |r| r.get(0))
            .unwrap_or(0);
        if fts_count < books_count {
            let _ = conn.execute_batch(
                "INSERT INTO books_fts(book_id, title, author, publisher, series, isbn, description)
                 SELECT b.id, b.title, b.author, COALESCE(b.publisher, ''), COALESCE(b.series, ''), COALESCE(b.isbn, ''), COALESCE(b.description, '')
                 FROM books b
                 LEFT JOIN books_fts f ON f.book_id = b.id
                 WHERE f.book_id IS NULL;",
            );
        }

        Ok(())
    }
}
