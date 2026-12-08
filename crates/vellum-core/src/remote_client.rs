use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::blocking::{Client, RequestBuilder};
use vellum_domain::{Book, BookFormat, Tag, VellumError, VellumResult};

use crate::opds_server::BookDto;
use crate::BookService;

/// Client HTTP pour connecter `vellum-ui` / `vellum-core` à un serveur `vellum serve` distant.
#[derive(Clone)]
pub struct RemoteServerClient {
    base_url: String,
    token: Option<String>,
    http: Client,
}

impl RemoteServerClient {
    pub fn new(base_url: impl Into<String>, token: Option<String>) -> VellumResult<Self> {
        let base = base_url.into().trim().trim_end_matches('/').to_string();
        if base.is_empty() {
            return Err(VellumError::InvalidArgument(
                "L'URL du serveur Vellum est vide".to_string(),
            ));
        }
        let http = Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| VellumError::System(e.to_string()))?;
        Ok(Self {
            base_url: base,
            token: token
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty()),
            http,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    fn apply_auth(&self, req: RequestBuilder) -> RequestBuilder {
        if let Some(ref tok) = self.token {
            req.bearer_auth(tok)
        } else {
            req
        }
    }

    pub fn test_health(&self) -> VellumResult<()> {
        let url = format!("{}/api/v1/health", self.base_url);
        let resp = self
            .apply_auth(self.http.get(&url))
            .send()
            .map_err(|e| VellumError::System(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(VellumError::System(format!(
                "Serveur HTTP {} sur {url}",
                resp.status()
            )));
        }
        Ok(())
    }

    pub fn fetch_books(&self) -> VellumResult<Vec<BookDto>> {
        let url = format!("{}/api/books", self.base_url);
        let resp = self
            .apply_auth(self.http.get(&url))
            .send()
            .map_err(|e| VellumError::System(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(VellumError::System(format!(
                "Erreur API /api/books: HTTP {}",
                resp.status()
            )));
        }
        resp.json::<Vec<BookDto>>()
            .map_err(|e| VellumError::System(format!("JSON invalide depuis /api/books: {e}")))
    }

    pub fn download_book_format(
        &self,
        book_id: &str,
        format: &str,
        dest_path: &Path,
    ) -> VellumResult<()> {
        let url = format!(
            "{}/api/books/{}/download/{}",
            self.base_url,
            url::form_urlencoded::byte_serialize(book_id.as_bytes()).collect::<String>(),
            url::form_urlencoded::byte_serialize(format.as_bytes()).collect::<String>(),
        );
        let resp = self
            .apply_auth(self.http.get(&url))
            .send()
            .map_err(|e| VellumError::System(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(VellumError::System(format!(
                "Téléchargement impossible ({}): HTTP {}",
                format,
                resp.status()
            )));
        }
        let bytes = resp
            .bytes()
            .map_err(|e| VellumError::System(e.to_string()))?;
        if let Some(parent) = dest_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(dest_path, &bytes)?;
        Ok(())
    }

    pub fn download_cover(&self, book_id: &str, dest_path: &Path) -> VellumResult<bool> {
        let url = format!(
            "{}/api/books/{}/cover",
            self.base_url,
            url::form_urlencoded::byte_serialize(book_id.as_bytes()).collect::<String>()
        );
        let resp = self
            .apply_auth(self.http.get(&url))
            .send()
            .map_err(|e| VellumError::System(e.to_string()))?;
        if !resp.status().is_success() {
            return Ok(false);
        }
        let bytes = resp
            .bytes()
            .map_err(|e| VellumError::System(e.to_string()))?;
        if bytes.is_empty() {
            return Ok(false);
        }
        if let Some(parent) = dest_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(dest_path, &bytes)?;
        Ok(true)
    }

    pub fn push_progress(
        &self,
        book_id: &str,
        chapter_index: usize,
        percentage: f64,
    ) -> VellumResult<()> {
        let url = format!(
            "{}/api/books/{}/progress",
            self.base_url,
            url::form_urlencoded::byte_serialize(book_id.as_bytes()).collect::<String>()
        );
        let body = serde_json::json!({
            "chapter_index": chapter_index,
            "percentage": percentage,
        });
        let resp = self
            .apply_auth(self.http.post(&url).json(&body))
            .send()
            .map_err(|e| VellumError::System(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(VellumError::System(format!(
                "Erreur synchronisation progression: HTTP {}",
                resp.status()
            )));
        }
        Ok(())
    }

    pub fn upload_book_file(&self, file_path: &Path, filename: &str) -> VellumResult<BookDto> {
        let bytes = fs::read(file_path)?;
        let encoded_name: String =
            url::form_urlencoded::byte_serialize(filename.as_bytes()).collect();
        let url = format!("{}/api/books/upload?filename={encoded_name}", self.base_url);
        let resp = self
            .apply_auth(self.http.post(&url).body(bytes))
            .send()
            .map_err(|e| VellumError::System(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(VellumError::System(format!(
                "Échec upload ({filename}): HTTP {}",
                resp.status()
            )));
        }
        resp.json::<BookDto>()
            .map_err(|e| VellumError::System(format!("Réponse upload invalide: {e}")))
    }

    /// Envoie les livres locaux (absents sur le serveur) vers le serveur Vellum via `/api/books/upload`.
    pub fn upload_local_library(&self, book_service: &BookService) -> VellumResult<(usize, usize)> {
        let remote_books = self.fetch_books()?;
        let mut existing_keys: std::collections::HashSet<(String, String)> =
            std::collections::HashSet::with_capacity(remote_books.len());
        for rb in remote_books {
            existing_keys.insert((
                rb.title.trim().to_lowercase(),
                rb.author.trim().to_lowercase(),
            ));
        }

        let local_books = book_service.get_books(None, None)?;
        let lib_path = book_service.library_path();
        let mut uploaded = 0usize;
        let mut skipped = 0usize;

        for b in local_books {
            let key = (
                b.title.trim().to_lowercase(),
                b.author.trim().to_lowercase(),
            );
            if existing_keys.contains(&key) {
                skipped += 1;
                continue;
            }
            let Some(fmt) = b.formats.first() else {
                skipped += 1;
                continue;
            };
            let raw_path = Path::new(&fmt.filepath);
            if raw_path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                skipped += 1;
                continue;
            }
            let abs_path = lib_path.join(raw_path);
            if !abs_path.exists() {
                skipped += 1;
                continue;
            }
            if self.upload_book_file(&abs_path, &fmt.filename).is_ok() {
                existing_keys.insert(key);
                uploaded += 1;
            } else {
                skipped += 1;
            }
        }

        Ok((uploaded, skipped))
    }

    /// Synchronise le catalogue du serveur distant dans la base locale (et télécharge les couvertures manquantes).
    pub fn sync_catalog_to_local(&self, book_service: &BookService) -> VellumResult<usize> {
        let dtos = self.fetch_books()?;
        let lib_path = book_service.library_path();
        let covers_dir = lib_path.join("remote_covers");
        let _ = fs::create_dir_all(&covers_dir);

        let mut books = Vec::with_capacity(dtos.len());
        for dto in dtos {
            let safe_id = BookService::sanitize_filename(&dto.id);
            let mut b = Book::new(&dto.title, &dto.author);
            b.id.clone_from(&dto.id);
            b.series = dto.series;
            b.series_index = dto.series_index;
            b.publisher = dto.publisher;
            b.publish_date = dto.publish_date;
            b.description = dto.description;
            b.language = dto.language;
            b.progress_percent = dto.progress_percent;
            b.is_finished = dto.is_finished;
            b.added_at = dto.added_at;

            for t in dto.tags {
                let trimmed = t.trim();
                if !trimmed.is_empty() {
                    let tag = Tag::new(trimmed);
                    let _ = book_service.tag_repo().save(&tag);
                    b.add_tag(tag);
                }
            }

            for fmt in dto.formats {
                let safe_fn = BookService::sanitize_filename(&fmt.filename);
                let rel_path = PathBuf::from("remote")
                    .join(&safe_id)
                    .join(&safe_fn)
                    .to_string_lossy()
                    .to_string();
                b.add_format(BookFormat::new(fmt.format, safe_fn, rel_path, fmt.filesize));
            }

            if dto.has_cover {
                let cover_rel = PathBuf::from("remote_covers")
                    .join(format!("{safe_id}.jpg"))
                    .to_string_lossy()
                    .to_string();
                let cover_abs = lib_path.join(&cover_rel);
                if !cover_abs.exists() {
                    let _ = self.download_cover(&dto.id, &cover_abs);
                }
                if cover_abs.exists() {
                    b.cover_path = Some(cover_rel);
                }
            }

            books.push(b);
        }

        let count = books.len();
        book_service.book_repo().save_batch(&books)?;
        Ok(count)
    }
}
