use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;
use vellum_domain::{Book, VellumResult};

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

/// Normalise un code ou nom de langue (BCP-47, ISO 639-1/2, libellé) vers un code ISO 639-1 minuscule.
pub fn normalize_language_code(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let primary = trimmed
        .split(['-', '_', ';', ','])
        .next()
        .unwrap_or(trimmed)
        .trim()
        .to_lowercase();

    let normalized = match primary.as_str() {
        "fr" | "fre" | "fra" | "vf" | "vostfr" | "french" | "français" | "francais" => "fr",
        "en" | "eng" | "us" | "gb" | "english" | "anglais" => "en",
        "es" | "spa" | "spanish" | "español" | "espanol" | "espagnol" => "es",
        "de" | "deu" | "ger" | "german" | "deutsch" | "allemand" => "de",
        "it" | "ita" | "italian" | "italiano" | "italien" => "it",
        "pt" | "por" | "br" | "portuguese" | "português" | "portugues" | "portugais" => "pt",
        "ja" | "jp" | "jpn" | "japanese" | "japonais" => "ja",
        "zh" | "cn" | "zho" | "chi" | "chinese" | "chinois" => "zh",
        "ko" | "kr" | "kor" | "korean" | "coréen" | "coreen" => "ko",
        "ru" | "rus" | "russian" | "russe" => "ru",
        "nl" | "nld" | "dut" | "dutch" | "nederlands" | "néerlandais" | "neerlandais" => "nl",
        "pl" | "pol" | "polish" | "polski" | "polonais" => "pl",
        "ar" | "ara" | "arabic" | "arabe" => "ar",
        "sv" | "swe" | "swedish" | "svenska" | "suédois" => "sv",
        "no" | "nor" | "nob" | "nno" | "norwegian" | "norvégien" => "no",
        "da" | "dan" | "danish" | "dansk" | "danois" => "da",
        "fi" | "fin" | "finnish" | "suomi" | "finnois" => "fi",
        "tr" | "tur" | "turkish" | "türkçe" | "turc" => "tr",
        "el" | "ell" | "gre" | "greek" | "grec" => "el",
        "cs" | "ces" | "cze" | "czech" | "tchèque" => "cs",
        "hu" | "hun" | "hungarian" | "hongrois" => "hu",
        "ro" | "ron" | "rum" | "romanian" | "roumain" => "ro",
        "uk" | "ukr" | "ukrainian" | "ukrainien" => "uk",
        "he" | "heb" | "iw" | "hebrew" | "hébreu" => "he",
        "und" | "unknown" | "vo" => return None,
        other if other.len() == 2 && other.chars().all(|c| c.is_ascii_alphabetic()) => {
            return Some(other.to_string());
        }
        _ => return None,
    };

    Some(normalized.to_string())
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

/// Détecte la langue d'un texte court (titre + description) par analyse de script et mots-outils.
pub fn detect_language_from_text(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. Détection par alphabet / script non latin
    let mut kana = 0usize;
    let mut cjk = 0usize;
    let mut hangul = 0usize;
    let mut cyrillic = 0usize;
    let mut arabic = 0usize;
    let mut greek = 0usize;
    let mut hebrew = 0usize;

    for ch in trimmed.chars() {
        match ch as u32 {
            0x3040..=0x30FF => kana += 1,
            0x4E00..=0x9FFF => cjk += 1,
            0xAC00..=0xD7AF => hangul += 1,
            0x0400..=0x04FF => cyrillic += 1,
            0x0600..=0x06FF => arabic += 1,
            0x0370..=0x03FF => greek += 1,
            0x0590..=0x05FF => hebrew += 1,
            _ => {}
        }
    }

    if kana >= 2 {
        return Some("ja".to_string());
    }
    if hangul >= 2 {
        return Some("ko".to_string());
    }
    if cjk >= 2 {
        return Some("zh".to_string());
    }
    if cyrillic >= 3 {
        return Some("ru".to_string());
    }
    if arabic >= 3 {
        return Some("ar".to_string());
    }
    if greek >= 3 {
        return Some("el".to_string());
    }
    if hebrew >= 3 {
        return Some("he".to_string());
    }

    // 2. Détection par mots-outils et diacritiques pour les langues latines
    let lower = trimmed.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphabetic() && c != '\'' && c != '’')
        .filter(|w| !w.is_empty())
        .collect();

    if words.is_empty() {
        return None;
    }

    let fr_words = [
        "le",
        "la",
        "les",
        "un",
        "une",
        "des",
        "du",
        "de",
        "d",
        "et",
        "est",
        "en",
        "dans",
        "pour",
        "avec",
        "sur",
        "par",
        "qui",
        "que",
        "au",
        "aux",
        "ce",
        "cette",
        "ces",
        "son",
        "sa",
        "ses",
        "tome",
        "intégrale",
        "integrale",
        "édition",
        "edition",
        "histoire",
        "monde",
        "vie",
    ];
    let en_words = [
        "the", "and", "of", "to", "in", "is", "that", "for", "with", "on", "from", "by", "an",
        "as", "at", "this", "his", "her", "book", "volume", "edition", "story", "world", "life",
    ];
    let es_words = [
        "el", "la", "los", "las", "del", "por", "para", "una", "uno", "unos", "sobre", "entre",
        "historia", "mundo", "vida", "edición",
    ];
    let de_words = [
        "der", "die", "das", "und", "ist", "ein", "eine", "mit", "von", "für", "auf", "dem", "den",
        "des", "zu", "im", "band", "welt", "leben",
    ];
    let it_words = [
        "il", "lo", "gli", "che", "per", "una", "della", "delle", "degli", "nel", "nella",
        "storia", "mondo", "vita",
    ];
    let pt_words = [
        "não",
        "com",
        "uma",
        "para",
        "dos",
        "das",
        "pelo",
        "pela",
        "sobre",
        "entre",
        "história",
        "mundo",
        "vida",
    ];

    let mut scores: [(&str, i32); 6] = [
        ("fr", 0),
        ("en", 0),
        ("es", 0),
        ("de", 0),
        ("it", 0),
        ("pt", 0),
    ];

    for w in &words {
        // Gestion des élisions françaises (l'homme, d'une, qu'il...)
        let base = w.split(['\'', '’']).next().unwrap_or(w);
        if base == "l" || base == "d" || base == "qu" || base == "n" || base == "s" {
            scores[0].1 += 2;
        }
        if fr_words.contains(w) {
            scores[0].1 += 2;
        }
        if en_words.contains(w) {
            scores[1].1 += 2;
        }
        if es_words.contains(w) {
            scores[2].1 += 2;
        }
        if de_words.contains(w) {
            scores[3].1 += 2;
        }
        if it_words.contains(w) {
            scores[4].1 += 2;
        }
        if pt_words.contains(w) {
            scores[5].1 += 2;
        }
    }

    // Bonus diacritiques caractéristiques
    for ch in lower.chars() {
        match ch {
            'é' | 'è' | 'ê' | 'à' | 'ç' | 'œ' | 'ù' | 'î' | 'ô' => scores[0].1 += 1,
            'ñ' | '¿' | '¡' => scores[2].1 += 3,
            'ä' | 'ö' | 'ü' | 'ß' => scores[3].1 += 2,
            'ã' | 'õ' => scores[5].1 += 3,
            _ => {}
        }
    }

    scores.sort_by_key(|a| std::cmp::Reverse(a.1));
    let (best_lang, best_score) = scores[0];
    let second_score = scores[1].1;

    if best_score >= 2 && best_score > second_score {
        Some(best_lang.to_string())
    } else {
        None
    }
}

/// Détecte la langue d'un livre en combinant métadonnées, titre/nom de fichier et heuristique texte.
pub fn detect_book_language(book: &Book, metadata_lang: Option<&str>) -> Option<String> {
    if let Some(raw) = metadata_lang {
        if let Some(code) = normalize_language_code(raw) {
            return Some(code);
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

    let combined = match book.description.as_deref() {
        Some(desc) if !desc.trim().is_empty() => format!("{} {}", book.title, desc),
        _ => book.title.clone(),
    };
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
    }
}
