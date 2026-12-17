//! Native EPUB → AZW3 (KF8) writer, pure Rust (no Calibre/kindlegen needed).
//!
//! Pipeline: [`epub`] reads the EPUB (OPF, spine, table of contents, guide), [`markup`] turns the
//! XHTML into KF8 markup (resource/flow/position links, `aid` attributes, skeletons and chunks)
//! and [`writer`] serializes the `PalmDB` container (compressed text records, SKEL/fragment/NCX/
//! guide indices, images, FDST/FLIS/FCIS). The layout follows kindlegen 2.9 as reverse-engineered
//! by Calibre's `writer8`; [`reader`] parses it back (tests, MOBI → EPUB).

pub mod css;
pub mod entities;
pub mod epub;
pub mod html;
pub mod images;
pub mod index;
pub mod markup;
pub mod palmdoc;
pub mod reader;
pub mod tbs;
pub mod utils;
pub mod writer;

use md5::{Digest, Md5};
use std::path::Path;
use vellum_domain::VellumResult;

pub use writer::WriteSummary;

/// Converts an EPUB file to AZW3 and returns a summary of what was written.
pub fn convert_epub_to_azw3(input: &Path, output: &Path) -> VellumResult<WriteSummary> {
    let mut book = epub::EpubBook::open(input)?;
    if book.metadata.title.trim().is_empty() {
        book.metadata.title = input
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown")
            .to_string();
    }
    let asin = book_uuid(&book.metadata);
    let content = markup::build(&mut book);
    let info = writer::BookInfo {
        metadata: book.metadata.clone(),
        page_progression_direction: book.page_progression_direction.clone(),
        asin,
    };
    let (bytes, summary) = writer::assemble(&info, &content)?;
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(output, bytes)?;
    Ok(summary)
}

/// Stable content key (EXTH 113): the EPUB UUID, else a UUID derived from title and authors so
/// that re-sending the same book keeps the same Kindle identity (thumbnail, reading position).
fn book_uuid(md: &epub::Metadata) -> String {
    if let Some(u) = md
        .uuid
        .as_deref()
        .and_then(|u| uuid::Uuid::parse_str(u.trim()).ok())
    {
        return u.hyphenated().to_string();
    }
    let mut hasher = Md5::new();
    hasher.update(md.title.as_bytes());
    for c in &md.creators {
        hasher.update(b"\0");
        hasher.update(c.as_bytes());
    }
    if let Some(isbn) = &md.isbn {
        hasher.update(b"\0isbn");
        hasher.update(isbn.as_bytes());
    }
    let digest: [u8; 16] = hasher.finalize().into();
    uuid::Builder::from_md5_bytes(digest)
        .into_uuid()
        .hyphenated()
        .to_string()
}
