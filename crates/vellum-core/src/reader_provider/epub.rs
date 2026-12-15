use std::collections::HashMap;
use std::fs::File;
use std::path::Path;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use regex::Regex;
use zip::ZipArchive;

use super::html::{
    extract_chapter_title, html_to_plain_text, natural_sort_key, normalize_zip_path,
    paginate_html_into_pages, replace_image_sources, sanitize_reader_html, wrap_with_reader_theme,
};
use super::{BookContentProvider, PageInfo, ReaderPage, DEFAULT_TARGET_CHARS_PER_PAGE};
use vellum_domain::io::ReadLimitExt;

pub struct EpubContentProvider {
    pages: Vec<ReaderPage>,
    toc: Vec<(usize, String)>,
    chapters: Vec<(String, String)>,
}

const MAX_EPUB_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_EPUB_TOTAL_IMAGES_BYTES: usize = 96 * 1024 * 1024;
const MAX_EPUB_CHAPTER_BYTES: u64 = 8 * 1024 * 1024;

impl EpubContentProvider {
    pub fn new(path: &Path) -> Self {
        let mut raw_chapters: Vec<(String, String)> = Vec::new();

        if let Ok(file) = File::open(path) {
            if let Ok(mut archive) = ZipArchive::new(file) {
                // 1. Extract and index all images in the EPUB as Base64 data URIs (bounded against Zip Bombs)
                let mut image_map: HashMap<String, String> = HashMap::new();
                let mut total_image_bytes: usize = 0;
                for i in 0..archive.len().min(4096) {
                    if let Ok(mut f) = archive.by_index(i) {
                        let name = f.name().map(|n| n.to_string()).unwrap_or_default();
                        let lower = name.to_lowercase();
                        let mime = if std::path::Path::new(&lower)
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
                        {
                            Some("image/png")
                        } else if std::path::Path::new(&lower)
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("jpg"))
                            || std::path::Path::new(&lower)
                                .extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("jpeg"))
                        {
                            Some("image/jpeg")
                        } else if std::path::Path::new(&lower)
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("webp"))
                        {
                            Some("image/webp")
                        } else if std::path::Path::new(&lower)
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("gif"))
                        {
                            Some("image/gif")
                        } else if std::path::Path::new(&lower)
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
                        {
                            Some("image/svg+xml")
                        } else {
                            None
                        };

                        if let Some(mime_type) = mime {
                            if total_image_bytes >= MAX_EPUB_TOTAL_IMAGES_BYTES {
                                continue;
                            }
                            let mut bytes = Vec::new();
                            if f.read_to_end_limited(&mut bytes).is_ok()
                                && !bytes.is_empty()
                                && (bytes.len() as u64) <= MAX_EPUB_IMAGE_BYTES
                            {
                                total_image_bytes = total_image_bytes.saturating_add(bytes.len());
                                let data_uri =
                                    format!("data:{};base64,{}", mime_type, BASE64.encode(&bytes));
                                image_map.insert(name.clone(), data_uri.clone());
                                image_map.insert(lower.clone(), data_uri.clone());

                                if let Some(file_name) =
                                    Path::new(&name).file_name().and_then(|fn_| fn_.to_str())
                                {
                                    image_map.insert(file_name.to_string(), data_uri.clone());
                                    image_map.insert(file_name.to_lowercase(), data_uri.clone());
                                }

                                let segments: Vec<&str> = name.split('/').collect();
                                for idx in 1..segments.len() {
                                    let subpath = segments[idx..].join("/");
                                    image_map.insert(subpath.clone(), data_uri.clone());
                                    image_map.insert(subpath.to_lowercase(), data_uri.clone());
                                }
                            }
                        }
                    }
                }

                // 2. Identify OPF package file
                let opf_path = {
                    let mut p = None;
                    if let Ok(mut container) = archive.by_name("META-INF/container.xml") {
                        let mut content = String::new();
                        if container.read_to_string_limited(&mut content).is_ok() {
                            p = container_rootfile_path(&content);
                        }
                    }
                    if p.is_none() {
                        for i in 0..archive.len() {
                            if let Ok(f) = archive.by_index(i) {
                                let name = f.name().map(|n| n.to_string()).unwrap_or_default();
                                if name.to_lowercase().ends_with(".opf") {
                                    p = Some(name);
                                    break;
                                }
                            }
                        }
                    }
                    p
                };

                // 3. Resolve chapter ordering from OPF spine
                let mut ordered_chapter_names: Vec<String> = Vec::new();
                if let Some(opf_file_name) = &opf_path {
                    if let Ok(mut opf_file) = archive.by_name(opf_file_name) {
                        let mut opf_xml = String::new();
                        if opf_file.read_to_string_limited(&mut opf_xml).is_ok() {
                            let opf_dir = Path::new(opf_file_name)
                                .parent()
                                .and_then(|p| p.to_str())
                                .unwrap_or("");

                            ordered_chapter_names = opf_spine_documents(&opf_xml, opf_dir);
                        }
                    }
                }

                // Fallback to natural alphabetical sorting if no spine was retrieved
                if ordered_chapter_names.is_empty() {
                    let mut names: Vec<String> = Vec::new();
                    for i in 0..archive.len() {
                        if let Ok(file) = archive.by_index(i) {
                            let name = file.name().map(|n| n.to_string()).unwrap_or_default();
                            let lower = name.to_lowercase();
                            if (std::path::Path::new(&lower)
                                .extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("xhtml"))
                                || std::path::Path::new(&lower)
                                    .extension()
                                    .is_some_and(|ext| ext.eq_ignore_ascii_case("html"))
                                || std::path::Path::new(&lower)
                                    .extension()
                                    .is_some_and(|ext| ext.eq_ignore_ascii_case("htm")))
                                && !lower.contains("toc")
                                && !lower.contains("cover")
                            {
                                names.push(name);
                            }
                        }
                    }
                    names.sort_by_key(|a| natural_sort_key(a));
                    ordered_chapter_names = names;
                }

                // 4. Load raw chapters (bounded per chapter against Zip Bombs)
                for name in ordered_chapter_names.into_iter().take(2048) {
                    if let Ok(mut ch_file) = archive.by_name(&name) {
                        let mut raw_content = String::new();
                        if ch_file.read_to_string_limited(&mut raw_content).is_ok()
                            && (raw_content.len() as u64) <= MAX_EPUB_CHAPTER_BYTES
                            && !raw_content.trim().is_empty()
                        {
                            let processed_html =
                                replace_image_sources(&raw_content, &name, &image_map);
                            let title = extract_chapter_title(&processed_html, raw_chapters.len());
                            raw_chapters.push((title, processed_html));
                        }
                    }
                }
            }
        }

        // 5. Paginate chapters into discrete eReader pages (~1300 chars target)
        let mut pages = Vec::new();
        let mut toc = Vec::new();
        let mut chapters = Vec::new();

        for (title, ch_html) in raw_chapters {
            let ch_pages = paginate_html_into_pages(&ch_html, DEFAULT_TARGET_CHARS_PER_PAGE);
            if ch_pages.is_empty() {
                continue;
            }
            chapters.push((title.clone(), sanitize_reader_html(&ch_html)));
            let ch_idx = chapters.len() - 1;
            let start_page_index = pages.len();
            toc.push((start_page_index, title.clone()));

            let total_in_ch = ch_pages.len();
            for (p_idx, page_html) in ch_pages.into_iter().enumerate() {
                pages.push(ReaderPage {
                    html: page_html,
                    chapter_index: ch_idx,
                    chapter_title: title.clone(),
                    page_in_chapter: p_idx + 1,
                    total_in_chapter: total_in_ch,
                });
            }
        }

        Self {
            pages,
            toc,
            chapters,
        }
    }
}

impl BookContentProvider for EpubContentProvider {
    fn total_pages(&self) -> usize {
        self.pages.len()
    }

    fn get_page_html(
        &self,
        page_index: usize,
        theme: &str,
        font_size: u32,
        is_serif: bool,
    ) -> String {
        if page_index >= self.pages.len() {
            return String::new();
        }
        wrap_with_reader_theme(&self.pages[page_index].html, theme, font_size, is_serif)
    }

    fn get_section_title(&self, page_index: usize) -> Option<String> {
        self.pages.get(page_index).map(|p| {
            if p.total_in_chapter > 1 {
                format!(
                    "{} ({}/{})",
                    p.chapter_title, p.page_in_chapter, p.total_in_chapter
                )
            } else {
                p.chapter_title.clone()
            }
        })
    }

    fn get_page_info(&self, page_index: usize) -> Option<PageInfo> {
        self.pages.get(page_index).map(|p| PageInfo {
            chapter_index: p.chapter_index,
            chapter_title: p.chapter_title.clone(),
            page_in_chapter: p.page_in_chapter,
            total_in_chapter: p.total_in_chapter,
            global_page: page_index + 1,
            total_pages: self.pages.len(),
        })
    }

    fn get_table_of_contents(&self) -> Vec<(usize, String)> {
        self.toc.clone()
    }

    impl_chapter_api!();
}
// 2. CBZ / CBR Provider

/// `full-path` of the OPF package declared in `META-INF/container.xml`.
fn container_rootfile_path(container_xml: &str) -> Option<String> {
    static RE_ROOT: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r#"<rootfile[^>]+full-path=["']([^"']+)["']"#).expect("valid rootfile regex")
    });
    if let Ok(doc) = roxmltree::Document::parse(container_xml) {
        return doc
            .descendants()
            .find(|n| n.has_tag_name("rootfile"))
            .and_then(|n| n.attribute("full-path"))
            .map(str::to_string);
    }
    // Malformed XML: tolerant fallback
    RE_ROOT
        .captures(container_xml)
        .map(|caps| caps[1].to_string())
}

/// HTML documents of the OPF spine, in reading order, as archive paths.
/// Parsed with a real XML parser (attribute order, quoting and namespaces handled), with a
/// tolerant regex fallback for malformed packages.
fn opf_spine_documents(opf_xml: &str, opf_dir: &str) -> Vec<String> {
    let is_html = |p: &str| {
        std::path::Path::new(p).extension().is_some_and(|ext| {
            ext.eq_ignore_ascii_case("xhtml")
                || ext.eq_ignore_ascii_case("html")
                || ext.eq_ignore_ascii_case("htm")
        })
    };
    let mut manifest: HashMap<String, String> = HashMap::new();
    let spine: Vec<String>;

    if let Ok(doc) = roxmltree::Document::parse(opf_xml) {
        for item in doc.descendants().filter(|n| n.tag_name().name() == "item") {
            if let (Some(id), Some(href)) = (item.attribute("id"), item.attribute("href")) {
                manifest.insert(id.to_string(), normalize_zip_path(opf_dir, href));
            }
        }
        spine = doc
            .descendants()
            .filter(|n| n.tag_name().name() == "itemref")
            .filter_map(|n| n.attribute("idref"))
            .map(str::to_string)
            .collect();
    } else {
        static RE_ITEM: std::sync::LazyLock<Regex> =
            std::sync::LazyLock::new(|| Regex::new(r"<item\s+[^>]*>").expect("valid item regex"));
        static RE_ID: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
            Regex::new(r#"\sid=["']([^"']+)["']"#).expect("valid id regex")
        });
        static RE_HREF: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
            Regex::new(r#"\shref=["']([^"']+)["']"#).expect("valid href regex")
        });
        static RE_ITEMREF: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
            Regex::new(r#"<itemref\s+[^>]*idref=["']([^"']+)["']"#).expect("valid itemref regex")
        });
        for mat in RE_ITEM.find_iter(opf_xml) {
            let tag = mat.as_str();
            if let (Some(id), Some(href)) = (RE_ID.captures(tag), RE_HREF.captures(tag)) {
                manifest.insert(id[1].to_string(), normalize_zip_path(opf_dir, &href[1]));
            }
        }
        spine = RE_ITEMREF
            .captures_iter(opf_xml)
            .map(|caps| caps[1].to_string())
            .collect();
    }

    spine
        .iter()
        .filter_map(|idref| manifest.get(idref))
        .filter(|path| is_html(path))
        .cloned()
        .collect()
}

#[cfg(test)]
mod opf_tests {
    use super::*;

    #[test]
    fn test_opf_spine_handles_attribute_order_and_namespaces() {
        let opf = r#"<?xml version="1.0"?>
            <opf:package xmlns:opf="http://www.idpf.org/2007/opf">
              <opf:manifest>
                <opf:item href="text/ch2.xhtml" media-type="application/xhtml+xml" id="c2"/>
                <opf:item id="c1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
                <opf:item id="css" href="style.css" media-type="text/css"/>
              </opf:manifest>
              <opf:spine><opf:itemref idref="c1"/><opf:itemref idref="c2"/><opf:itemref idref="css"/></opf:spine>
            </opf:package>"#;
        assert_eq!(
            opf_spine_documents(opf, "OEBPS"),
            vec![
                "OEBPS/text/ch1.xhtml".to_string(),
                "OEBPS/text/ch2.xhtml".to_string()
            ]
        );
        assert_eq!(
            container_rootfile_path(r#"<container><rootfiles><rootfile media-type="x" full-path="OEBPS/content.opf"/></rootfiles></container>"#)
                .as_deref(),
            Some("OEBPS/content.opf")
        );
    }
}
