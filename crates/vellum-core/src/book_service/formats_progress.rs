//! Gestion des formats associés à un livre, progression de lecture et statistiques.

use chrono::Utc;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use vellum_domain::{Book, BookFormat, ReadingStats, VellumError, VellumResult};

use super::BookService;

/// Reading status chosen by the user (e.g. by dragging a card on the Kanban board).
#[derive(Debug, Clone, PartialEq)]
pub enum ReadingStatus {
    ToRead,
    Reading,
    Finished,
    /// Rated 5 stars and tagged with `tag_name` (localized by the caller).
    Favorite {
        tag_name: String,
    },
}

impl BookService {
    /// Applies a reading status: resets or advances progress, or marks the book as favorite.
    pub fn set_reading_status(&self, book_id: &str, status: ReadingStatus) -> VellumResult<Book> {
        let mut book = self
            .book_repo
            .find_by_id(book_id)?
            .ok_or_else(|| VellumError::BookNotFound(book_id.to_string()))?;
        let now = Some(Utc::now().to_rfc3339());
        match status {
            ReadingStatus::ToRead => {
                book.progress_percent = 0.0;
                book.current_chapter_index = 0;
                book.is_finished = false;
            }
            ReadingStatus::Reading => {
                // A book moved to "reading" without progress gets a small visible start
                if book.progress_percent == 0.0 {
                    book.progress_percent = 5.0;
                }
                book.is_finished = false;
                book.last_read_at = now;
            }
            ReadingStatus::Finished => {
                book.progress_percent = 100.0;
                book.is_finished = true;
                book.last_read_at = now;
            }
            ReadingStatus::Favorite { tag_name } => {
                book.rating = Some(5);
                let tag = vellum_domain::Tag::new(&tag_name);
                self.tag_repo.save(&tag)?;
                if !book.tags.iter().any(|t| t.name == tag_name) {
                    book.add_tag(tag);
                }
            }
        }
        self.update_book(&book)
    }

    /// Sets (or clears) the 0–5 star rating, recording a sync event like any other edit.
    pub fn set_rating(&self, book_id: &str, rating: Option<i32>) -> VellumResult<Book> {
        if let Some(r) = rating.filter(|r| !(0..=5).contains(r)) {
            return Err(VellumError::InvalidArgument(format!(
                "Note invalide: {r} (0 à 5)"
            )));
        }
        let mut book = self
            .book_repo
            .find_by_id(book_id)?
            .ok_or_else(|| VellumError::BookNotFound(book_id.to_string()))?;
        book.rating = rating;
        self.update_book(&book)
    }

    pub fn add_format_to_book(&self, book_id: &str, new_format_file: &Path) -> VellumResult<Book> {
        let mut book = self
            .book_repo
            .find_by_id(book_id)?
            .ok_or_else(|| VellumError::BookNotFound(book_id.to_string()))?;

        if !new_format_file.exists() {
            return Err(VellumError::NotFound(format!(
                "Fichier introuvable: {}",
                new_format_file.display()
            )));
        }

        let ext = new_format_file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        if ext.is_empty() {
            return Err(VellumError::Unsupported(
                "Extension de fichier absente".to_string(),
            ));
        }

        let book_dir_abs = if book.formats.is_empty() {
            let clean_author = Self::sanitize_filename(&book.author);
            let clean_title = Self::sanitize_filename(&book.title);
            let dir = self
                .library_path
                .join(&clean_author)
                .join(format!("{clean_title} ({})", book.id));
            fs::create_dir_all(&dir)?;
            dir
        } else {
            let first = &book.formats[0];
            let first_file = self.library_path.join(&first.filepath);
            first_file
                .parent()
                .map_or_else(|| self.library_path.clone(), std::path::Path::to_path_buf)
        };

        let target_filename = format!("{}.{ext}", Self::sanitize_filename(&book.title));
        let dest_file_abs = book_dir_abs.join(&target_filename);
        fs::copy(new_format_file, &dest_file_abs)?;

        let dest_file_rel = dest_file_abs
            .strip_prefix(&self.library_path)
            .unwrap_or(&dest_file_abs)
            .to_string_lossy()
            .to_string();

        let file_size = fs::metadata(&dest_file_abs).map_or(0, |m| m.len());

        // Supprimer l'ancien fichier du même format si son chemin différait
        for old in book
            .formats
            .iter()
            .filter(|f| f.format.eq_ignore_ascii_case(&ext))
        {
            if old.filepath != dest_file_rel {
                if let Some(old_abs) = Self::resolve_within_root(&self.library_path, &old.filepath)
                {
                    if old_abs.exists() && old_abs != dest_file_abs {
                        let _ = fs::remove_file(old_abs);
                    }
                }
            }
        }

        book.formats
            .retain(|f| !f.format.eq_ignore_ascii_case(&ext));
        let fmt = BookFormat::new(ext, target_filename, dest_file_rel, file_size);
        book.add_format(fmt);
        book.added_at = Utc::now().to_rfc3339();

        let saved = self.book_repo.save(&book)?;

        self.record_sync_action(vellum_domain::SyncAction::BookCreated {
            book: saved.clone(),
            formats: saved.formats.clone(),
            tags: saved.tags.clone(),
        });

        Ok(saved)
    }

    pub fn remove_format_from_book(
        &self,
        book_id: &str,
        format_str: &str,
        delete_file: bool,
    ) -> VellumResult<Book> {
        let mut book = self
            .book_repo
            .find_by_id(book_id)?
            .ok_or_else(|| VellumError::BookNotFound(book_id.to_string()))?;

        if let Some(pos) = book
            .formats
            .iter()
            .position(|f| f.format.eq_ignore_ascii_case(format_str))
        {
            let removed = book.formats.remove(pos);
            if delete_file {
                if let Some(file_path) =
                    Self::resolve_within_root(&self.library_path, &removed.filepath)
                {
                    if file_path.exists() {
                        let _ = fs::remove_file(file_path);
                    }
                }
            }
        }

        let saved = self.book_repo.save(&book)?;

        self.record_sync_action(vellum_domain::SyncAction::BookUpdated {
            book: saved.clone(),
            tags: saved.tags.clone(),
        });

        Ok(saved)
    }

    pub fn update_reading_progress(
        &self,
        book_id: &str,
        chapter: i32,
        total: i32,
        percent: f64,
        finished: bool,
    ) -> VellumResult<Book> {
        let mut book = self
            .book_repo
            .find_by_id(book_id)?
            .ok_or_else(|| VellumError::BookNotFound(book_id.to_string()))?;

        book.current_chapter_index = chapter;
        book.total_chapters = total;
        book.progress_percent = percent.clamp(0.0, 100.0);
        book.is_finished = finished;
        book.last_read_at = Some(Utc::now().to_rfc3339());

        let saved = self.book_repo.save(&book)?;

        self.record_sync_action(vellum_domain::SyncAction::ProgressUpdated {
            book_id: saved.id.clone(),
            progress_percent: saved.progress_percent,
            current_chapter_index: saved.current_chapter_index,
            total_chapters: saved.total_chapters,
            last_read_at: saved.last_read_at.clone().unwrap_or_default(),
            is_finished: saved.is_finished,
        });

        if let Some(ref client) = self.remote_client {
            let client = client.clone();
            let bid = saved.id.clone();
            let ch = saved.current_chapter_index.max(0) as usize;
            let pct = saved.progress_percent;
            std::thread::spawn(move || {
                let _ = client.push_progress(&bid, ch, pct);
            });
        }

        Ok(saved)
    }

    pub fn get_reading_stats(&self) -> VellumResult<ReadingStats> {
        let all_books = self.book_repo.find_all()?;
        let total = all_books.len();
        let finished = all_books.iter().filter(|b| b.is_finished).count();
        let in_progress = all_books
            .iter()
            .filter(|b| b.progress_percent > 0.0 && !b.is_finished)
            .count();
        let favorite_books = all_books
            .iter()
            .filter(|b| {
                b.rating.unwrap_or(0) >= 4
                    || b.tags.iter().any(|t| {
                        let n = t.name.to_lowercase();
                        n.contains("coup de c") || n.contains("favori")
                    })
            })
            .count();

        let mut total_reading_hours = 0.0;
        let mut activity_by_day: HashMap<String, usize> = HashMap::new();

        for b in &all_books {
            let book_hours = if b.is_finished {
                6.0
            } else {
                (b.progress_percent / 100.0) * 6.0
            };
            total_reading_hours += book_hours;

            if let Some(ref date_str) = b.last_read_at {
                if date_str.len() >= 10 {
                    let day = &date_str[..10];
                    *activity_by_day.entry(day.to_string()).or_insert(0) += 1;
                }
            } else if b.added_at.len() >= 10 {
                let day = &b.added_at[..10];
                *activity_by_day.entry(day.to_string()).or_insert(0) += 1;
            }
        }

        let tag_distribution = self.get_tags_with_counts()?;

        let mut recently_read: Vec<Book> = all_books
            .into_iter()
            .filter(|b| b.last_read_at.is_some())
            .collect();
        recently_read.sort_by(|a, b| b.last_read_at.cmp(&a.last_read_at));
        recently_read.truncate(5);

        Ok(ReadingStats {
            total_books: total,
            finished_books: finished,
            in_progress_books: in_progress,
            favorite_books,
            total_reading_hours: (total_reading_hours * 10.0).round() / 10.0,
            tag_distribution,
            recently_read,
            activity_by_day,
        })
    }

    pub fn get_file_for_format(&self, format: &BookFormat) -> PathBuf {
        Self::resolve_within_root(&self.library_path, &format.filepath).unwrap_or_else(|| {
            self.library_path
                .join(Self::sanitize_filename(&format.filename))
        })
    }

    pub fn get_cover_file(&self, book: &Book) -> Option<PathBuf> {
        book.cover_path
            .as_deref()
            .and_then(|rel| Self::resolve_within_root(&self.library_path, rel))
            .filter(|p| p.exists())
    }

    /// Extrait la couverture depuis le fichier ebook local pour tout livre dont la couverture
    /// est absente du disque (par exemple après une synchronisation cloud où `cover.jpg` manquait).
    /// Retourne le nombre de couvertures restaurées.
    pub fn repair_missing_covers(&self) -> usize {
        let Ok(books) = self.book_repo.find_all() else {
            return 0;
        };
        let mut repaired = 0usize;

        for mut book in books {
            if self.get_cover_file(&book).is_some() {
                continue;
            }
            let Some(fmt) = book.formats.iter().find(|f| {
                Self::resolve_within_root(&self.library_path, &f.filepath)
                    .is_some_and(|p| p.exists())
            }) else {
                continue;
            };
            let Some(source_file) = Self::resolve_within_root(&self.library_path, &fmt.filepath)
            else {
                continue;
            };
            let Ok(Some(cover_data)) = self.metadata_service.extract_cover(&source_file) else {
                continue;
            };
            if cover_data.is_empty() {
                continue;
            }

            let target_rel = match book.cover_path.as_deref() {
                Some(rel) if !rel.trim().is_empty() => rel.to_string(),
                _ => {
                    let Some(parent_rel) = Path::new(&fmt.filepath).parent() else {
                        continue;
                    };
                    parent_rel.join("cover.jpg").to_string_lossy().to_string()
                }
            };
            let Some(target_abs) = Self::resolve_within_root(&self.library_path, &target_rel)
            else {
                continue;
            };
            if let Some(parent) = target_abs.parent() {
                if fs::create_dir_all(parent).is_err() {
                    continue;
                }
            }
            if fs::write(&target_abs, &cover_data).is_err() {
                continue;
            }
            if book.cover_path.as_deref() != Some(&target_rel) {
                book.cover_path = Some(target_rel);
                if let Err(e) = self.book_repo.save(&book) {
                    tracing::warn!(
                        "Couverture restaurée mais non enregistrée en base pour '{}': {e}",
                        book.title
                    );
                }
            }
            repaired += 1;
        }

        if repaired > 0 {
            tracing::info!("Couvertures restaurées depuis les fichiers locaux : {repaired}");
        }
        repaired
    }
}
