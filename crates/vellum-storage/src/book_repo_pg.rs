use std::collections::HashMap;
use vellum_domain::{Book, BookFormat, ContentSearchHit, Tag, VellumError, VellumResult};

fn row_to_book_pg(row: &postgres::Row) -> Book {
    let is_fin: i32 = row.get::<_, Option<i32>>(15).unwrap_or(0);
    Book {
        id: row.get(0),
        title: row.get(1),
        author: row.get(2),
        publisher: row.get(3),
        publish_date: row.get(4),
        isbn: row.get(5),
        series: row.get(6),
        series_index: row.get(7),
        description: row.get(8),
        cover_path: row.get(9),
        added_at: row.get::<_, Option<String>>(10).unwrap_or_default(),
        current_chapter_index: row.get::<_, Option<i32>>(11).unwrap_or(0),
        total_chapters: row.get::<_, Option<i32>>(12).unwrap_or(0),
        progress_percent: row.get::<_, Option<f64>>(13).unwrap_or(0.0),
        last_read_at: row.get(14),
        is_finished: is_fin != 0,
        rating: row.get(16),
        language: row.get(17),
        formats: Vec::new(),
        tags: Vec::new(),
    }
}

fn upsert_book_pg(tx: &mut postgres::Transaction<'_>, book: &Book) -> VellumResult<()> {
    let is_fin: i32 = if book.is_finished { 1 } else { 0 };
    tx.execute(
        "INSERT INTO books (
            id, title, author, publisher, publish_date, isbn, series, series_index, description, cover_path,
            added_at, current_chapter_index, total_chapters, progress_percent,
            last_read_at, is_finished, rating, language
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18)
        ON CONFLICT(id) DO UPDATE SET
            title = EXCLUDED.title,
            author = EXCLUDED.author,
            publisher = EXCLUDED.publisher,
            publish_date = EXCLUDED.publish_date,
            isbn = EXCLUDED.isbn,
            series = EXCLUDED.series,
            series_index = EXCLUDED.series_index,
            description = EXCLUDED.description,
            cover_path = EXCLUDED.cover_path,
            added_at = EXCLUDED.added_at,
            current_chapter_index = EXCLUDED.current_chapter_index,
            total_chapters = EXCLUDED.total_chapters,
            progress_percent = EXCLUDED.progress_percent,
            last_read_at = EXCLUDED.last_read_at,
            is_finished = EXCLUDED.is_finished,
            rating = EXCLUDED.rating,
            language = EXCLUDED.language",
        &[
            &book.id,
            &book.title,
            &book.author,
            &book.publisher,
            &book.publish_date,
            &book.isbn,
            &book.series,
            &book.series_index,
            &book.description,
            &book.cover_path,
            &book.added_at,
            &book.current_chapter_index,
            &book.total_chapters,
            &book.progress_percent,
            &book.last_read_at,
            &is_fin,
            &book.rating,
            &book.language,
        ],
    )
    .map_err(|e| VellumError::Database(e.to_string()))?;

    tx.execute("DELETE FROM book_formats WHERE book_id = $1", &[&book.id])
        .map_err(|e| VellumError::Database(e.to_string()))?;
    for fmt in &book.formats {
        let fsize = fmt.filesize as i64;
        tx.execute(
            "INSERT INTO book_formats (id, book_id, format, filename, filepath, filesize)
             VALUES ($1, $2, $3, $4, $5, $6)",
            &[
                &fmt.id,
                &book.id,
                &fmt.format,
                &fmt.filename,
                &fmt.filepath,
                &fsize,
            ],
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    }

    tx.execute("DELETE FROM book_tags WHERE book_id = $1", &[&book.id])
        .map_err(|e| VellumError::Database(e.to_string()))?;
    for tag in &book.tags {
        tx.execute(
            "INSERT INTO tags (name) VALUES ($1) ON CONFLICT (name) DO NOTHING",
            &[&tag.name],
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
        tx.execute(
            "INSERT INTO book_tags (book_id, tag_name) VALUES ($1, $2) ON CONFLICT DO NOTHING",
            &[&book.id, &tag.name],
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    }
    Ok(())
}

pub(crate) fn save(client: &mut postgres::Client, book: &Book) -> VellumResult<Book> {
    let mut tx = client
        .transaction()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    upsert_book_pg(&mut tx, book)?;
    tx.commit()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(book.clone())
}

pub(crate) fn save_batch(client: &mut postgres::Client, books: &[Book]) -> VellumResult<()> {
    if books.is_empty() {
        return Ok(());
    }
    let mut tx = client
        .transaction()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    for book in books {
        upsert_book_pg(&mut tx, book)?;
    }
    tx.commit()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(())
}

pub(crate) fn find_by_id(client: &mut postgres::Client, id: &str) -> VellumResult<Option<Book>> {
    let row_opt = client
        .query_opt(
            "SELECT id, title, author, publisher, publish_date, isbn, series, series_index, description, cover_path,
                    added_at, current_chapter_index, total_chapters, progress_percent,
                    last_read_at, is_finished, rating, language
             FROM books WHERE id = $1",
            &[&id],
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;

    let Some(row) = row_opt else {
        return Ok(None);
    };
    let mut book = row_to_book_pg(&row);

    let fmt_rows = client
        .query(
            "SELECT id, book_id, format, filename, filepath, filesize FROM book_formats WHERE book_id = $1",
            &[&id],
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    for r in fmt_rows {
        let fsize: i64 = r.get(5);
        book.formats.push(BookFormat {
            id: r.get(0),
            book_id: Some(r.get(1)),
            format: r.get(2),
            filename: r.get(3),
            filepath: r.get(4),
            filesize: fsize.max(0) as u64,
        });
    }

    let tag_rows = client
        .query(
            "SELECT tag_name FROM book_tags WHERE book_id = $1 ORDER BY tag_name ASC",
            &[&id],
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    for r in tag_rows {
        book.tags.push(Tag::new(r.get::<_, String>(0)));
    }

    Ok(Some(book))
}

pub(crate) fn load_books_by_ids(
    client: &mut postgres::Client,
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
        let slice: Vec<&str> = chunk.iter().map(String::as_str).collect();
        let rows = client
            .query(
                "SELECT id, title, author, publisher, publish_date, isbn, series, series_index, description, cover_path,
                        added_at, current_chapter_index, total_chapters, progress_percent,
                        last_read_at, is_finished, rating, language
                 FROM books WHERE id = ANY($1)",
                &[&slice],
            )
            .map_err(|e| VellumError::Database(e.to_string()))?;
        for r in rows {
            let b = row_to_book_pg(&r);
            if let Some(&idx) = id_order.get(b.id.as_str()) {
                books[idx] = Some(b);
            }
        }

        let fmt_rows = client
            .query(
                "SELECT id, book_id, format, filename, filepath, filesize FROM book_formats WHERE book_id = ANY($1)",
                &[&slice],
            )
            .map_err(|e| VellumError::Database(e.to_string()))?;
        for r in fmt_rows {
            let bid: String = r.get(1);
            let fsize: i64 = r.get(5);
            if let Some(&idx) = id_order.get(bid.as_str()) {
                if let Some(ref mut b) = books[idx] {
                    b.formats.push(BookFormat {
                        id: r.get(0),
                        book_id: Some(bid),
                        format: r.get(2),
                        filename: r.get(3),
                        filepath: r.get(4),
                        filesize: fsize.max(0) as u64,
                    });
                }
            }
        }

        let tag_rows = client
            .query(
                "SELECT book_id, tag_name FROM book_tags WHERE book_id = ANY($1) ORDER BY tag_name ASC",
                &[&slice],
            )
            .map_err(|e| VellumError::Database(e.to_string()))?;
        for r in tag_rows {
            let bid: String = r.get(0);
            let tname: String = r.get(1);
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
    client: &mut postgres::Client,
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

    let rows = if search_pattern.is_none() && tag_filter.is_none() {
        client
            .query("SELECT id FROM books ORDER BY added_at DESC", &[])
            .map_err(|e| VellumError::Database(e.to_string()))?
    } else {
        client
            .query(
                "SELECT DISTINCT b.id, b.added_at
                 FROM books b
                 LEFT JOIN book_tags bt ON bt.book_id = b.id
                 WHERE ($1::TEXT IS NULL OR LOWER(b.title) LIKE $1 OR LOWER(b.author) LIKE $1 OR LOWER(COALESCE(b.series, '')) LIKE $1 OR LOWER(COALESCE(b.isbn, '')) LIKE $1 OR LOWER(COALESCE(b.description, '')) LIKE $1)
                   AND ($2::TEXT IS NULL OR bt.tag_name = $2)
                 ORDER BY b.added_at DESC",
                &[&search_pattern, &tag_filter],
            )
            .map_err(|e| VellumError::Database(e.to_string()))?
    };

    let ids: Vec<String> = rows.into_iter().map(|r| r.get(0)).collect();
    load_books_by_ids(client, &ids)
}

pub(crate) fn count(client: &mut postgres::Client) -> VellumResult<usize> {
    let cnt: i64 = client
        .query_one("SELECT COUNT(*) FROM books", &[])
        .map_err(|e| VellumError::Database(e.to_string()))?
        .get(0);
    Ok(cnt.max(0) as usize)
}

pub(crate) fn delete(client: &mut postgres::Client, id: &str) -> VellumResult<()> {
    client
        .execute("DELETE FROM book_formats WHERE book_id = $1", &[&id])
        .map_err(|e| VellumError::Database(e.to_string()))?;
    client
        .execute("DELETE FROM book_tags WHERE book_id = $1", &[&id])
        .map_err(|e| VellumError::Database(e.to_string()))?;
    client
        .execute("DELETE FROM books WHERE id = $1", &[&id])
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(())
}

pub(crate) fn delete_all(client: &mut postgres::Client) -> VellumResult<()> {
    client
        .batch_execute(
            "DELETE FROM book_formats;
             DELETE FROM book_tags;
             DELETE FROM books;
             DELETE FROM tags;",
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(())
}

pub(crate) fn list_all_series(client: &mut postgres::Client) -> VellumResult<Vec<(String, usize)>> {
    let rows = client
        .query(
            "SELECT series, COUNT(*) as cnt
             FROM books
             WHERE series IS NOT NULL AND TRIM(series) != ''
             GROUP BY series
             ORDER BY LOWER(series) ASC",
            &[],
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let name: String = r.get(0);
            let cnt: i64 = r.get(1);
            (name, cnt.max(0) as usize)
        })
        .collect())
}

pub(crate) fn update_series_batch(
    client: &mut postgres::Client,
    updates: &[(String, String, Option<f64>)],
) -> VellumResult<usize> {
    if updates.is_empty() {
        return Ok(0);
    }
    let mut tx = client
        .transaction()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    let mut updated = 0usize;
    for (id, series, index) in updates {
        let n = tx
            .execute(
                "UPDATE books SET series = $1, series_index = $2 WHERE id = $3",
                &[series, index, id],
            )
            .map_err(|e| VellumError::Database(e.to_string()))?;
        updated += n as usize;
    }
    tx.commit()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(updated)
}

pub(crate) fn update_language_batch(
    client: &mut postgres::Client,
    updates: &[(String, Option<String>)],
) -> VellumResult<usize> {
    if updates.is_empty() {
        return Ok(0);
    }
    let mut tx = client
        .transaction()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    let mut updated = 0usize;
    for (id, lang) in updates {
        let n = tx
            .execute(
                "UPDATE books SET language = $1 WHERE id = $2",
                &[lang, id],
            )
            .map_err(|e| VellumError::Database(e.to_string()))?;
        updated += n as usize;
    }
    tx.commit()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(updated)
}

pub(crate) fn replace_book_content(
    client: &mut postgres::Client,
    book_id: &str,
    chapters: &[(usize, String, String)],
) -> VellumResult<()> {
    let mut tx = client
        .transaction()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    tx.execute("DELETE FROM book_content WHERE book_id = $1", &[&book_id])
        .map_err(|e| VellumError::Database(e.to_string()))?;
    for (idx, title, text) in chapters {
        let cidx = *idx as i32;
        tx.execute(
            "INSERT INTO book_content (book_id, chapter_index, chapter_title, content)
             VALUES ($1, $2, $3, $4)",
            &[&book_id, &cidx, title, text],
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    }
    tx.commit()
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(())
}

pub(crate) fn search_book_content(
    client: &mut postgres::Client,
    query: &str,
    limit: usize,
) -> VellumResult<Vec<ContentSearchHit>> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let pat = format!("%{trimmed}%");
    let lim = limit.max(1) as i64;
    let rows = client
        .query(
            "SELECT book_id, chapter_index, chapter_title, LEFT(content, 200)
             FROM book_content
             WHERE content ILIKE $1 OR chapter_title ILIKE $1
             LIMIT $2",
            &[&pat, &lim],
        )
        .map_err(|e| VellumError::Database(e.to_string()))?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let idx: i32 = r.get(1);
            ContentSearchHit {
                book_id: r.get(0),
                chapter_index: idx.max(0) as usize,
                chapter_title: r.get(2),
                snippet: r.get(3),
            }
        })
        .collect())
}
