use std::fmt::Write as _;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::LazyLock;
use tempfile::NamedTempFile;
use vellum_domain::io::ReadLimitExt;
use vellum_domain::{VellumError, VellumResult};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const KOBO_STYLE_ID: &str = "kobo-vellum-style";
const KOBO_STYLE_TAG: &str = concat!(
    r#"<style type="text/css" id="kobo-vellum-style">"#,
    "div#book-inner { margin-top: 0; margin-bottom: 0; }",
    "</style>"
);

/// Transforms a standard EPUB into a KEPUB (Kobo EPUB) compatible with the Kobo ACCESS
/// rendering engine (strict XHTML, `<div id="book-columns"><div id="book-inner">` wrappers,
/// per-paragraph/segment `<span class="koboSpan" id="kobo.{p}.{s}">` without breaking inline
/// markup, and `mimetype` stored uncompressed as the first ZIP entry).
pub fn convert_epub_to_kepub(input_epub: &Path, output_kepub: &Path) -> VellumResult<()> {
    convert_epub_to_kepub_with_title(input_epub, output_kepub, None)
}

/// Converts an EPUB to KEPUB and optionally updates `<dc:title>` in the `.opf` manifest
/// so the Kobo library displays the expected title (e.g. `[Series-07] Title`).
pub fn convert_epub_to_kepub_with_title(
    input_epub: &Path,
    output_kepub: &Path,
    override_title: Option<&str>,
) -> VellumResult<()> {
    let file = File::open(input_epub)
        .map_err(|e| VellumError::Plugin(format!("Impossible d'ouvrir l'EPUB source: {e}")))?;
    let mut zip_in = ZipArchive::new(file)
        .map_err(|e| VellumError::Plugin(format!("Archive EPUB invalide: {e}")))?;

    let temp_file = NamedTempFile::new().map_err(|e| {
        VellumError::Plugin(format!("Impossible de créer un fichier temporaire: {e}"))
    })?;
    let mut zip_out = ZipWriter::new(
        temp_file
            .reopen()
            .map_err(|e| VellumError::Plugin(format!("Erreur d'accès fichier temporaire: {e}")))?,
    );

    // 1. Always write `mimetype` first and uncompressed (EPUB / KEPUB specification requirement)
    if let Ok(mut mime_entry) = zip_in.by_name("mimetype") {
        let mut mime_bytes = Vec::new();
        let _ = mime_entry.read_to_end_limited(&mut mime_bytes);
        if mime_bytes.is_empty() {
            mime_bytes = b"application/epub+zip".to_vec();
        }
        let stored =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zip_out
            .start_file("mimetype", stored)
            .map_err(|e| VellumError::Plugin(format!("Erreur écriture mimetype: {e}")))?;
        zip_out
            .write_all(&mime_bytes)
            .map_err(|e| VellumError::Plugin(format!("Erreur écriture mimetype: {e}")))?;
    }

    let deflated =
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    for i in 0..zip_in.len() {
        let mut entry = zip_in
            .by_index(i)
            .map_err(|e| VellumError::Plugin(format!("Erreur lecture entrée zip {i}: {e}")))?;
        let entry_name = entry.name().map(|n| n.to_string()).unwrap_or_default();

        if entry_name == "mimetype" {
            continue;
        }

        if entry.is_dir() {
            zip_out
                .add_directory(&entry_name, SimpleFileOptions::default())
                .map_err(|e| VellumError::Plugin(format!("Erreur ajout dossier zip: {e}")))?;
            continue;
        }

        let is_html = Path::new(&entry_name).extension().is_some_and(|ext| {
            ext.eq_ignore_ascii_case("xhtml")
                || ext.eq_ignore_ascii_case("html")
                || ext.eq_ignore_ascii_case("htm")
        });

        zip_out
            .start_file(&entry_name, deflated)
            .map_err(|e| VellumError::Plugin(format!("Erreur écriture entrée zip: {e}")))?;

        // Read the whole entry as bytes first: a failed `read_to_string` would leave the reader
        // partially consumed and truncate the fallback copy.
        let mut buf = Vec::new();
        entry
            .read_to_end_limited(&mut buf)
            .map_err(|e| VellumError::Plugin(format!("Erreur lecture buffer: {e}")))?;

        if is_html {
            if let Ok(content) = std::str::from_utf8(&buf) {
                let modified = kepubify_xhtml_document(content);
                zip_out
                    .write_all(modified.as_bytes())
                    .map_err(|e| VellumError::Plugin(format!("Erreur écriture xhtml: {e}")))?;
            } else {
                zip_out
                    .write_all(&buf)
                    .map_err(|e| VellumError::Plugin(format!("Erreur écriture binaire: {e}")))?;
            }
        } else if entry_name.to_lowercase().ends_with(".opf") {
            if let (Some(new_title), Ok(content)) = (override_title, std::str::from_utf8(&buf)) {
                let updated = replace_opf_dc_title(content, new_title);
                zip_out
                    .write_all(updated.as_bytes())
                    .map_err(|e| VellumError::Plugin(format!("Erreur écriture opf: {e}")))?;
            } else {
                zip_out
                    .write_all(&buf)
                    .map_err(|e| VellumError::Plugin(format!("Erreur écriture opf: {e}")))?;
            }
        } else {
            zip_out
                .write_all(&buf)
                .map_err(|e| VellumError::Plugin(format!("Erreur écriture binaire: {e}")))?;
        }
    }

    zip_out
        .finish()
        .map_err(|e| VellumError::Plugin(format!("Erreur finalisation zip kepub: {e}")))?;

    if let Some(parent) = output_kepub.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            VellumError::Plugin(format!("Impossible de créer le dossier de sortie: {e}"))
        })?;
    }

    std::fs::copy(temp_file.path(), output_kepub)
        .map_err(|e| VellumError::Plugin(format!("Impossible de copier le KEPUB final: {e}")))?;

    Ok(())
}

fn replace_opf_dc_title(opf: &str, new_title: &str) -> String {
    let escaped = new_title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    if let Some(start) = opf.find("<dc:title") {
        if let Some(gt_rel) = opf[start..].find('>') {
            let content_start = start + gt_rel + 1;
            if let Some(end_rel) = opf[content_start..].find("</dc:title>") {
                let content_end = content_start + end_rel;
                let mut out = String::with_capacity(opf.len() + escaped.len());
                out.push_str(&opf[..content_start]);
                out.push_str(&escaped);
                out.push_str(&opf[content_end..]);
                return out;
            }
        }
    }
    opf.to_string()
}

/// Transforms a single XHTML/HTML chapter document into Kobo ACCESS format:
/// - Ensures the `<div id="book-columns"><div id="book-inner">` wrapper around `<body>` content
/// - Injects `<span class="koboSpan" id="kobo.{para}.{seg}">` around text nodes only
///   (never wrapping nested tags, `<script>`, `<style>`, `<pre>`, `<code>`, `<svg>`, `<math>`,
///   or already-present `koboSpan` elements) so XHTML validity and Kobo bookmark restoration
///   remain rock-solid across firmware versions.
fn kepubify_xhtml_document(html: &str) -> String {
    static HEAD_CLOSE_RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)</head>").expect("valid head close regex"));
    static BODY_OPEN_RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?is)<body\b[^>]*>").expect("valid body open regex"));
    static BODY_CLOSE_RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)</body>").expect("valid body close regex"));

    // Skip documents that already have full Kobo markup (prevents double-wrapping or changing IDs)
    if html.contains("koboSpan") && html.contains("book-columns") {
        return html.to_string();
    }

    // Locate <body> ... </body>; if absent, leave document untouched to avoid breaking fragments
    let (Some(body_open), Some(body_close)) = (BODY_OPEN_RE.find(html), BODY_CLOSE_RE.find(html))
    else {
        return html.to_string();
    };
    if body_close.start() < body_open.end() {
        return html.to_string();
    }

    let before_body = &html[..body_open.end()];
    let body_inner = &html[body_open.end()..body_close.start()];
    let after_body = &html[body_close.start()..];

    let head_patched =
        if !before_body.contains(KOBO_STYLE_ID) && HEAD_CLOSE_RE.is_match(before_body) {
            HEAD_CLOSE_RE
                .replace(before_body, format!("{KOBO_STYLE_TAG}</head>"))
                .into_owned()
        } else {
            before_body.to_string()
        };

    let processed_body = if body_inner.contains("koboSpan") {
        body_inner.to_string()
    } else {
        inject_kobo_spans_safe(body_inner)
    };

    let mut out = String::with_capacity(html.len() + 2048);
    out.push_str(&head_patched);
    if processed_body.contains("book-columns") {
        out.push_str(&processed_body);
    } else {
        out.push_str(r#"<div id="book-columns"><div id="book-inner">"#);
        out.push_str(&processed_body);
        out.push_str("</div></div>");
    }
    out.push_str(after_body);
    out
}

/// Tokenizes XHTML body content into tags/comments/CDATA and text nodes, wrapping only
/// non-whitespace text segments inside `<span class="koboSpan" id="kobo.{para}.{seg}">`.
/// Because spans only ever wrap plain text (never tags), the resulting XHTML tree is
/// guaranteed to remain well-formed.
fn inject_kobo_spans_safe(body: &str) -> String {
    let mut out = String::with_capacity(body.len() + 1024);
    let bytes = body.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    let mut para_idx = 0usize;
    let mut seg_idx = 0usize;
    let mut skip_depth = 0usize;
    let mut in_text_block = false;

    while i < len {
        if bytes[i] == b'<' {
            // Handle XML comments, CDATA, processing instructions, DOCTYPE
            if body[i..].starts_with("<!--") {
                if let Some(rel_end) = body[i + 4..].find("-->") {
                    let end = i + 4 + rel_end + 3;
                    out.push_str(&body[i..end]);
                    i = end;
                    continue;
                }
            } else if body[i..].starts_with("<![CDATA[") {
                if let Some(rel_end) = body[i + 9..].find("]]>") {
                    let end = i + 9 + rel_end + 3;
                    out.push_str(&body[i..end]);
                    i = end;
                    continue;
                }
            }

            // Regular HTML/XML tag
            let Some(rel_gt) = body[i..].find('>') else {
                out.push_str(&body[i..]);
                break;
            };
            let end = i + rel_gt + 1;
            let tag = &body[i..end];
            out.push_str(tag);

            if let Some((tag_name, is_closing, is_self_closing)) = parse_tag_header(tag) {
                if is_skip_tag(&tag_name) {
                    if is_closing {
                        skip_depth = skip_depth.saturating_sub(1);
                    } else if !is_self_closing {
                        skip_depth += 1;
                    }
                } else if skip_depth == 0 && is_block_tag(&tag_name) && !is_self_closing {
                    if is_closing {
                        in_text_block = false;
                    } else {
                        para_idx += 1;
                        seg_idx = 0;
                        in_text_block = true;
                    }
                }
            }

            i = end;
        } else {
            // Text node until next '<'
            let next_lt = body[i..].find('<').map_or(len, |off| i + off);
            let text = &body[i..next_lt];

            if skip_depth == 0 && !text.trim().is_empty() {
                if !in_text_block || para_idx == 0 {
                    para_idx += 1;
                    seg_idx = 0;
                    in_text_block = true;
                }
                seg_idx += 1;
                let _ = write!(
                    out,
                    r#"<span class="koboSpan" id="kobo.{para_idx}.{seg_idx}">{text}</span>"#
                );
            } else {
                out.push_str(text);
            }

            i = next_lt;
        }
    }

    out
}

fn parse_tag_header(tag: &str) -> Option<(String, bool, bool)> {
    let inner = tag.strip_prefix('<')?.strip_suffix('>')?.trim();
    if inner.is_empty() || inner.starts_with('!') || inner.starts_with('?') {
        return None;
    }
    let is_closing = inner.starts_with('/');
    let is_self_closing = !is_closing && inner.ends_with('/');
    let rest = inner.trim_start_matches('/').trim_end_matches('/').trim();
    let name: String = rest
        .chars()
        .take_while(|c| !c.is_whitespace() && *c != '/' && *c != '>')
        .collect();
    if name.is_empty() {
        return None;
    }
    Some((name.to_ascii_lowercase(), is_closing, is_self_closing))
}

fn is_skip_tag(name: &str) -> bool {
    matches!(
        name,
        "script" | "style" | "pre" | "code" | "svg" | "math" | "title" | "head" | "textarea"
    )
}

fn is_block_tag(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "li"
            | "blockquote"
            | "dd"
            | "dt"
            | "figcaption"
            | "td"
            | "th"
    )
}
