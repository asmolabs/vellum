//! EPUB 2/3 reader for the KF8 writer: container, OPF metadata, manifest, spine, table of contents and guide.

use super::html::{decode_text, parse_xml_document, prepare_xml};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;
use vellum_domain::io::ReadLimitExt;
use vellum_domain::{VellumError, VellumResult};
use zip::ZipArchive;

const OPF_NS: &str = "http://www.idpf.org/2007/opf";
const OPS_NS: &str = "http://www.idpf.org/2007/ops";
/// Total uncompressed bytes read from one archive (each entry is also capped by
/// `read_to_end_limited`): protects against zip bombs made of many large entries.
const MAX_TOTAL_READ_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Default, Clone)]
pub struct Metadata {
    pub title: String,
    pub creators: Vec<String>,
    pub language: Option<String>,
    pub publisher: Option<String>,
    pub description: Option<String>,
    pub isbn: Option<String>,
    pub uuid: Option<String>,
    pub date: Option<String>,
    pub subjects: Vec<String>,
    pub rights: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ManifestItem {
    pub id: String,
    pub path: String,
    pub media_type: String,
    pub properties: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TocEntry {
    pub title: String,
    pub path: Option<String>,
    pub fragment: Option<String>,
    pub children: Vec<TocEntry>,
}

#[derive(Debug, Clone)]
pub struct GuideRef {
    pub kind: String,
    pub title: String,
    pub path: String,
    pub fragment: Option<String>,
}

pub struct EpubBook<R: Read + Seek = File> {
    pub metadata: Metadata,
    pub manifest: Vec<ManifestItem>,
    /// Zip paths of the (X)HTML spine documents, in reading order.
    pub spine: Vec<String>,
    pub toc: Vec<TocEntry>,
    pub guide: Vec<GuideRef>,
    pub cover_image: Option<String>,
    pub page_progression_direction: Option<String>,
    /// Font files obfuscated per `META-INF/encryption.xml` (not usable as-is).
    pub encrypted: Vec<String>,
    archive: ZipArchive<R>,
    names: HashMap<String, String>,
    read_budget: u64,
}

fn zip_err(e: impl std::fmt::Display) -> VellumError {
    VellumError::Zip(e.to_string())
}

impl EpubBook<File> {
    pub fn open(path: &Path) -> VellumResult<Self> {
        Self::from_reader(File::open(path)?)
    }
}

impl<R: Read + Seek> EpubBook<R> {
    pub fn from_reader(reader: R) -> VellumResult<Self> {
        let archive = ZipArchive::new(reader).map_err(zip_err)?;
        let names = archive
            .file_names()
            .filter_map(Result::ok)
            .map(|n| (n.to_lowercase(), n.to_string()))
            .collect();
        let mut book = Self {
            metadata: Metadata::default(),
            manifest: Vec::new(),
            spine: Vec::new(),
            toc: Vec::new(),
            guide: Vec::new(),
            cover_image: None,
            page_progression_direction: None,
            encrypted: Vec::new(),
            archive,
            names,
            read_budget: MAX_TOTAL_READ_BYTES,
        };
        book.load()?;
        Ok(book)
    }

    /// Reads an archive entry (exact name first, then case-insensitive), with a size limit.
    pub fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        let name = if self.archive.index_for_name(path).is_some() {
            path.to_string()
        } else {
            self.names.get(&path.to_lowercase())?.clone()
        };
        if self.read_budget == 0 {
            tracing::warn!(
                "Entrée EPUB ignorée ({name}) : volume total décompressé trop important"
            );
            return None;
        }
        let mut entry = self.archive.by_name(&name).ok()?;
        let mut buf = Vec::new();
        match entry.read_to_end_limited(&mut buf) {
            Ok(n) => {
                self.read_budget = self.read_budget.saturating_sub(n as u64);
                Some(buf)
            }
            Err(e) => {
                tracing::warn!("Entrée EPUB ignorée ({name}) : {e}");
                None
            }
        }
    }

    pub fn item_by_path(&self, path: &str) -> Option<&ManifestItem> {
        self.manifest.iter().find(|i| i.path == path)
    }

    fn load(&mut self) -> VellumResult<()> {
        let container = self.read("META-INF/container.xml").ok_or_else(|| {
            VellumError::InvalidArgument("EPUB sans META-INF/container.xml".into())
        })?;
        let container = prepare_xml(&decode_text(&container));
        let opf_path = {
            let doc = parse_xml_document(&container).map_err(|e| {
                VellumError::InvalidArgument(format!("container.xml invalide : {e}"))
            })?;
            doc.descendants()
                .find(|n| n.has_tag_name("rootfile"))
                .and_then(|n| n.attribute("full-path"))
                .map(|p| p.trim_start_matches('/').to_string())
                .ok_or_else(|| {
                    VellumError::InvalidArgument("OPF introuvable dans container.xml".into())
                })?
        };
        let opf_raw = self
            .read(&opf_path)
            .ok_or_else(|| VellumError::InvalidArgument(format!("OPF introuvable : {opf_path}")))?;
        let opf_text = prepare_xml(&decode_text(&opf_raw));
        let opf = parse_xml_document(&opf_text)
            .map_err(|e| VellumError::InvalidArgument(format!("OPF invalide : {e}")))?;

        self.read_metadata(&opf);

        // Manifest
        for item in opf.descendants().filter(|n| n.has_tag_name("item")) {
            let (Some(id), Some(href)) = (item.attribute("id"), item.attribute("href")) else {
                continue;
            };
            let Some((path, _)) = resolve_href(&opf_path, href) else {
                continue;
            };
            self.manifest.push(ManifestItem {
                id: id.to_string(),
                path,
                media_type: item
                    .attribute("media-type")
                    .unwrap_or("")
                    .to_ascii_lowercase(),
                properties: item.attribute("properties").unwrap_or("").to_string(),
            });
        }
        let by_id: HashMap<&str, &ManifestItem> =
            self.manifest.iter().map(|i| (i.id.as_str(), i)).collect();

        // Spine
        let spine_node = opf.descendants().find(|n| n.has_tag_name("spine"));
        let mut ncx_path = None;
        if let Some(spine) = spine_node {
            self.page_progression_direction = spine
                .attribute("page-progression-direction")
                .map(str::to_string);
            ncx_path = spine
                .attribute("toc")
                .and_then(|id| by_id.get(id))
                .map(|i| i.path.clone());
            for itemref in spine.children().filter(|n| n.has_tag_name("itemref")) {
                if let Some(item) = itemref.attribute("idref").and_then(|id| by_id.get(id)) {
                    let is_html = matches!(
                        item.media_type.as_str(),
                        "application/xhtml+xml" | "text/html" | "application/x-dtbook+xml"
                    ) || item.path.to_lowercase().ends_with("html");
                    if is_html && !self.spine.contains(&item.path) {
                        self.spine.push(item.path.clone());
                    }
                }
            }
        }
        if ncx_path.is_none() {
            ncx_path = self
                .manifest
                .iter()
                .find(|i| i.media_type == "application/x-dtbncx+xml")
                .map(|i| i.path.clone());
        }
        let nav_path = self
            .manifest
            .iter()
            .find(|i| i.properties.split_whitespace().any(|p| p == "nav"))
            .map(|i| i.path.clone());

        // Cover image
        let meta_cover = opf
            .descendants()
            .find(|n| n.has_tag_name("meta") && n.attribute("name") == Some("cover"))
            .and_then(|n| n.attribute("content"))
            .map(str::to_string);
        self.cover_image = self
            .manifest
            .iter()
            .find(|i| i.properties.split_whitespace().any(|p| p == "cover-image"))
            .or_else(|| {
                meta_cover.as_deref().and_then(|c| {
                    by_id
                        .get(c)
                        .copied()
                        .or_else(|| self.manifest.iter().find(|i| i.path.ends_with(c)))
                })
            })
            .filter(|i| i.media_type.starts_with("image/"))
            .map(|i| i.path.clone());

        // Guide (EPUB 2)
        for r in opf.descendants().filter(|n| n.has_tag_name("reference")) {
            if let (Some(kind), Some(href)) = (r.attribute("type"), r.attribute("href")) {
                if let Some((path, fragment)) = resolve_href(&opf_path, href) {
                    self.guide.push(GuideRef {
                        kind: kind.to_string(),
                        title: r.attribute("title").unwrap_or(kind).to_string(),
                        path,
                        fragment,
                    });
                }
            }
        }
        drop(opf);

        if self.cover_image.is_none() {
            self.cover_image = self.guess_cover();
        }

        // Table of contents: NCX first (most widely supported), else EPUB 3 nav
        if let Some(ncx) = ncx_path {
            if let Some(raw) = self.read(&ncx) {
                self.toc = parse_ncx(&raw, &ncx);
            }
        }
        if let Some(nav) = nav_path {
            if let Some(raw) = self.read(&nav) {
                let (toc, landmarks) = parse_nav(&raw, &nav);
                if self.toc.is_empty() {
                    self.toc = toc;
                }
                if self.guide.is_empty() {
                    self.guide = landmarks;
                }
            }
        }

        // Obfuscated fonts
        if let Some(raw) = self.read("META-INF/encryption.xml") {
            let text = prepare_xml(&decode_text(&raw));
            if let Ok(doc) = parse_xml_document(&text) {
                for cr in doc
                    .descendants()
                    .filter(|n| n.has_tag_name("CipherReference"))
                {
                    if let Some((p, _)) = cr.attribute("URI").and_then(|u| resolve_href("", u)) {
                        self.encrypted.push(p);
                    }
                }
            }
        }
        Ok(())
    }

    fn read_metadata(&mut self, opf: &roxmltree::Document<'_>) {
        let Some(meta) = opf.descendants().find(|n| n.has_tag_name("metadata")) else {
            return;
        };
        let unique_id = opf.root_element().attribute("unique-identifier");
        let text = |n: roxmltree::Node<'_, '_>| -> String {
            n.descendants()
                .filter(roxmltree::Node::is_text)
                .filter_map(|t| t.text())
                .collect::<String>()
                .trim()
                .to_string()
        };
        let md = &mut self.metadata;
        for n in meta.descendants().filter(roxmltree::Node::is_element) {
            let value = text(n);
            if value.is_empty() {
                continue;
            }
            match n.tag_name().name() {
                "title" if md.title.is_empty() => md.title = value,
                "creator" => md.creators.push(value),
                "language" if md.language.is_none() => md.language = Some(value),
                "publisher" if md.publisher.is_none() => md.publisher = Some(value),
                "description" if md.description.is_none() => md.description = Some(value),
                "subject" => md.subjects.push(value),
                "rights" if md.rights.is_none() => md.rights = Some(value),
                "date" if md.date.is_none() => md.date = Some(value),
                "identifier" => {
                    let scheme = n
                        .attribute((OPF_NS, "scheme"))
                        .or_else(|| n.attribute("scheme"))
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let lower = value.to_ascii_lowercase();
                    if let Some(isbn) = lower.strip_prefix("urn:isbn:") {
                        md.isbn.get_or_insert_with(|| isbn.to_string());
                    } else if scheme == "isbn" {
                        md.isbn.get_or_insert_with(|| value.clone());
                    } else if let Some(u) = lower.strip_prefix("urn:uuid:") {
                        md.uuid.get_or_insert_with(|| u.to_string());
                    } else if scheme == "uuid"
                        || (unique_id.is_some()
                            && n.attribute("id") == unique_id
                            && md.uuid.is_none())
                    {
                        md.uuid = Some(value.clone());
                    }
                }
                _ => {}
            }
        }
    }

    fn guess_cover(&self) -> Option<String> {
        self.manifest
            .iter()
            .filter(|i| i.media_type.starts_with("image/"))
            .find(|i| {
                let lower = i.id.to_lowercase() + "/" + &i.path.to_lowercase();
                lower.contains("cover")
            })
            .map(|i| i.path.clone())
    }
}

/// Directory part of a zip path (`OEBPS/Text/a.html` → `OEBPS/Text`).
pub fn parent_dir(path: &str) -> String {
    path.rsplit_once('/')
        .map(|(d, _)| d.to_string())
        .unwrap_or_default()
}

pub fn percent_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Resolves an `href` found in the archive file `base_file` to a normalized zip path and an
/// optional fragment (`#x` alone points to `base_file`). External URLs (`http:`, `mailto:`…)
/// and data URIs yield `None`; `..` never climbs above the archive root.
pub fn resolve_href(base_file: &str, href: &str) -> Option<(String, Option<String>)> {
    let base_dir = parent_dir(base_file);
    let href = href.trim();
    if href.is_empty() {
        return None;
    }
    if let Some(colon) = href.find(':') {
        let scheme = &href[..colon];
        if !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
            && !href[..colon].contains('/')
        {
            return None;
        }
    }
    let (path_part, fragment) = match href.split_once('#') {
        Some((p, f)) => (p, Some(percent_decode(f)).filter(|f| !f.is_empty())),
        None => (href, None),
    };
    let path_part = path_part.split('?').next().unwrap_or("");
    let decoded = percent_decode(path_part);
    let joined = if decoded.is_empty() {
        base_file.to_string()
    } else if decoded.starts_with('/') {
        decoded.trim_start_matches('/').to_string()
    } else if base_dir.is_empty() {
        decoded
    } else {
        format!("{base_dir}/{decoded}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for seg in joined.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    Some((parts.join("/"), fragment))
}

fn walk_nav_points(node: roxmltree::Node<'_, '_>, base_file: &str, depth: usize) -> Vec<TocEntry> {
    let mut out = Vec::new();
    for np in node.children().filter(|n| n.has_tag_name("navPoint")) {
        let title = np
            .children()
            .find(|n| n.has_tag_name("navLabel"))
            .and_then(|l| l.descendants().find(|n| n.has_tag_name("text")))
            .map(|t| collapse_ws(&node_text(t)))
            .unwrap_or_default();
        let target = np
            .children()
            .find(|n| n.has_tag_name("content"))
            .and_then(|c| c.attribute("src"))
            .and_then(|src| resolve_href(base_file, src));
        let children = if depth < 32 {
            walk_nav_points(np, base_file, depth + 1)
        } else {
            Vec::new()
        };
        out.push(TocEntry {
            title,
            path: target.as_ref().map(|t| t.0.clone()),
            fragment: target.and_then(|t| t.1),
            children,
        });
    }
    out
}

fn walk_nav_ol(ol: roxmltree::Node<'_, '_>, base_file: &str, depth: usize) -> Vec<TocEntry> {
    let mut out = Vec::new();
    for li in ol.children().filter(|n| n.has_tag_name("li")) {
        let label = li
            .children()
            .find(|n| n.has_tag_name("a") || n.has_tag_name("span"));
        let title = label
            .map(|a| collapse_ws(&node_text(a)))
            .unwrap_or_default();
        let target = label
            .and_then(|a| a.attribute("href"))
            .and_then(|h| resolve_href(base_file, h));
        let children = match li.children().find(|n| n.has_tag_name("ol")) {
            Some(sub) if depth < 32 => walk_nav_ol(sub, base_file, depth + 1),
            _ => Vec::new(),
        };
        if title.is_empty() && target.is_none() && children.is_empty() {
            continue;
        }
        out.push(TocEntry {
            title,
            path: target.as_ref().map(|t| t.0.clone()),
            fragment: target.and_then(|t| t.1),
            children,
        });
    }
    out
}

fn parse_ncx(raw: &[u8], base_file: &str) -> Vec<TocEntry> {
    let text = prepare_xml(&decode_text(raw));
    let Ok(doc) = parse_xml_document(&text) else {
        return Vec::new();
    };
    let Some(nav_map) = doc.descendants().find(|n| n.has_tag_name("navMap")) else {
        return Vec::new();
    };
    walk_nav_points(nav_map, base_file, 0)
}

/// EPUB 3 navigation document: (`toc`, `landmarks` as guide references).
fn parse_nav(raw: &[u8], base_file: &str) -> (Vec<TocEntry>, Vec<GuideRef>) {
    let text = prepare_xml(&decode_text(raw));
    let Ok(doc) = parse_xml_document(&text) else {
        return (Vec::new(), Vec::new());
    };
    let nav_type = |n: &roxmltree::Node<'_, '_>| {
        n.attribute((OPS_NS, "type"))
            .or_else(|| n.attribute("role"))
            .unwrap_or("")
            .to_string()
    };
    let navs: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("nav"))
        .collect();
    let toc_nav = navs
        .iter()
        .find(|n| {
            nav_type(n)
                .split_whitespace()
                .any(|t| t == "toc" || t == "doc-toc")
        })
        .or_else(|| navs.first());

    let toc = toc_nav
        .and_then(|nav| nav.descendants().find(|n| n.has_tag_name("ol")))
        .map(|ol| walk_nav_ol(ol, base_file, 0))
        .unwrap_or_default();

    let mut landmarks = Vec::new();
    if let Some(lm) = navs.iter().find(|n| nav_type(n).contains("landmarks")) {
        for a in lm.descendants().filter(|n| n.has_tag_name("a")) {
            let kind = match a.attribute((OPS_NS, "type")).unwrap_or("") {
                "bodymatter" => "text",
                "toc" => "toc",
                "cover" => "cover",
                _ => continue,
            };
            if let Some((path, fragment)) =
                a.attribute("href").and_then(|h| resolve_href(base_file, h))
            {
                landmarks.push(GuideRef {
                    kind: kind.to_string(),
                    title: collapse_ws(&node_text(a)),
                    path,
                    fragment,
                });
            }
        }
    }
    (toc, landmarks)
}

/// Concatenated text nodes below `n` (`Node::text()` on an element only returns its first child).
fn node_text(n: roxmltree::Node<'_, '_>) -> String {
    n.descendants()
        .filter(roxmltree::Node::is_text)
        .filter_map(|d| d.text())
        .collect()
}

pub fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_href() {
        assert_eq!(
            resolve_href("OEBPS/Text/c.html", "../Images/a%20b.jpg"),
            Some(("OEBPS/Images/a b.jpg".to_string(), None))
        );
        assert_eq!(
            resolve_href("OEBPS/content.opf", "ch1.xhtml#note-1"),
            Some(("OEBPS/ch1.xhtml".to_string(), Some("note-1".to_string())))
        );
        assert_eq!(
            resolve_href("OEBPS/Text/c.html", "#x"),
            Some(("OEBPS/Text/c.html".to_string(), Some("x".to_string())))
        );
        assert_eq!(resolve_href("a.html", "http://example.com/a"), None);
        assert_eq!(resolve_href("", "mailto:a@b.c"), None);
        assert_eq!(
            resolve_href("", "../../etc/passwd"),
            Some(("etc/passwd".to_string(), None))
        );
    }
}
