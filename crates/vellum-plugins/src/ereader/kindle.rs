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
                        let size = entry.metadata().map_or(0, |m| m.len());

                        out.push(DeviceBookInfo {
                            title: stem,
                            author: "Inconnu".to_string(),
                            filename: fname.to_string(),
                            relative_path: rel,
                            file_size: size,
                            format: ext,
                            progress_percent: None,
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

/// Byte range `[start, end)` of record 0's EXTH block, and its record count.
fn exth_block(data: &[u8]) -> Option<(usize, usize, usize)> {
    let be32 = |at: usize| -> Option<usize> {
        let b = data.get(at..at + 4)?;
        Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    if data.len() < 86 || u16::from_be_bytes([data[76], data[77]]) == 0 {
        return None;
    }
    let rec0 = be32(78)?;
    let mobi_header_len = be32(rec0 + 20)?;
    if be32(rec0 + 128)? & 0x40 == 0 {
        return None;
    }
    let exth = rec0 + 16 + mobi_header_len;
    if data.get(exth..exth + 4)? != b"EXTH" {
        return None;
    }
    let end = (exth + be32(exth + 4)?).min(data.len());
    Some((exth + 12, end, be32(exth + 8)?))
}

/// Rewrites the 4-byte CDE type (EXTH 501) in place; returns false when the file has none.
fn set_kindle_cde_type(data: &mut [u8], cde_type: [u8; 4]) -> bool {
    let Some((mut pos, end, count)) = exth_block(data) else {
        return false;
    };
    for _ in 0..count {
        if pos + 8 > end {
            break;
        }
        let tag = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
        let len = u32::from_be_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]])
            as usize;
        if len < 8 || pos + len > end {
            break;
        }
        if tag == 501 && len == 12 {
            data[pos + 8..pos + 12].copy_from_slice(&cde_type);
            return true;
        }
        pos += len;
    }
    false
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
    if data.len() < 86 {
        return None;
    }
    let num_records = u16::from_be_bytes([data[76], data[77]]) as usize;
    if num_records == 0 || data.len() < 78 + 8 {
        return None;
    }
    let rec0 = u32::from_be_bytes([data[78], data[79], data[80], data[81]]) as usize;
    if rec0 + 132 > data.len() {
        return None;
    }
    let mobi_header_len = u32::from_be_bytes([
        data[rec0 + 20],
        data[rec0 + 21],
        data[rec0 + 22],
        data[rec0 + 23],
    ]) as usize;
    let exth_flags = u32::from_be_bytes([
        data[rec0 + 128],
        data[rec0 + 129],
        data[rec0 + 130],
        data[rec0 + 131],
    ]);
    if (exth_flags & 0x40) == 0 {
        return None;
    }
    let exth_offset = rec0 + 16 + mobi_header_len;
    if exth_offset + 12 > data.len() || &data[exth_offset..exth_offset + 4] != b"EXTH" {
        return None;
    }
    let exth_len = u32::from_be_bytes([
        data[exth_offset + 4],
        data[exth_offset + 5],
        data[exth_offset + 6],
        data[exth_offset + 7],
    ]) as usize;
    let exth_count = u32::from_be_bytes([
        data[exth_offset + 8],
        data[exth_offset + 9],
        data[exth_offset + 10],
        data[exth_offset + 11],
    ]) as usize;

    let mut pos = exth_offset + 12;
    let exth_end = (exth_offset + exth_len).min(data.len());
    let mut asin: Option<String> = None;
    let mut cde_type: Option<String> = None;

    for _ in 0..exth_count {
        if pos + 8 > exth_end {
            break;
        }
        let tag = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
        let len = u32::from_be_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]])
            as usize;
        if len < 8 || pos + len > exth_end {
            break;
        }
        let val = String::from_utf8_lossy(&data[pos + 8..pos + len])
            .trim_matches('\0')
            .trim()
            .to_string();
        match tag {
            113 if !val.is_empty() => asin = Some(val),
            501 if !val.is_empty() => cde_type = Some(val),
            _ => {}
        }
        pos += len;
    }

    asin.map(|a| (a, cde_type.unwrap_or_else(|| "EBOK".to_string())))
}

#[cfg(test)]
mod cde_type_tests {
    use super::*;

    /// Minimal `PalmDB` with record 0 holding a MOBI header and an `EXTH` with 113 and 501.
    fn sample_book(cde: [u8; 4]) -> Vec<u8> {
        let mut data = vec![0u8; 78];
        data[76..78].copy_from_slice(&1u16.to_be_bytes());
        let rec0 = 86u32;
        data.extend_from_slice(&rec0.to_be_bytes());
        data.extend_from_slice(&[0; 4]);
        let mut header = vec![0u8; 16 + 232];
        header[16..20].copy_from_slice(b"MOBI");
        header[20..24].copy_from_slice(&232u32.to_be_bytes());
        header[128..132].copy_from_slice(&0x40u32.to_be_bytes());
        data.extend_from_slice(&header);
        let records: [(u32, &[u8]); 2] = [(113, b"uuid-1"), (501, &cde)];
        let body: Vec<u8> = records
            .iter()
            .flat_map(|(tag, val)| {
                let mut r = tag.to_be_bytes().to_vec();
                r.extend_from_slice(&(8 + val.len() as u32).to_be_bytes());
                r.extend_from_slice(val);
                r
            })
            .collect();
        data.extend_from_slice(b"EXTH");
        data.extend_from_slice(&(12 + body.len() as u32).to_be_bytes());
        data.extend_from_slice(&2u32.to_be_bytes());
        data.extend_from_slice(&body);
        data
    }

    #[test]
    fn cde_type_is_rewritten_in_place() {
        let mut data = sample_book(*b"EBOK");
        let len = data.len();
        assert!(set_kindle_cde_type(&mut data, *b"PDOC"));
        assert_eq!(data.len(), len);
        assert_eq!(
            kindle_thumbnail_filename(&data, "x"),
            "thumbnail_uuid-1_PDOC_portrait.jpg"
        );
        assert!(!set_kindle_cde_type(&mut [0u8; 10], *b"PDOC"));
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
