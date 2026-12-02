use mysql::prelude::Queryable as _;
use mysql::{Params, TxOpts, Value};
use std::collections::HashMap;
use vellum_domain::{Book, BookFormat, ContentSearchHit, Tag, VellumError, VellumResult};

fn row_to_book_mysql(mut row: mysql::Row) -> VellumResult<Book> {
    let take_str = |r: &mut mysql::Row, i: usize| -> VellumResult<String> {
        r.take::<String, usize>(i)
            .ok_or_else(|| VellumError::Database(format!("Missing column {i}")))
    };
    let take_opt_str = |r: &mut mysql::Row, i: usize| -> Option<String> {
        r.take::<Option<String>, usize>(i).flatten()
    };

    let id = take_str(&mut row, 0)?;
    let title = take_str(&mut row, 1)?;
    let author = take_str(&mut row, 2)?;
    let publisher = take_opt_str(&mut row, 3);
    let publish_date = take_opt_str(&mut row, 4);
    let isbn = take_opt_str(&mut row, 5);
    let series = take_opt_str(&mut row, 6);
    let series_index = row.take::<Option<f64>, usize>(7).flatten();
    let description = take_opt_str(&mut row, 8);
    let cover_path = take_opt_str(&mut row, 9);
    let added_at = take_opt_str(&mut row, 10).unwrap_or_default();
    let current_chapter_index = row.take::<Option<i32>, usize>(11).flatten().unwrap_or(0);
    let total_chapters = row.take::<Option<i32>, usize>(12).flatten().unwrap_or(0);
    let progress_percent = row.take::<Option<f64>, usize>(13).flatten().unwrap_or(0.0);
    let last_read_at = take_opt_str(&mut row, 14);
    let is_fin = row.take::<Option<i32>, usize>(15).flatten().unwrap_or(0);
    let rating = row.take::<Option<i32>, usize>(16).flatten();
    let language = take_opt_str(&mut row, 17);

    Ok(Book {
        id,
        title,
        author,
        publisher,
        publish_date,
        isbn,
        series,
        series_index,
        description,
        cover_path,
        added_at,
        current_chapter_index,
        total_chapters,
        progress_percent,
        last_read_at,
        is_finished: is_fin != 0,
        rating,
        language,
        formats: Vec::new(),
        tags: Vec::new(),
    })
}

fn upsert_book_mysql(tx: &mut mysql::Transaction<'_>, book: &Book) -> VellumResult<()> {
    let is_fin: i32 = if book.is_finished { 1 } else { 0 };
    let args = Params::Positional(vec![
        Value::from(&book.id),
        Value::from(&book.title),
        Value::from(&book.author),
        Value::from(&book.publisher),
        Value::from(&book.publish_date),
        Value::from(&book.isbn),
        Value::from(&book.series),
        Value::from(book.series_index),
        Value::from(&book.description),
        Value::from(&book.cover_path),
        Value::from(&book.added_at),
        Value::from(book.current_chapter_index),
        Value::from(book.total_chapters),
        Value::from(book.progress_percent),
        Value::from(&book.last_read_at),
        Value::from(is_fin),
        Value::from(book.rating),
        Value::from(&book.language),
    ]);

    tx.exec_drop(
        "INSERT INTO books (
            id, title, author, publisher, publish_date, isbn, series, series_index, description, cover_path,
            added_at, current_chapter_index, total_chapters, progress_percent,
            last_read_at, is_finished, rating, language
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON DUPLICATE KEY UPDATE
            title = VALUES(title),
            author = VALUES(author),
            publisher = VALUES(publisher),
            publish_date = VALUES(publish_date),
            isbn = VALUES(isbn),
            series = VALUES(series),
            series_index = VALUES(series_index),
            description = VALUES(description),
            cover_path = VALUES(cover_path),
            added_at = VALUES(added_at),
            current_chapter_index = VALUES(current_chapter_index),
            total_chapters = VALUES(total_chapters),
            progress_percent = VALUES(progress_percent),
            last_read_at = VALUES(last_read_at),
            is_finished = VALUES(is_finished),
            rating = VALUES(rating),
            language = VALUES(language)",
        args,
    )
    .map_err(|e| VellumError::Database(e.to_string()))?;

    tx.exec_drop("DELETE FROM book_formats WHERE book_id = ?", (&book.id,))
        .map_err(|e| VellumError::Database(e.to_string()))?;
    for fmt in &book.formats {
        tx.exec_drop(
            "INSERT INTO book_formats (id, book_id, format, filename, filepath, filesize)
             VALUES (?, ?, ?, ?, ?, ?)",
            (
                &fmt.id,
                &book.id,
                &fmt.format,
                &fmt.filename,
                &fmt.filepath,
                fmt.filesize as i64,
            ),
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    }

    tx.exec_drop("DELETE FROM book_tags WHERE book_id = ?", (&book.id,))
        .map_err(|e| VellumError::Database(e.to_string()))?;
    for tag in &book.tags {
        tx.exec_drop("INSERT IGNORE INTO tags (name) VALUES (?)", (&tag.name,))
            .map_err(|e| VellumError::Database(e.to_string()))?;
        tx.exec_drop(
            "INSERT IGNORE INTO book_tags (book_id, tag_name) VALUES (?, ?)",
            (&book.id, &tag.name),
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    }
    Ok(())
}

pub(crate) fn save(conn: &mut mysql::PooledConn, book: &Book) -> VellumResult<Book> {
    let mut tx = conn
        .start_transaction(TxOpts::default())
        .map_err(|e| VellumError::Database(e.to_string()))?;
    upsert_book_mysql(&mut tx, book)?;
    tx.commit()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(book.clone())
}

pub(crate) fn save_batch(conn: &mut mysql::PooledConn, books: &[Book]) -> VellumResult<()> {
    if books.is_empty() {
        return Ok(());
    }
    let mut tx = conn
        .start_transaction(TxOpts::default())
        .map_err(|e| VellumError::Database(e.to_string()))?;
    for book in books {
        upsert_book_mysql(&mut tx, book)?;
    }
    tx.commit()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(())
}

pub(crate) fn find_by_id(conn: &mut mysql::PooledConn, id: &str) -> VellumResult<Option<Book>> {
    let row_opt: Option<mysql::Row> = conn
        .exec_first(
            "SELECT id, title, author, publisher, publish_date, isbn, series, series_index, description, cover_path,
                    added_at, current_chapter_index, total_chapters, progress_percent,
                    last_read_at, is_finished, rating, language
             FROM books WHERE id = ?",
            (id,),
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;

    let Some(row) = row_opt else {
        return Ok(None);
    };
    let mut book = row_to_book_mysql(row)?;

    let fmt_rows: Vec<(String, String, String, String, String, i64)> = conn
        .exec(
            "SELECT id, book_id, format, filename, filepath, filesize FROM book_formats WHERE book_id = ?",
            (id,),
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    for (fid, bid, format, filename, filepath, fsize) in fmt_rows {
        book.formats.push(BookFormat {
            id: fid,
            book_id: Some(bid),
            format,
            filename,
            filepath,
            filesize: fsize.max(0) as u64,
        });
    }

    let tag_rows: Vec<String> = conn
        .exec(
            "SELECT tag_name FROM book_tags WHERE book_id = ? ORDER BY tag_name ASC",
            (id,),
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    for t in tag_rows {
        book.tags.push(Tag::new(t));
    }

    Ok(Some(book))
}

pub(crate) fn load_books_by_ids(
    conn: &mut mysql::PooledConn,
    ids: &[String],
) -> VellumResult<Vec<Book>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut id_order = HashMap::with_capacity(ids.len());
    for (idx, id) in ids.iter().enumerate() {
        id_order.insert(id.as_str(), idx);
    }
    let mut books: Vec<Option<Book>> = vec![None; ids.len()];

    for chunk in ids.chunks(500) {
        let placeholders = chunk.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let params = Params::Positional(chunk.iter().map(Value::from).collect());

        let query = format!(
            "SELECT id, title, author, publisher, publish_date, isbn, series, series_index, description, cover_path,
                    added_at, current_chapter_index, total_chapters, progress_percent,
                    last_read_at, is_finished, rating, language
             FROM books WHERE id IN ({placeholders})"
        );
        let rows: Vec<mysql::Row> = conn
            .exec(query, params.clone())
            .map_err(|e| VellumError::Database(e.to_string()))?;
        for r in rows {
            let b = row_to_book_mysql(r)?;
            if let Some(&idx) = id_order.get(b.id.as_str()) {
                books[idx] = Some(b);
            }
        }

        let fmt_query = format!(
            "SELECT id, book_id, format, filename, filepath, filesize FROM book_formats WHERE book_id IN ({placeholders})"
        );
        let fmt_rows: Vec<(String, String, String, String, String, i64)> = conn
            .exec(fmt_query, params.clone())
            .map_err(|e| VellumError::Database(e.to_string()))?;
        for (fid, bid, format, filename, filepath, fsize) in fmt_rows {
            if let Some(&idx) = id_order.get(bid.as_str()) {
                if let Some(ref mut b) = books[idx] {
                    b.formats.push(BookFormat {
                        id: fid,
                        book_id: Some(bid),
                        format,
                        filename,
                        filepath,
                        filesize: fsize.max(0) as u64,
                    });
                }
            }
        }

        let tag_query = format!(
            "SELECT book_id, tag_name FROM book_tags WHERE book_id IN ({placeholders}) ORDER BY tag_name ASC"
        );
        let tag_rows: Vec<(String, String)> = conn
            .exec(tag_query, params)
            .map_err(|e| VellumError::Database(e.to_string()))?;
        for (bid, tname) in tag_rows {
            if let Some(&idx) = id_order.get(bid.as_str()) {
                if let Some(ref mut b) = books[idx] {
                    b.tags.push(Tag::new(tname));
                }
            }
        }
    }

    Ok(books.into_iter().flatten().collect())
}

pub(crate) fn search_books(
    conn: &mut mysql::PooledConn,
    search: Option<&str>,
    tag_name: Option<&str>,
) -> VellumResult<Vec<Book>> {
    let search_pattern = search
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_lowercase()));
    let tag_filter = tag_name
        .map(str::trim)
        .filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("Tous"))
        .map(String::from);

    let ids: Vec<String> = match (search_pattern, tag_filter) {
        (None, None) => conn
            .query("SELECT id FROM books ORDER BY added_at DESC")
            .map_err(|e| VellumError::Database(e.to_string()))?,
        (Some(pat), None) => conn
            .exec(
                "SELECT id FROM books
                 WHERE LOWER(title) LIKE ? OR LOWER(author) LIKE ? OR LOWER(COALESCE(series, '')) LIKE ? OR LOWER(COALESCE(isbn, '')) LIKE ? OR LOWER(COALESCE(description, '')) LIKE ?
                 ORDER BY added_at DESC",
                (&pat, &pat, &pat, &pat, &pat),
            )
            .map_err(|e| VellumError::Database(e.to_string()))?,
        (None, Some(tag)) => conn
            .exec(
                "SELECT DISTINCT b.id
                 FROM books b
                 INNER JOIN book_tags bt ON bt.book_id = b.id
                 WHERE bt.tag_name = ?
                 ORDER BY b.added_at DESC",
                (&tag,),
            )
            .map_err(|e| VellumError::Database(e.to_string()))?,
        (Some(pat), Some(tag)) => conn
            .exec(
                "SELECT DISTINCT b.id
                 FROM books b
                 INNER JOIN book_tags bt ON bt.book_id = b.id
                 WHERE (LOWER(b.title) LIKE ? OR LOWER(b.author) LIKE ? OR LOWER(COALESCE(b.series, '')) LIKE ? OR LOWER(COALESCE(b.isbn, '')) LIKE ? OR LOWER(COALESCE(b.description, '')) LIKE ?)
                   AND bt.tag_name = ?
                 ORDER BY b.added_at DESC",
                (&pat, &pat, &pat, &pat, &pat, &tag),
            )
            .map_err(|e| VellumError::Database(e.to_string()))?,
    };

    load_books_by_ids(conn, &ids)
}

pub(crate) fn count(conn: &mut mysql::PooledConn) -> VellumResult<usize> {
    let cnt: i64 = conn
        .query_first("SELECT COUNT(*) FROM books")
        .map_err(|e| VellumError::Database(e.to_string()))?
        .unwrap_or(0);
    Ok(cnt.max(0) as usize)
}

pub(crate) fn delete(conn: &mut mysql::PooledConn, id: &str) -> VellumResult<()> {
    conn.exec_drop("DELETE FROM book_formats WHERE book_id = ?", (id,))
        .map_err(|e| VellumError::Database(e.to_string()))?;
    conn.exec_drop("DELETE FROM book_tags WHERE book_id = ?", (id,))
        .map_err(|e| VellumError::Database(e.to_string()))?;
    conn.exec_drop("DELETE FROM books WHERE id = ?", (id,))
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(())
}

pub(crate) fn delete_all(conn: &mut mysql::PooledConn) -> VellumResult<()> {
    for stmt in [
        "DELETE FROM book_formats",
        "DELETE FROM book_tags",
        "DELETE FROM books",
        "DELETE FROM tags",
    ] {
        conn.query_drop(stmt)
            .map_err(|e| VellumError::Database(e.to_string()))?;
    }
    Ok(())
}

pub(crate) fn list_all_series(conn: &mut mysql::PooledConn) -> VellumResult<Vec<(String, usize)>> {
    let rows: Vec<(String, i64)> = conn
        .query(
            "SELECT series, COUNT(*) as cnt
             FROM books
             WHERE series IS NOT NULL AND TRIM(series) != ''
             GROUP BY series
             ORDER BY LOWER(series) ASC",
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(rows
        .into_iter()
        .map(|(name, cnt)| (name, cnt.max(0) as usize))
        .collect())
}

pub(crate) fn update_series_batch(
    conn: &mut mysql::PooledConn,
    updates: &[(String, String, Option<f64>)],
) -> VellumResult<usize> {
    if updates.is_empty() {
        return Ok(0);
    }
    let mut tx = conn
        .start_transaction(TxOpts::default())
        .map_err(|e| VellumError::Database(e.to_string()))?;
    let mut updated = 0usize;
    for (id, series, index) in updates {
        tx.exec_drop(
            "UPDATE books SET series = ?, series_index = ? WHERE id = ?",
            (series, index, id),
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
        updated += tx.affected_rows() as usize;
    }
    tx.commit()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(updated)
}

pub(crate) fn update_language_batch(
    conn: &mut mysql::PooledConn,
    updates: &[(String, Option<String>)],
) -> VellumResult<usize> {
    if updates.is_empty() {
        return Ok(0);
    }
    let mut tx = conn
        .start_transaction(TxOpts::default())
        .map_err(|e| VellumError::Database(e.to_string()))?;
    let mut updated = 0usize;
    for (id, lang) in updates {
        tx.exec_drop("UPDATE books SET language = ? WHERE id = ?", (lang, id))
            .map_err(|e| VellumError::Database(e.to_string()))?;
        updated += tx.affected_rows() as usize;
    }
    tx.commit()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(updated)
}

pub(crate) fn replace_book_content(
    conn: &mut mysql::PooledConn,
    book_id: &str,
    chapters: &[(usize, String, String)],
) -> VellumResult<()> {
    let mut tx = conn
        .start_transaction(TxOpts::default())
        .map_err(|e| VellumError::Database(e.to_string()))?;
    tx.exec_drop("DELETE FROM book_content WHERE book_id = ?", (book_id,))
        .map_err(|e| VellumError::Database(e.to_string()))?;
    for (idx, title, text) in chapters {
        tx.exec_drop(
            "INSERT INTO book_content (book_id, chapter_index, chapter_title, content)
             VALUES (?, ?, ?, ?)",
            (book_id, *idx as i32, title, text),
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    }
    tx.commit()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(())
}

pub(crate) fn search_book_content(
    conn: &mut mysql::PooledConn,
    query: &str,
    limit: usize,
) -> VellumResult<Vec<ContentSearchHit>> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let pat = format!("%{}%", trimmed.to_lowercase());
    let rows: Vec<(String, i32, String, String)> = conn
        .exec(
            "SELECT book_id, chapter_index, chapter_title, LEFT(content, 200)
             FROM book_content
             WHERE LOWER(content) LIKE ? OR LOWER(chapter_title) LIKE ?
             LIMIT ?",
            (&pat, &pat, limit.max(1) as u64),
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(rows
        .into_iter()
        .map(|(book_id, idx, chapter_title, snippet)| ContentSearchHit {
            book_id,
            chapter_index: idx.max(0) as usize,
            chapter_title,
            snippet,
        })
        .collect())
}
