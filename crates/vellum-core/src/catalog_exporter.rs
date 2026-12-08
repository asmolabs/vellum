//! Export de catalogues de la bibliothèque (CSV, JSON, BibTeX).

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use vellum_domain::{Book, VellumResult};

/// Format d'export du catalogue de bibliothèque.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogFormat {
    Csv,
    Json,
    Bibtex,
}

/// Générateur de catalogues exportables (CSV RFC 4180, JSON, BibTeX).
pub struct CatalogExporter;

impl CatalogExporter {
    /// Sérialise une liste de livres dans le format demandé.
    pub fn export_to_string(books: &[Book], format: CatalogFormat) -> VellumResult<String> {
        match format {
            CatalogFormat::Csv => Ok(Self::to_csv(books)),
            CatalogFormat::Json => Ok(serde_json::to_string_pretty(books)?),
            CatalogFormat::Bibtex => Ok(Self::to_bibtex(books)),
        }
    }

    /// Exporte le catalogue directement vers un fichier sur disque.
    pub fn export_to_file(books: &[Book], format: CatalogFormat, dest: &Path) -> VellumResult<()> {
        let content = Self::export_to_string(books, format)?;
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(dest, content)?;
        Ok(())
    }

    fn to_csv(books: &[Book]) -> String {
        let mut out = String::from(
            "id,title,author,publisher,publish_date,isbn,series,series_index,tags,formats,progress_percent,is_finished\n",
        );
        for b in books {
            let tags = b
                .tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            let formats = b
                .formats
                .iter()
                .map(|f| f.format.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            let row = [
                csv_escape(&b.id),
                csv_escape(&b.title),
                csv_escape(&b.author),
                csv_escape(b.publisher.as_deref().unwrap_or("")),
                csv_escape(b.publish_date.as_deref().unwrap_or("")),
                csv_escape(b.isbn.as_deref().unwrap_or("")),
                csv_escape(b.series.as_deref().unwrap_or("")),
                b.series_index.map(|i| i.to_string()).unwrap_or_default(),
                csv_escape(&tags),
                csv_escape(&formats),
                format!("{:.1}", b.progress_percent),
                b.is_finished.to_string(),
            ]
            .join(",");
            out.push_str(&row);
            out.push('\n');
        }
        out
    }

    fn to_bibtex(books: &[Book]) -> String {
        let mut out = String::new();
        for b in books {
            let author_slug: String = b
                .author
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .take(12)
                .collect();
            let id_prefix: String =
                b.id.chars()
                    .filter(char::is_ascii_alphanumeric)
                    .take(8)
                    .collect();
            let key = if author_slug.is_empty() {
                format!("book_{id_prefix}")
            } else {
                format!("{}_{}", author_slug.to_lowercase(), id_prefix)
            };

            let _ = writeln!(out, "@book{{{key},");
            let _ = writeln!(out, "  title = {{{}}},", bib_escape(&b.title));
            let _ = writeln!(out, "  author = {{{}}},", bib_escape(&b.author));
            if let Some(ref pub_name) = b.publisher {
                let _ = writeln!(out, "  publisher = {{{}}},", bib_escape(pub_name));
            }
            if let Some(ref year) = b.publish_date {
                let _ = writeln!(out, "  year = {{{}}},", bib_escape(year));
            }
            if let Some(ref isbn) = b.isbn {
                let _ = writeln!(out, "  isbn = {{{}}},", bib_escape(isbn));
            }
            if let Some(ref series) = b.series {
                let _ = writeln!(out, "  series = {{{}}},", bib_escape(series));
            }
            out.push_str("}\n\n");
        }
        out
    }
}

fn csv_escape(val: &str) -> String {
    // Prévention de l'injection de formules tableur (Excel / LibreOffice Calc : CWE-1236)
    let first_non_ws = val.trim_start_matches([' ', '\t']).chars().next();
    let formula_safe = if matches!(first_non_ws, Some('=' | '+' | '-' | '@'))
        && val.trim().parse::<f64>().is_err()
    {
        format!("'{val}")
    } else {
        val.to_string()
    };

    if formula_safe.contains(',')
        || formula_safe.contains('"')
        || formula_safe.contains('\n')
        || formula_safe.contains('\r')
    {
        format!("\"{}\"", formula_safe.replace('"', "\"\""))
    } else {
        formula_safe
    }
}

fn bib_escape(val: &str) -> String {
    val.replace('\\', "\\\\")
        .replace('{', "\\{")
        .replace('}', "\\}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use vellum_domain::Tag;

    #[test]
    fn test_export_csv_json_bibtex() {
        let mut b = Book::new("Dune, Tome 1", "Frank Herbert");
        b.publisher = Some("Robert Laffont".to_string());
        b.publish_date = Some("1965".to_string());
        b.isbn = Some("9780441013593".to_string());
        b.add_tag(Tag::new("Sci-Fi"));

        let csv = CatalogExporter::export_to_string(&[b.clone()], CatalogFormat::Csv).unwrap();
        assert!(csv.contains("\"Dune, Tome 1\""));
        assert!(csv.contains("Frank Herbert"));
        assert!(csv.contains("Sci-Fi"));

        let json = CatalogExporter::export_to_string(&[b.clone()], CatalogFormat::Json).unwrap();
        assert!(json.contains("9780441013593"));

        let bib = CatalogExporter::export_to_string(&[b], CatalogFormat::Bibtex).unwrap();
        assert!(bib.contains("@book{frankherbert_"));
        assert!(bib.contains("title = {Dune, Tome 1}"));
        assert!(bib.contains("year = {1965}"));
    }

    #[test]
    fn test_csv_formula_injection_neutralized() {
        let mut malicious = Book::new("=cmd|' /C calc'!A0", "+HYPERLINK(\"http://evil\")");
        malicious.publisher = Some("@SUM(1+1)".to_string());
        malicious.series = Some("-2+3+cmd".to_string());

        let csv = CatalogExporter::export_to_string(&[malicious], CatalogFormat::Csv).unwrap();
        assert!(csv.contains("'=cmd|' /C calc'!A0"));
        assert!(csv.contains("\"'@SUM(1+1)\"") || csv.contains("'@SUM(1+1)"));
        assert!(csv.contains("'-2+3+cmd"));
        assert!(csv.contains("\"\'+HYPERLINK(\"\"http://evil\"\")\""));
    }
}
