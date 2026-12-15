use serde_json::Value;
use std::fmt::Write as _;

use super::helpers::{clean_tag, is_generic_value, url_encode};
use super::BookMetadataDto;

pub(super) fn query_open_library(
    client: &reqwest::blocking::Client,
    isbn: Option<&str>,
    title: Option<&str>,
    author: Option<&str>,
) -> Result<Option<BookMetadataDto>, String> {
    let clean_isbn = isbn
        .map(|s| {
            s.chars()
                .filter(|c| c.is_ascii_digit() || *c == 'X' || *c == 'x')
                .collect::<String>()
        })
        .unwrap_or_default();

    // Strategy A: By ISBN
    if clean_isbn.len() == 10 || clean_isbn.len() == 13 {
        let url = format!(
            "https://openlibrary.org/api/books?bibkeys=ISBN:{clean_isbn}&format=json&jscmd=data"
        );
        if let Ok(resp) = client.get(&url).send() {
            if resp.status().is_success() {
                if let Ok(root) = resp.json::<Value>() {
                    let key = format!("ISBN:{clean_isbn}");
                    if let Some(data) = root.get(&key) {
                        return Ok(Some(parse_open_library_data(data, &clean_isbn)));
                    }
                }
            }
        }
    }

    // Strategy B: By Title + Author search
    let Some(t) = title.filter(|s| !s.trim().is_empty() && !is_generic_value(s)) else {
        return Ok(None);
    };

    let mut search_url = format!(
        "https://openlibrary.org/search.json?title={}&limit=3",
        url_encode(t)
    );
    if let Some(a) = author.filter(|s| !s.trim().is_empty() && !is_generic_value(s)) {
        let _ = write!(search_url, "&author={}", url_encode(a));
    }

    let resp = client
        .get(&search_url)
        .send()
        .map_err(|e| format!("Open Library search failed: {e}"))?;

    if !resp.status().is_success() {
        return Ok(None);
    }

    let root: Value = resp
        .json()
        .map_err(|e| format!("Failed to parse Open Library JSON: {e}"))?;

    let Some(docs) = root.get("docs").and_then(|v| v.as_array()) else {
        return Ok(None);
    };

    if docs.is_empty() {
        return Ok(None);
    }

    Ok(Some(parse_open_library_doc(&docs[0])))
}

pub(super) fn parse_open_library_data(data: &Value, fallback_isbn: &str) -> BookMetadataDto {
    let title = data.get("title").and_then(|v| v.as_str()).map(String::from);
    let authors: Vec<String> = data
        .get("authors")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a.get("name").and_then(|n| n.as_str()).map(str::trim))
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    let publisher = data
        .get("publishers")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|p| p.get("name").and_then(|n| n.as_str()))
        .map(String::from);

    let published_date = data
        .get("publish_date")
        .and_then(|v| v.as_str())
        .map(String::from);

    let cover_url = data
        .get("cover")
        .and_then(|c| {
            c.get("large")
                .or_else(|| c.get("medium"))
                .or_else(|| c.get("small"))
        })
        .and_then(|v| v.as_str())
        .map(String::from);

    let mut categories = Vec::new();
    if let Some(subjects) = data.get("subjects").and_then(|v| v.as_array()) {
        for s in subjects {
            if let Some(name) = s.get("name").and_then(|n| n.as_str()) {
                let clean = clean_tag(name);
                if !clean.is_empty()
                    && categories.len() < 8
                    && !categories.iter().any(|c| c == &clean)
                {
                    categories.push(clean);
                }
            }
        }
    }

    BookMetadataDto {
        title,
        authors,
        publisher,
        published_date,
        description: None,
        categories,
        cover_url,
        isbn: Some(fallback_isbn.to_string()),
    }
}

pub(super) fn parse_open_library_doc(doc: &Value) -> BookMetadataDto {
    let title = doc.get("title").and_then(|v| v.as_str()).map(String::from);

    let authors: Vec<String> = doc
        .get("author_name")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a.as_str().map(str::trim))
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    let publisher = doc
        .get("publisher")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_str())
        .map(String::from);

    let published_date = doc
        .get("first_publish_year")
        .and_then(serde_json::Value::as_i64)
        .map(|y| y.to_string());

    let found_isbn = doc
        .get("isbn")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_str())
        .map(String::from);

    let mut categories = Vec::new();
    if let Some(subjects) = doc.get("subject").and_then(|v| v.as_array()) {
        for s in subjects {
            if let Some(name) = s.as_str() {
                let clean = clean_tag(name);
                if !clean.is_empty()
                    && categories.len() < 8
                    && !categories.iter().any(|c| c == &clean)
                {
                    categories.push(clean);
                }
            }
        }
    }

    let cover_url = doc
        .get("cover_i")
        .and_then(serde_json::Value::as_i64)
        .filter(|id| *id > 0)
        .map(|id| format!("https://covers.openlibrary.org/b/id/{id}-L.jpg"));

    BookMetadataDto {
        title,
        authors,
        publisher,
        published_date,
        description: None,
        categories,
        cover_url,
        isbn: found_isbn,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_parse_open_library_data_and_search_doc() {
        let by_isbn = json!({
            "title": "Fondation",
            "authors": [{ "name": " Isaac Asimov " }],
            "publishers": [{ "name": "Denoël" }],
            "publish_date": "1966",
            "cover": { "medium": "https://covers.openlibrary.org/b/id/42-M.jpg" },
            "subjects": [{ "name": "Science fiction" }, { "name": "Science fiction" }]
        });
        let dto1 = parse_open_library_data(&by_isbn, "9782070360536");
        assert_eq!(dto1.title.as_deref(), Some("Fondation"));
        assert_eq!(dto1.authors, vec!["Isaac Asimov"]);
        assert_eq!(dto1.publisher.as_deref(), Some("Denoël"));
        assert_eq!(dto1.isbn.as_deref(), Some("9782070360536"));
        assert_eq!(dto1.categories.len(), 1);

        let search_doc = json!({
            "title": "Hyperion",
            "author_name": ["Dan Simmons"],
            "publisher": ["Bantam"],
            "first_publish_year": 1989,
            "isbn": ["0553283685"],
            "cover_i": 98765,
            "subject": ["Sci-Fi", "Hugo Award"]
        });
        let dto2 = parse_open_library_doc(&search_doc);
        assert_eq!(dto2.title.as_deref(), Some("Hyperion"));
        assert_eq!(dto2.authors, vec!["Dan Simmons"]);
        assert_eq!(dto2.published_date.as_deref(), Some("1989"));
        assert_eq!(dto2.isbn.as_deref(), Some("0553283685"));
        assert_eq!(
            dto2.cover_url.as_deref(),
            Some("https://covers.openlibrary.org/b/id/98765-L.jpg")
        );
    }
}
