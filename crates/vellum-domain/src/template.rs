use crate::entity::Book;
use std::path::PathBuf;

pub const DEFAULT_NAMING_TEMPLATE: &str =
    "{author}/{if_series:{series}/T.{series_index:02} - }{title}";

/// Builds the bracket series prefix: `[Series-02]`, `[Series-02.5]` or `[Series]`.
pub fn series_title_prefix(series: &str, series_index: Option<f64>) -> String {
    match series_index {
        Some(idx) if idx.fract() == 0.0 => format!("[{series}-{:02}]", idx as i64),
        Some(idx) => format!("[{series}-{idx:04.1}]"),
        None => format!("[{series}]"),
    }
}

/// Formats `title` as `[Series-02] Title` / `[Series] Title` when a series is present
/// and the title doesn't already start with `[`.
pub fn bracket_title(title: &str, series: Option<&str>, series_index: Option<f64>) -> String {
    let title = title.trim();
    match series.map(str::trim).filter(|s| !s.is_empty()) {
        Some(series) if !title.starts_with('[') => {
            format!("{} {title}", series_title_prefix(series, series_index))
        }
        _ => title.to_string(),
    }
}

/// Evaluates a book against a naming template and produces a relative `PathBuf`.
/// Supported tokens:
/// - `{title}`
/// - `{author}`
/// - `{author_initial}` / `{author[0]}` (first letter of author, uppercase)
/// - `{series}`
/// - `{series_index}`
/// - `{series_index:02}` (padded to 2 digits)
/// - `{series_index:03}` (padded to 3 digits)
/// - `{isbn}`
/// - `{publisher}`
/// - `{bracket_title}` (formats as `[Series-02] Title` or `[Series] Title` when series is present and title doesn't already start with `[`)
/// - `{if_series:content}` (evaluated only if series is present and non-empty)
pub struct NamingTemplate;

impl NamingTemplate {
    pub fn format_filename(book: &Book, template: &str, extension: &str) -> PathBuf {
        let tmpl = if template.trim().is_empty() {
            DEFAULT_NAMING_TEMPLATE
        } else {
            template.trim()
        };

        let evaluated = Self::evaluate_template(book, tmpl);
        let ext = extension.trim_start_matches('.').to_lowercase();

        // Split into directory components and filename
        let parts: Vec<&str> = evaluated
            .split(['/', '\\'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();

        if parts.is_empty() {
            let safe_title = Self::sanitize_component(&book.title);
            return PathBuf::from(format!("{safe_title}.{ext}"));
        }

        let mut path = PathBuf::new();
        for (i, part) in parts.iter().enumerate() {
            let safe_part = Self::sanitize_component(part);
            if i == parts.len() - 1 {
                let filename = if safe_part.to_lowercase().ends_with(&format!(".{ext}")) {
                    safe_part
                } else {
                    format!("{safe_part}.{ext}")
                };
                path.push(filename);
            } else {
                path.push(safe_part);
            }
        }

        path
    }

    fn evaluate_template(book: &Book, template: &str) -> String {
        let processed = Self::process_conditionals(book, template);

        let has_series = book.series.as_deref().is_some_and(|s| !s.trim().is_empty());
        let series_val = if has_series {
            Self::sanitize_component(book.series.as_deref().unwrap_or("").trim())
        } else {
            String::new()
        };

        let (idx_standard, idx_02, idx_03) = if let Some(idx) = book.series_index {
            let standard = if idx.fract() == 0.0 {
                format!("{}", idx as i64)
            } else {
                format!("{idx}")
            };
            let p02 = if idx.fract() == 0.0 {
                format!("{:02}", idx as i64)
            } else {
                format!("{idx:04.1}")
            };
            let p03 = if idx.fract() == 0.0 {
                format!("{:03}", idx as i64)
            } else {
                format!("{idx:05.1}")
            };
            (standard, p02, p03)
        } else {
            (String::new(), String::new(), String::new())
        };

        let author_val = if book.author.trim().is_empty() {
            "Inconnu".to_string()
        } else {
            Self::sanitize_component(book.author.trim())
        };

        let author_initial = author_val
            .chars()
            .find(|c| c.is_alphanumeric())
            .map_or_else(|| "I".to_string(), |c| c.to_uppercase().to_string());

        let title_val = if book.title.trim().is_empty() {
            "SansTitre".to_string()
        } else {
            Self::sanitize_component(book.title.trim())
        };

        let isbn_val = book
            .isbn
            .as_deref()
            .map(|s| Self::sanitize_component(s.trim()))
            .unwrap_or_default();
        let publisher_val = book
            .publisher
            .as_deref()
            .map(|s| Self::sanitize_component(s.trim()))
            .unwrap_or_default();

        let bracket_title_val = bracket_title(&title_val, Some(&series_val), book.series_index);

        processed
            .replace("{bracket_title}", &bracket_title_val)
            .replace("{title}", &title_val)
            .replace("{author_initial}", &author_initial)
            .replace("{author[0]}", &author_initial)
            .replace("{author}", &author_val)
            .replace("{series}", &series_val)
            .replace("{series_index:03}", &idx_03)
            .replace("{series_index:02}", &idx_02)
            .replace("{series_index}", &idx_standard)
            .replace("{isbn}", &isbn_val)
            .replace("{publisher}", &publisher_val)
    }

    fn process_conditionals(book: &Book, template: &str) -> String {
        let has_series = book.series.as_deref().is_some_and(|s| !s.trim().is_empty());

        let mut result = String::with_capacity(template.len());
        let mut rest = template;

        while let Some(start_idx) = rest.find("{if_series:") {
            result.push_str(&rest[..start_idx]);
            let after_prefix = &rest[start_idx + "{if_series:".len()..];

            // Match closing brace with depth tracking to allow nested {series}, {series_index}, etc.
            let mut depth = 1;
            let mut match_end = None;
            for (idx, ch) in after_prefix.char_indices() {
                if ch == '{' {
                    depth += 1;
                } else if ch == '}' {
                    depth -= 1;
                    if depth == 0 {
                        match_end = Some(idx);
                        break;
                    }
                }
            }

            if let Some(end_idx) = match_end {
                let inner_content = &after_prefix[..end_idx];
                if has_series {
                    result.push_str(inner_content);
                }
                rest = &after_prefix[end_idx + 1..];
            } else {
                result.push_str(&rest[start_idx..]);
                rest = "";
                break;
            }
        }

        result.push_str(rest);
        result
    }

    fn sanitize_component(s: &str) -> String {
        let cleaned: String = s
            .chars()
            .map(|c| match c {
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
                _ => c,
            })
            .collect();
        let trimmed = cleaned.trim().trim_matches('.');
        if trimmed.is_empty() {
            "Inconnu".to_string()
        } else {
            trimmed.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_template_with_series() {
        let mut b = Book::new("Dune Messiah", "Frank Herbert");
        b.series = Some("Dune".into());
        b.series_index = Some(2.0);

        let path = NamingTemplate::format_filename(&b, DEFAULT_NAMING_TEMPLATE, "epub");
        assert_eq!(
            path,
            PathBuf::from("Frank Herbert/Dune/T.02 - Dune Messiah.epub")
        );
    }

    #[test]
    fn test_template_without_series() {
        let b = Book::new("Le Petit Prince", "Antoine de Saint-Exupéry");

        let path = NamingTemplate::format_filename(&b, DEFAULT_NAMING_TEMPLATE, "epub");
        assert_eq!(
            path,
            PathBuf::from("Antoine de Saint-Exupéry/Le Petit Prince.epub")
        );
    }

    #[test]
    fn test_custom_flat_template() {
        let mut b = Book::new("Fondation", "Isaac Asimov");
        b.series = Some("Cycle de Fondation".into());
        b.series_index = Some(1.0);

        let tmpl = "{author} - {if_series:[{series} #{series_index:02}] - }{title}";
        let path = NamingTemplate::format_filename(&b, tmpl, "azw3");
        assert_eq!(
            path,
            PathBuf::from("Isaac Asimov - [Cycle de Fondation #01] - Fondation.azw3")
        );
    }

    #[test]
    fn test_sanitize_special_chars() {
        let mut b = Book::new("Dune: Part 1/2? \"Yes\"", "Herbert: Frank*");
        b.series = Some("Dune/Saga".into());
        b.series_index = Some(1.5);

        let path = NamingTemplate::format_filename(&b, DEFAULT_NAMING_TEMPLATE, "kepub.epub");
        assert_eq!(
            path,
            PathBuf::from("Herbert_ Frank_/Dune_Saga/T.01.5 - Dune_ Part 1_2_ _Yes_.kepub.epub")
        );
    }
}
