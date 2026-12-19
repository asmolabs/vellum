use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;
pub use vellum_domain::{detect_language_from_text, normalize_language_code};
use vellum_domain::{has_non_latin_script, is_non_latin_language_code, Book, VellumResult};

use super::{parse_bracket_series, BookService};

static RE_BRACKET_LANG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"[\[\(]\s*(?P<tag>FR|EN|ES|DE|IT|PT|NL|PL|RU|JA|ZH|KO|VF|VOSTFR|(?i:FRENCH|ENGLISH|FRAN[CÇ]AIS|ANGLAIS|SPANISH|GERMAN|ITALIAN|PORTUGUESE))\s*[\]\)]",
    )
    .expect("valid regex")
});

static RE_FILENAME_LANG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[_\-\.])(?P<sep>FR|EN|ES|DE|IT|PT|VF|VOSTFR)(?:[_\-\.]|$)")
        .expect("valid regex")
});

/// Rapport d'analyse et de détection des langues de la bibliothèque.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageScanReport {
    pub total_books: usize,
    pub detected_count: usize,
    pub updated_count: usize,
}

/// Retourne `(drapeau_emoji, libellé)` pour un code langue normalisé ou brut.
pub fn language_flag_and_name(lang: &str) -> Option<(&'static str, &'static str)> {
    let code = normalize_language_code(lang)?;
    let info = match code.as_str() {
        "fr" => ("🇫🇷", "Français"),
        "en" => ("🇬🇧", "English"),
        "es" => ("🇪🇸", "Español"),
        "de" => ("🇩🇪", "Deutsch"),
        "it" => ("🇮🇹", "Italiano"),
        "pt" => ("🇵🇹", "Português"),
        "ja" => ("🇯🇵", "日本語"),
        "zh" => ("🇨🇳", "中文"),
        "ko" => ("🇰🇷", "한국어"),
        "ru" => ("🇷🇺", "Русский"),
        "nl" => ("🇳🇱", "Nederlands"),
        "pl" => ("🇵🇱", "Polski"),
        "ar" => ("🇸🇦", "العربية"),
        "sv" => ("🇸🇪", "Svenska"),
        "no" => ("🇳🇴", "Norsk"),
        "da" => ("🇩🇰", "Dansk"),
        "fi" => ("🇫🇮", "Suomi"),
        "tr" => ("🇹🇷", "Türkçe"),
        "el" => ("🇬🇷", "Ελληνικά"),
        "cs" => ("🇨🇿", "Čeština"),
        "hu" => ("🇭🇺", "Magyar"),
        "ro" => ("🇷🇴", "Română"),
        "uk" => ("🇺🇦", "Українська"),
        "he" => ("🇮🇱", "עברית"),
        _ => return None,
    };
    Some(info)
}

/// Retourne uniquement l'emoji drapeau correspondant à une langue.
pub fn language_flag(lang: &str) -> Option<&'static str> {
    language_flag_and_name(lang).map(|(flag, _)| flag)
}

/// Retourne la langue effective d'un livre (champ persisté normalisé, sinon détection à la volée).
pub fn effective_book_language(book: &Book) -> Option<String> {
    book.language
        .as_deref()
        .and_then(normalize_language_code)
        .or_else(|| detect_book_language(book, None))
}

/// Détecte la langue d'une série à partir des langues de ses livres (langue majoritaire).
pub fn detect_series_language<'a>(books: impl IntoIterator<Item = &'a Book>) -> Option<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for b in books {
        if let Some(code) = effective_book_language(b) {
            *counts.entry(code).or_insert(0) += 1;
        }
    }
    counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
        .map(|(code, _)| code)
}

/// Détecte la langue d'un livre en combinant métadonnées, titre/nom de fichier et heuristique texte.
pub fn detect_book_language(book: &Book, metadata_lang: Option<&str>) -> Option<String> {
    let combined = match book.description.as_deref() {
        Some(desc) if !desc.trim().is_empty() => format!("{} {}", book.title, desc),
        _ => book.title.clone(),
    };

    if let Some(raw) = metadata_lang {
        if let Some(code) = normalize_language_code(raw) {
            let bogus_non_latin = is_non_latin_language_code(&code)
                && !has_non_latin_script(&combined)
                && (parse_bracket_series(&book.title)
                    .and_then(|(_, _, l)| l)
                    .and_then(|l| normalize_language_code(&l))
                    .is_some_and(|c| !is_non_latin_language_code(&c))
                    || detect_language_from_text(&combined)
                        .is_some_and(|c| !is_non_latin_language_code(&c)));
            if !bogus_non_latin {
                return Some(code);
            }
        }
    }

    if let Some((_, _, Some(lang))) = parse_bracket_series(&book.title) {
        if let Some(code) = normalize_language_code(&lang) {
            return Some(code);
        }
    }

    if let Some(caps) = RE_BRACKET_LANG.captures(&book.title) {
        if let Some(m) = caps.name("tag") {
            if let Some(code) = normalize_language_code(m.as_str()) {
                return Some(code);
            }
        }
    }

    for fmt in &book.formats {
        if let Some(caps) = RE_BRACKET_LANG.captures(&fmt.filename) {
            if let Some(m) = caps.name("tag") {
                if let Some(code) = normalize_language_code(m.as_str()) {
                    return Some(code);
                }
            }
        }
        if let Some(caps) = RE_FILENAME_LANG.captures(&fmt.filename) {
            if let Some(m) = caps.name("sep") {
                if let Some(code) = normalize_language_code(m.as_str()) {
                    return Some(code);
                }
            }
        }
    }

    detect_language_from_text(&combined)
}

impl BookService {
    /// Détecte la langue des livres de la bibliothèque (EPUB OPF, titre, fichier, texte) et met à jour la base.
    pub fn detect_and_update_languages(&self, overwrite: bool) -> VellumResult<LanguageScanReport> {
        let all_books = self.book_repo.find_all()?;
        let total_books = all_books.len();
        let mut updates: Vec<(String, Option<String>)> = Vec::new();
        let mut detected_count = 0;

        for book in &all_books {
            if !overwrite && book.language.is_some() {
                continue;
            }

            let mut meta_lang: Option<String> = None;
            for fmt in &book.formats {
                if fmt.format.eq_ignore_ascii_case("epub") {
                    let raw_path = Path::new(&fmt.filepath);
                    if raw_path
                        .components()
                        .any(|c| matches!(c, std::path::Component::ParentDir))
                    {
                        continue;
                    }
                    let path = if raw_path.is_relative() {
                        self.library_path.join(raw_path)
                    } else {
                        raw_path.to_path_buf()
                    };
                    if path.exists() {
                        let meta = self.metadata_service.extract_metadata(&path);
                        if meta.language.is_some() {
                            meta_lang = meta.language;
                            break;
                        }
                    }
                }
            }

            if let Some(lang) = detect_book_language(book, meta_lang.as_deref()) {
                detected_count += 1;
                if book.language.as_deref() != Some(lang.as_str()) {
                    updates.push((book.id.clone(), Some(lang)));
                }
            }
        }

        let updated_count = self.book_repo.update_language_batch(&updates)?;
        Ok(LanguageScanReport {
            total_books,
            detected_count,
            updated_count,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_and_flag() {
        assert_eq!(normalize_language_code("fr-FR").as_deref(), Some("fr"));
        assert_eq!(normalize_language_code("eng").as_deref(), Some("en"));
        assert_eq!(normalize_language_code("Français").as_deref(), Some("fr"));
        assert_eq!(language_flag("fr"), Some("🇫🇷"));
        assert_eq!(language_flag("en-US"), Some("🇬🇧"));
        assert_eq!(language_flag("ja"), Some("🇯🇵"));
    }

    #[test]
    fn test_detect_book_language_sources() {
        let b1 = Book::new("[Ben Hope-En-07] The Sacred Sword", "Scott Mariani");
        assert_eq!(detect_book_language(&b1, None).as_deref(), Some("en"));

        let b2 = Book::new("Les Misérables (FR)", "Victor Hugo");
        assert_eq!(detect_book_language(&b2, None).as_deref(), Some("fr"));

        let b3 = Book::new("Dune", "Frank Herbert");
        assert_eq!(
            detect_book_language(&b3, Some("en-US")).as_deref(),
            Some("en")
        );

        let b4 = Book::new("La Horde du Contrevent", "Alain Damasio");
        assert_eq!(detect_book_language(&b4, None).as_deref(), Some("fr"));

        // Ne doit pas confondre les mots "de", "en", "it" dans les titres avec DE/EN/IT
        let b5 = Book::new("Le Comte de Monte-Cristo", "Alexandre Dumas");
        assert_eq!(detect_book_language(&b5, None).as_deref(), Some("fr"));

        let b6 = Book::new("Voyage en Orient", "Gérard de Nerval");
        assert_eq!(detect_book_language(&b6, None).as_deref(), Some("fr"));

        let b7 = Book::new("Let It Go", "Author");
        assert_ne!(detect_book_language(&b7, None).as_deref(), Some("it"));

        // Ignore une balise OPF InDesign "ar" erronée sur un livre manifestement français ou anglais
        let b8 = Book::new("Charles Leclerc, le prodige", "Rémi Boudoul");
        assert_eq!(detect_book_language(&b8, Some("ar")).as_deref(), Some("fr"));

        let b9 = Book::new("[Sam Aston Investigations-En-01] Primordial", "David Wood");
        assert_eq!(detect_book_language(&b9, Some("ar")).as_deref(), Some("en"));

        let b10 = Book::new("VolleySpike-Aide-memoire-Marqueur 28-08-2023", "Bernard");
        assert_eq!(detect_book_language(&b10, None).as_deref(), Some("fr"));
    }
}
