use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use vellum_domain::{
    Book, ConfigField, DeviceAnnotation, DeviceBookInfo, DeviceKind, DeviceReadingProgress,
    DeviceSyncPlugin, PluginDescriptor, PluginType, TestResult, VellumError, VellumPlugin,
    VellumResult,
};

use super::clippings;
use super::kindle_mtp;

pub struct KindleSyncPlugin {
    descriptor: PluginDescriptor,
}

impl Default for KindleSyncPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl KindleSyncPlugin {
    pub fn new() -> Self {
        let descriptor = PluginDescriptor {
            id: "device.kindle".to_string(),
            name: "Amazon Kindle Sync (Import & Export)".to_string(),
            description: "Synchronisation complète avec les liseuses Amazon Kindle : import/export de livres (AZW3, MOBI, PDF), génération des vignettes de couvertures et synchronisation des surlignages/notes (My Clippings).".to_string(),
            version: "1.0.0".to_string(),
            plugin_type: PluginType::Device,
            external: false,
            command: None,
            supported_extensions: vec![
                "azw3".to_string(),
                "mobi".to_string(),
                "pdf".to_string(),
                "txt".to_string(),
                "prc".to_string(),
                "kfx".to_string(),
            ],
            source_format: None,
            target_format: Some("azw3".to_string()),
            config_schema: vec![
                ConfigField::new(
                    "customMountPath",
                    "Point de montage personnalisé",
                    "string",
                    Value::String(String::new()),
                    "Chemin vers la liseuse si non détectée automatiquement (ex: /Volumes/Kindle)",
                ),
                ConfigField::new(
                    "targetDirectory",
                    "Dossier de stockage sur le Kindle",
                    "string",
                    Value::String("documents".to_string()),
                    "Dossier où placer les livres sur la liseuse (par défaut: documents)",
                ),
                ConfigField::new(
                    "namingTemplate",
                    "Gabarit de nommage des fichiers",
                    "string",
                    Value::String("{author_initial}/{author}/{title}".to_string()),
                    "Modèle utilisé pour nommer les dossiers et fichiers sur le Kindle (par défaut: {author_initial}/{author}/{title})",
                ),
                ConfigField::new(
                    "generateThumbnails",
                    "Générer les vignettes de couverture",
                    "boolean",
                    Value::Bool(true),
                    "Injecte les miniatures dans system/thumbnails pour affichage sur l'écran d'accueil du Kindle",
                ),
                ConfigField::new(
                    "documentType",
                    "Type de document Kindle",
                    "select",
                    Value::String("auto".to_string()),
                    "auto : document personnel (PDOC) sur les Kindle MTP récentes, qui fabriquent alors la couverture à partir du livre, livre (EBOK) sinon ; EBOK : rangé dans Livres, couverture via system/thumbnails ; PDOC : document personnel",
                )
                .with_options(vec!["auto", "EBOK", "PDOC"]),
            ],
        };

        Self { descriptor }
    }
}

impl VellumPlugin for KindleSyncPlugin {
    fn descriptor(&self) -> &PluginDescriptor {
        &self.descriptor
    }

    fn test_configuration(&self, config: &HashMap<String, Value>) -> TestResult {
        let custom = config
            .get("customMountPath")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(Path::new);

        if let Some(mount) = self.detect_device(custom) {
            TestResult::ok(format!(
                "Liseuse Amazon Kindle détectée avec succès sur: {}",
                mount.display()
            ))
        } else {
            TestResult::error(
                "Aucune liseuse Kindle détectée. Vérifiez la connexion USB ou spécifiez le point de montage.",
            )
        }
    }
}

impl DeviceSyncPlugin for KindleSyncPlugin {
    fn device_kind(&self) -> DeviceKind {
        DeviceKind::Kindle
    }

    fn default_mount_paths(&self) -> Vec<PathBuf> {
        let mut paths = vec![
            PathBuf::from("/Volumes/Kindle"),
            PathBuf::from("/media/Kindle"),
        ];

        // macOS: scan /Volumes for any Kindle volume (e.g. "Kindle Scribe", "KINDLE")
        if let Ok(entries) = std::fs::read_dir("/Volumes") {
            for entry in entries.flatten() {
                let p = entry.path();
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if name.contains("kindle") && !paths.contains(&p) {
                    paths.push(p);
                }
            }
        }

        // Linux dynamic mounts
        if let Ok(user) = std::env::var("USER") {
            paths.push(PathBuf::from(format!("/media/{user}/Kindle")));
            paths.push(PathBuf::from(format!("/run/media/{user}/Kindle")));
        }

        // Windows drives
        for drive in ['D', 'E', 'F', 'G', 'H', 'I'] {
            paths.push(PathBuf::from(format!("{drive}:\\")));
        }

        paths
    }

    fn detect_device(&self, custom_mount: Option<&Path>) -> Option<PathBuf> {
        if let Some(custom) = custom_mount {
            if custom.exists()
                && (custom.join("documents").exists() || custom.join("system").exists())
            {
                return Some(custom.to_path_buf());
            }
        }

        self.default_mount_paths()
            .into_iter()
            .find(|p| p.exists() && p.join("documents").exists())
            .or_else(|| {
                if kindle_mtp::is_kindle_usb_connected() {
                    Some(PathBuf::from(kindle_mtp::MTP_SENTINEL))
                } else {
                    None
                }
            })
    }

    fn list_books(&self, mount_point: &Path) -> VellumResult<Vec<DeviceBookInfo>> {
        if kindle_mtp::is_mtp_mount(mount_point) {
            return kindle_mtp::list_mtp_books();
        }
        let mut books = Vec::new();
        let docs_dir = mount_point.join("documents");

        if docs_dir.exists() {
            self.scan_documents_dir(&docs_dir, mount_point, &mut books)?;
        }

        Ok(books)
    }

    fn export_book(
        &self,
        book: &Book,
        source_file: &Path,
        mount_point: &Path,
        config: &HashMap<String, Value>,
    ) -> VellumResult<PathBuf> {
        let target_dir_name = config
            .get("targetDirectory")
            .and_then(|v| v.as_str())
            .unwrap_or("documents");

        let gen_thumbnails = config
            .get("generateThumbnails")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);

        let template_str = config
            .get("namingTemplate")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("{author_initial}/{author}/{title}");

        let resolved_cover: Option<PathBuf> = config
            .get("resolvedCoverPath")
            .and_then(|v| v.as_str())
            .map(PathBuf::from)
            .filter(|p| p.exists())
            .or_else(|| {
                book.cover_path
                    .as_deref()
                    .map(PathBuf::from)
                    .filter(|p| p.exists())
            });

        let is_mtp = kindle_mtp::is_mtp_mount(mount_point);
        let mut bytes = std::fs::read(source_file)
            .map_err(|e| VellumError::Plugin(format!("Erreur lecture fichier source: {e}")))?;
        set_kindle_cde_type(&mut bytes, wanted_cde_type(config, is_mtp));

        if is_mtp {
            return kindle_mtp::export_mtp_book(
                book,
                source_file,
                bytes,
                target_dir_name,
                template_str,
                if gen_thumbnails {
                    resolved_cover.as_deref()
                } else {
                    None
                },
            );
        }

        let src_ext = source_file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("mobi")
            .to_lowercase();

        let relative_dest =
            vellum_domain::NamingTemplate::format_filename(book, template_str, &src_ext);
        let dest_file = mount_point.join(target_dir_name).join(relative_dest);

        if let Some(parent) = dest_file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                VellumError::Plugin(format!(
                    "Impossible de créer le dossier cible sur le Kindle: {e}"
                ))
            })?;
        }

        std::fs::write(&dest_file, &bytes).map_err(|e| {
            VellumError::Plugin(format!("Erreur lors de la copie sur le Kindle: {e}"))
        })?;

        // Optional Kindle cover thumbnail generation
        if gen_thumbnails {
            if let Some(ref cov_path) = resolved_cover {
                if let Some(jpeg_bytes) = encode_kindle_thumbnail_jpeg(cov_path) {
                    let thumbs_dir = mount_point.join("system").join("thumbnails");
                    let _ = std::fs::create_dir_all(&thumbs_dir);

                    let thumb_name = kindle_thumbnail_filename(&bytes, &book.id);
                    let thumb_dest = thumbs_dir.join(thumb_name);
                    if let Err(e) = std::fs::write(&thumb_dest, jpeg_bytes) {
                        tracing::warn!(
                            "Miniature Kindle non écrite ({}): {e}",
                            thumb_dest.display()
                        );
                    }
                }
            }
        }

        Ok(dest_file)
    }

    fn get_reading_progress(&self, mount_point: &Path) -> VellumResult<Vec<DeviceReadingProgress>> {
        // Kindle does not store reading progress in a simple sqlite DB like Kobo,
        // but recent positions are reflected in My Clippings or .sdr sidecar files.
        let content = if kindle_mtp::is_mtp_mount(mount_point) {
            match kindle_mtp::read_mtp_clippings()? {
                Some(c) => c,
                None => return Ok(Vec::new()),
            }
        } else {
            let clippings_file = mount_point.join("documents").join("My Clippings.txt");
            if !clippings_file.exists() {
                return Ok(Vec::new());
            }
            std::fs::read_to_string(&clippings_file).unwrap_or_default()
        };
        let annotations = clippings::parse_kindle_clippings(&content);

        let mut map: HashMap<String, (Option<String>, Option<chrono::DateTime<chrono::Utc>>)> =
            HashMap::new();
        for ann in annotations {
            let entry = map
                .entry(ann.book_title.clone())
                .or_insert((ann.book_author, ann.created_at));
            if ann.created_at.is_some() && ann.created_at > entry.1 {
                entry.1 = ann.created_at;
            }
        }

        let mut list = Vec::new();
        for (title, (author, last_read)) in map {
            list.push(DeviceReadingProgress {
                book_title: title,
                book_author: author,
                file_path: None,
                progress_percent: 50.0, // Indication that book is being read
                last_read,
                is_finished: false,
            });
        }

        Ok(list)
    }

    fn get_annotations(&self, mount_point: &Path) -> VellumResult<Vec<DeviceAnnotation>> {
        let content = if kindle_mtp::is_mtp_mount(mount_point) {
            match kindle_mtp::read_mtp_clippings()? {
                Some(c) => c,
                None => return Ok(Vec::new()),
            }
        } else {
            let clippings_file = mount_point.join("documents").join("My Clippings.txt");
            if !clippings_file.exists() {
                return Ok(Vec::new());
            }
            std::fs::read_to_string(&clippings_file)
                .map_err(|e| VellumError::Plugin(format!("Erreur lecture My Clippings.txt: {e}")))?
        };

        Ok(clippings::parse_kindle_clippings(&content))
    }

    fn delete_book(&self, mount_point: &Path, relative_path: &Path) -> VellumResult<()> {
        if kindle_mtp::is_mtp_mount(mount_point) {
            return kindle_mtp::delete_mtp_book(relative_path);
        }
        let target = vellum_domain::plugin::resolve_device_book_path(mount_point, relative_path)?;
        std::fs::remove_file(&target).map_err(|e| {
            VellumError::Plugin(format!("Impossible de supprimer {}: {e}", target.display()))
        })
    }
}

impl KindleSyncPlugin {
    fn scan_documents_dir(
        &self,
        dir: &Path,
        mount: &Path,
        out: &mut Vec<DeviceBookInfo>,
    ) -> VellumResult<()> {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                let p = entry.path();
                if ft.is_dir() {
                    let dir_name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    // Skip hidden dirs and sidecar annotation folders (.sdr)
                    if !dir_name.starts_with('.')
                        && !std::path::Path::new(dir_name)
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("sdr"))
                    {
                        let _ = self.scan_documents_dir(&p, mount, out);
                    }
                } else if ft.is_file() {
                    let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if fname.starts_with("._")
                        || fname.eq_ignore_ascii_case("My Clippings.txt")
                        || fname.to_lowercase().starts_with("my clippings")
                    {
                        continue;
                    }

                    let ext = p
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_lowercase();
                    if matches!(
                        ext.as_str(),
                        "azw3" | "mobi" | "pdf" | "txt" | "prc" | "kfx"
                    ) {
                        let stem = p
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("book")
                            .to_string();
                        let rel = p.strip_prefix(mount).unwrap_or(&p).to_path_buf();
                        let (size, modified_at_epoch) = entry.metadata().map_or((0, None), |m| {
                            let mtime = m
                                .modified()
                                .ok()
                                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                .map(|d| d.as_secs() as i64);
                            (m.len(), mtime)
                        });

                        out.push(DeviceBookInfo {
                            title: stem,
                            author: "Inconnu".to_string(),
                            filename: fname.to_string(),
                            relative_path: rel,
                            file_size: size,
                            format: ext,
                            progress_percent: None,
                            modified_at_epoch,
                        });
                    }
                }
            }
        }
        Ok(())
    }
}

/// Computes the exact Kindle thumbnail filename (`thumbnail_<EXTH_113>_<EXTH_501>_portrait.jpg`)
/// by reading the ASIN/`CDEKey` (`113`) and `CDEType` (`501`) from the `.azw3`/`.mobi` `EXTH` header.
pub(super) fn kindle_thumbnail_filename(book_bytes: &[u8], fallback_id: &str) -> String {
    if let Some((asin, cde_type)) = extract_kindle_cde_key(book_bytes) {
        return format!("thumbnail_{asin}_{cde_type}_portrait.jpg");
    }
    format!("thumbnail_{fallback_id}_EBOK_portrait.jpg")
}

/// CDE type to write in EXTH 501. Kindles reached over MTP do not expose `system/thumbnails`,
/// and an `EBOK` whose ASIN Amazon does not know then shows a blank cover; as a personal
/// document (`PDOC`) the Kindle builds the thumbnail itself from the embedded cover.
fn wanted_cde_type(config: &HashMap<String, Value>, is_mtp: bool) -> [u8; 4] {
    match config
        .get("documentType")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_uppercase())
        .as_deref()
    {
        Some("EBOK") => *b"EBOK",
        Some("PDOC") => *b"PDOC",
        _ if is_mtp => *b"PDOC",
        _ => *b"EBOK",
    }
}

fn be32_at(data: &[u8], at: usize) -> Option<usize> {
    let b = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

fn put32_at(data: &mut [u8], at: usize, value: usize) -> Option<()> {
    let value = u32::try_from(value).ok()?;
    data.get_mut(at..at.checked_add(4)?)?
        .copy_from_slice(&value.to_be_bytes());
    Some(())
}

fn record_count(data: &[u8]) -> usize {
    data.get(76..78)
        .map_or(0, |b| u16::from_be_bytes([b[0], b[1]]) as usize)
}

/// Byte offset of `PalmDB` record `index`.
fn record_start(data: &[u8], index: usize) -> Option<usize> {
    if index >= record_count(data) {
        return None;
    }
    be32_at(data, 78 + 8 * index)
}

/// `EXTH` block of the MOBI header held by the record starting at `rec`:
/// (`EXTH` offset, end of its declared length, declared entry count).
fn exth_block(data: &[u8], rec: usize) -> Option<(usize, usize, usize)> {
    if data.get(rec.checked_add(16)?..rec + 20)? != b"MOBI" {
        return None;
    }
    if be32_at(data, rec + 128)? & 0x40 == 0 {
        return None;
    }
    let exth = rec.checked_add(16)?.checked_add(be32_at(data, rec + 20)?)?;
    if data.get(exth..exth.checked_add(4)?)? != b"EXTH" {
        return None;
    }
    let end = exth.checked_add(be32_at(data, exth + 4)?)?.min(data.len());
    Some((exth, end, be32_at(data, exth + 8)?))
}

/// Well-formed `EXTH` entries of the header at `rec`: (tag, entry offset, entry length).
fn exth_entries(data: &[u8], rec: usize) -> Vec<(usize, usize, usize)> {
    let Some((exth, end, count)) = exth_block(data, rec) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    let mut pos = exth + 12;
    for _ in 0..count {
        let (Some(tag), Some(len)) = (be32_at(data, pos), be32_at(data, pos + 4)) else {
            break;
        };
        if len < 8 || pos + len > end {
            break;
        }
        entries.push((tag, pos, len));
        pos += len;
    }
    entries
}

/// Records holding a MOBI header: record 0, plus the KF8 header of joint MOBI6/KF8 files
/// (record index in `EXTH` 121), which recent Kindles read instead of record 0.
fn mobi_header_records(data: &[u8]) -> Vec<usize> {
    let mut records = vec![0];
    let kf8 = record_start(data, 0).and_then(|rec0| {
        let (_, pos, _) = exth_entries(data, rec0)
            .into_iter()
            .find(|&(tag, _, len)| tag == 121 && len == 12)?;
        be32_at(data, pos + 8)
    });
    if let Some(index) = kf8.filter(|&i| i > 0 && i < record_count(data)) {
        records.push(index);
    }
    records
}

/// Sets the CDE type (`EXTH` 501) in every MOBI header of the file: rewritten in place, or
/// added when missing (the Kindle otherwise treats the file as a book whose thumbnail comes
/// from Amazon). Returns false when no header could be updated.
fn set_kindle_cde_type(data: &mut Vec<u8>, cde_type: [u8; 4]) -> bool {
    let mut changed = false;
    for index in mobi_header_records(data) {
        let Some(rec) = record_start(data, index) else {
            continue;
        };
        match exth_entries(data, rec)
            .into_iter()
            .find(|&(tag, _, _)| tag == 501)
        {
            Some((_, pos, 12)) => {
                data[pos + 8..pos + 12].copy_from_slice(&cde_type);
                changed = true;
            }
            Some(_) => {}
            None => changed |= insert_cde_type(data, index, rec, cde_type).is_some(),
        }
    }
    changed
}

/// Appends a 12-byte `EXTH` 501 entry to the header of record `index` (starting at `rec`), then
/// shifts what follows: the full name offset in that record and the start of later records.
/// 12 bytes keep the `EXTH` padding to a multiple of 4 unchanged.
fn insert_cde_type(data: &mut Vec<u8>, index: usize, rec: usize, cde_type: [u8; 4]) -> Option<()> {
    let (exth, _, count) = exth_block(data, rec)?;
    let entries = exth_entries(data, rec);
    if entries.len() != count {
        return None;
    }
    let at = entries.last().map_or(exth + 12, |&(_, pos, len)| pos + len);
    let next_records: Vec<usize> = (index + 1..record_count(data))
        .map(|i| record_start(data, i))
        .collect::<Option<_>>()?;
    if next_records.iter().any(|&start| start < at) {
        return None;
    }
    let exth_len = be32_at(data, exth + 4)?;
    let name_offset = be32_at(data, rec + 84)?;

    let mut entry = Vec::with_capacity(12);
    entry.extend_from_slice(&501u32.to_be_bytes());
    entry.extend_from_slice(&12u32.to_be_bytes());
    entry.extend_from_slice(&cde_type);
    data.splice(at..at, entry);

    put32_at(data, exth + 4, exth_len + 12)?;
    put32_at(data, exth + 8, count + 1)?;
    if rec + name_offset >= at {
        put32_at(data, rec + 84, name_offset + 12)?;
    }
    for (i, start) in (index + 1..).zip(next_records) {
        put32_at(data, 78 + 8 * i, start + 12)?;
    }
    Some(())
}

/// Encodes a cover image as a Kindle-compatible portrait JPEG (max 330x500).
pub(super) fn encode_kindle_thumbnail_jpeg(cover_path: &Path) -> Option<Vec<u8>> {
    let img = image::open(cover_path).ok()?;
    let resized = img.thumbnail(330, 500);
    let mut buf = std::io::Cursor::new(Vec::new());
    resized
        .to_rgb8()
        .write_to(&mut buf, image::ImageFormat::Jpeg)
        .ok()?;
    Some(buf.into_inner())
}

fn extract_kindle_cde_key(data: &[u8]) -> Option<(String, String)> {
    let rec0 = record_start(data, 0)?;
    let mut asin: Option<String> = None;
    let mut cde_type: Option<String> = None;
    for (tag, pos, len) in exth_entries(data, rec0) {
        let val = String::from_utf8_lossy(&data[pos + 8..pos + len])
            .trim_matches('\0')
            .trim()
            .to_string();
        match tag {
            113 if !val.is_empty() => asin = Some(val),
            501 if !val.is_empty() => cde_type = Some(val),
            _ => {}
        }
    }
    asin.map(|a| (a, cde_type.unwrap_or_else(|| "EBOK".to_string())))
}

#[cfg(test)]
mod cde_type_tests {
    use super::*;

    /// Record holding a MOBI header, an `EXTH` with `entries`, then the full name `title`.
    fn mobi_record(entries: &[(u32, &[u8])], title: &str) -> Vec<u8> {
        let mut rec = vec![0u8; 16 + 232];
        rec[16..20].copy_from_slice(b"MOBI");
        rec[20..24].copy_from_slice(&232u32.to_be_bytes());
        rec[128..132].copy_from_slice(&0x40u32.to_be_bytes());
        let body: Vec<u8> = entries
            .iter()
            .flat_map(|(tag, val)| {
                let mut r = tag.to_be_bytes().to_vec();
                r.extend_from_slice(&(8 + val.len() as u32).to_be_bytes());
                r.extend_from_slice(val);
                r
            })
            .collect();
        rec.extend_from_slice(b"EXTH");
        rec.extend_from_slice(&(12 + body.len() as u32).to_be_bytes());
        rec.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        rec.extend_from_slice(&body);
        rec.resize(rec.len().next_multiple_of(4), 0);
        let name_offset = rec.len() as u32;
        rec[84..88].copy_from_slice(&name_offset.to_be_bytes());
        rec[88..92].copy_from_slice(&(title.len() as u32).to_be_bytes());
        rec.extend_from_slice(title.as_bytes());
        rec.extend_from_slice(&[0, 0]);
        rec
    }

    fn palmdb(records: &[Vec<u8>]) -> Vec<u8> {
        let mut data = vec![0u8; 78];
        data[76..78].copy_from_slice(&(records.len() as u16).to_be_bytes());
        let mut offset = 78 + 8 * records.len() as u32;
        for rec in records {
            data.extend_from_slice(&offset.to_be_bytes());
            data.extend_from_slice(&[0; 4]);
            offset += rec.len() as u32;
        }
        for rec in records {
            data.extend_from_slice(rec);
        }
        data
    }

    fn record(data: &[u8], index: usize) -> &[u8] {
        let start = record_start(data, index).unwrap();
        let end = record_start(data, index + 1).unwrap_or(data.len());
        &data[start..end]
    }

    fn full_name(data: &[u8], index: usize) -> String {
        let rec = record(data, index);
        let off = be32_at(rec, 84).unwrap();
        let len = be32_at(rec, 88).unwrap();
        String::from_utf8_lossy(&rec[off..off + len]).into_owned()
    }

    fn cde_types(data: &[u8]) -> Vec<String> {
        mobi_header_records(data)
            .into_iter()
            .filter_map(|i| {
                let rec = record_start(data, i)?;
                let (_, pos, len) = exth_entries(data, rec)
                    .into_iter()
                    .find(|&(tag, _, _)| tag == 501)?;
                Some(String::from_utf8_lossy(&data[pos + 8..pos + len]).into_owned())
            })
            .collect()
    }

    #[test]
    fn cde_type_is_rewritten_in_place() {
        let mut data = palmdb(&[mobi_record(&[(113, b"uuid-1"), (501, b"EBOK")], "Titre")]);
        let len = data.len();
        assert!(set_kindle_cde_type(&mut data, *b"PDOC"));
        assert_eq!(data.len(), len);
        assert_eq!(
            kindle_thumbnail_filename(&data, "x"),
            "thumbnail_uuid-1_PDOC_portrait.jpg"
        );
        assert!(!set_kindle_cde_type(&mut vec![0u8; 10], *b"PDOC"));
    }

    #[test]
    fn missing_cde_type_is_added_and_offsets_shifted() {
        let mut data = palmdb(&[
            mobi_record(&[(113, b"uuid-1"), (100, b"Auteur")], "Mon titre"),
            b"TEXT-RECORD".to_vec(),
        ]);
        assert!(set_kindle_cde_type(&mut data, *b"PDOC"));
        assert_eq!(cde_types(&data), ["PDOC"]);
        assert_eq!(full_name(&data, 0), "Mon titre");
        assert!(record(&data, 1).starts_with(b"TEXT-RECORD"));
        let rec0 = record_start(&data, 0).unwrap();
        assert_eq!(exth_entries(&data, rec0).len(), 3);
        assert_eq!(
            kindle_thumbnail_filename(&data, "x"),
            "thumbnail_uuid-1_PDOC_portrait.jpg"
        );
    }

    #[test]
    fn joint_mobi_kf8_file_gets_both_headers_updated() {
        // Record 0: MOBI6 header pointing (EXTH 121) to the KF8 header in record 3.
        let mut data = palmdb(&[
            mobi_record(
                &[(113, b"uuid-1"), (121, &3u32.to_be_bytes()), (501, b"EBOK")],
                "Titre",
            ),
            b"MOBI6-TEXT".to_vec(),
            b"BOUNDARY".to_vec(),
            mobi_record(&[(113, b"uuid-1")], "Titre KF8"),
            b"KF8-TEXT".to_vec(),
        ]);
        assert!(set_kindle_cde_type(&mut data, *b"PDOC"));
        assert_eq!(cde_types(&data), ["PDOC", "PDOC"]);
        assert_eq!(full_name(&data, 0), "Titre");
        assert_eq!(full_name(&data, 3), "Titre KF8");
        assert!(record(&data, 1).starts_with(b"MOBI6-TEXT"));
        assert!(record(&data, 2).starts_with(b"BOUNDARY"));
        assert!(record(&data, 4).starts_with(b"KF8-TEXT"));
    }

    #[test]
    fn malformed_headers_are_left_untouched() {
        let mut data = palmdb(&[mobi_record(&[(113, b"uuid-1")], "Titre")]);
        let rec0 = record_start(&data, 0).unwrap();
        // Declared entry count larger than the entries present.
        let exth = rec0 + 16 + 232;
        data[exth + 8..exth + 12].copy_from_slice(&5u32.to_be_bytes());
        let before = data.clone();
        assert!(!set_kindle_cde_type(&mut data, *b"PDOC"));
        assert_eq!(data, before);

        let mut truncated = palmdb(&[mobi_record(&[(501, b"EBOK")], "Titre")]);
        truncated.truncate(rec0 + 200);
        assert!(!set_kindle_cde_type(&mut truncated, *b"PDOC"));
    }

    #[test]
    fn document_type_defaults_to_pdoc_over_mtp_only() {
        let mut config = HashMap::new();
        assert_eq!(wanted_cde_type(&config, true), *b"PDOC");
        assert_eq!(wanted_cde_type(&config, false), *b"EBOK");
        config.insert(
            "documentType".to_string(),
            Value::String("EBOK".to_string()),
        );
        assert_eq!(wanted_cde_type(&config, true), *b"EBOK");
    }
}
