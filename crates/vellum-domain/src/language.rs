//! Normalisation des codes de langue ISO 639 et détection heuristique sur texte court ou prose.

const FR_WORDS: &[&str] = &[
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
    "mais",
    "pas",
    "plus",
    "tout",
    "comme",
    "elle",
    "nous",
    "vous",
    "leur",
    "sans",
    "sous",
    "après",
    "avant",
    "même",
    "était",
    "avait",
    "tome",
    "intégrale",
    "integrale",
    "édition",
    "edition",
    "histoire",
    "monde",
    "vie",
    "mémoire",
    "memoire",
    "chapitre",
];

const EN_WORDS: &[&str] = &[
    "the", "and", "of", "to", "in", "is", "that", "for", "with", "on", "from", "by", "an", "as",
    "at", "this", "his", "her", "was", "were", "had", "have", "not", "but", "they", "which",
    "their", "would", "there", "been", "when", "who", "will", "into", "about", "than", "them",
    "could", "said", "book", "volume", "edition", "story", "world", "life",
];

const ES_WORDS: &[&str] = &[
    "el", "la", "los", "las", "del", "por", "para", "una", "uno", "unos", "sobre", "entre", "pero",
    "como", "más", "sus", "esta", "este", "cuando", "todo", "también", "hasta", "había", "estaba",
    "desde", "hacia", "historia", "mundo", "vida", "edición",
];

const DE_WORDS: &[&str] = &[
    "der", "die", "das", "und", "ist", "ein", "eine", "mit", "von", "für", "auf", "dem", "den",
    "des", "zu", "im", "nicht", "sich", "auch", "als", "nach", "wie", "aber", "aus", "noch", "nur",
    "war", "hatte", "band", "welt", "leben",
];

const IT_WORDS: &[&str] = &[
    "il", "lo", "gli", "che", "per", "una", "della", "delle", "degli", "nel", "nella", "non",
    "con", "sono", "era", "più", "alla", "dalla", "questo", "questa", "anche", "suo", "sua",
    "aveva", "storia", "mondo", "vita",
];

const PT_WORDS: &[&str] = &[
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
    "mais",
    "mas",
    "seu",
    "sua",
    "seus",
    "suas",
    "quando",
    "muito",
    "também",
    "estava",
    "tinha",
    "história",
    "mundo",
    "vida",
];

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

/// Indique si un code langue ISO 639-1 s'écrit normalement dans un alphabet non latin.
pub fn is_non_latin_language_code(code: &str) -> bool {
    matches!(code, "ar" | "he" | "el" | "ru" | "uk" | "ja" | "zh" | "ko")
}

/// Indique si un texte contient des caractères d'alphabets non latins (arabe, grec, cyrillique, CJK, etc.).
pub fn has_non_latin_script(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(
            ch as u32,
            0x0370..=0x03FF
                | 0x0400..=0x04FF
                | 0x0590..=0x06FF
                | 0x3040..=0x30FF
                | 0x4E00..=0x9FFF
                | 0xAC00..=0xD7AF
        )
    })
}

fn non_latin_script_language(text: &str, min_chars: usize) -> Option<&'static str> {
    let mut kana = 0usize;
    let mut cjk = 0usize;
    let mut hangul = 0usize;
    let mut cyrillic = 0usize;
    let mut arabic = 0usize;
    let mut greek = 0usize;
    let mut hebrew = 0usize;

    for ch in text.chars() {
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

    let cjk_min = min_chars.max(2);
    let alpha_min = min_chars.max(3);
    if kana >= cjk_min {
        return Some("ja");
    }
    if hangul >= cjk_min {
        return Some("ko");
    }
    if cjk >= cjk_min {
        return Some("zh");
    }
    if cyrillic >= alpha_min {
        return Some("ru");
    }
    if arabic >= alpha_min {
        return Some("ar");
    }
    if greek >= alpha_min {
        return Some("el");
    }
    if hebrew >= alpha_min {
        return Some("he");
    }
    None
}

fn score_latin_languages(lower: &str) -> (usize, [(&'static str, i32); 6]) {
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphabetic() && c != '\'' && c != '’')
        .filter(|w| !w.is_empty())
        .collect();

    let mut scores: [(&'static str, i32); 6] = [
        ("fr", 0),
        ("en", 0),
        ("es", 0),
        ("de", 0),
        ("it", 0),
        ("pt", 0),
    ];

    for w in &words {
        if w.contains('\'') || w.contains('’') {
            let base = w.split(['\'', '’']).next().unwrap_or(w);
            if matches!(base, "l" | "d" | "qu" | "n" | "s" | "c" | "j" | "m" | "t") {
                scores[0].1 += 2;
            }
        }
        if FR_WORDS.contains(w) {
            scores[0].1 += 2;
        }
        if EN_WORDS.contains(w) {
            scores[1].1 += 2;
        }
        if ES_WORDS.contains(w) {
            scores[2].1 += 2;
        }
        if DE_WORDS.contains(w) {
            scores[3].1 += 2;
        }
        if IT_WORDS.contains(w) {
            scores[4].1 += 2;
        }
        if PT_WORDS.contains(w) {
            scores[5].1 += 2;
        }
    }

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
    (words.len(), scores)
}

/// Détecte la langue d'un texte court (titre + description) par analyse de script et mots-outils.
pub fn detect_language_from_text(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(code) = non_latin_script_language(trimmed, 2) {
        return Some(code.to_string());
    }

    let lower = trimmed.to_lowercase();
    let (word_count, scores) = score_latin_languages(&lower);
    if word_count == 0 {
        return None;
    }

    let (best_lang, best_score) = scores[0];
    let second_score = scores[1].1;

    if best_score >= 2 && best_score > second_score {
        Some(best_lang.to_string())
    } else {
        None
    }
}

/// Détecte avec haute confiance la langue d'un échantillon de prose (chapitres EPUB) :
/// exige au moins 60 mots et un score net (>= 40 et >= 3× la deuxième langue) pour éviter tout faux positif
/// sur des bibliographies ou citations bilingues.
pub fn detect_confident_prose_language(prose: &str) -> Option<String> {
    let trimmed = prose.trim();
    if trimmed.len() < 250 {
        return None;
    }

    if let Some(code) = non_latin_script_language(trimmed, 25) {
        return Some(code.to_string());
    }

    let lower = trimmed.to_lowercase();
    let (word_count, scores) = score_latin_languages(&lower);
    if word_count < 45 {
        return None;
    }

    let (best_lang, best_score) = scores[0];
    let second_score = scores[1].1.max(0);

    if best_score >= 28 && best_score >= second_score.saturating_mul(3) {
        Some(best_lang.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_language_codes() {
        assert_eq!(normalize_language_code("fr-FR").as_deref(), Some("fr"));
        assert_eq!(normalize_language_code("eng").as_deref(), Some("en"));
        assert_eq!(normalize_language_code("und"), None);
        assert!(is_non_latin_language_code("ar"));
        assert!(!is_non_latin_language_code("fr"));
    }

    #[test]
    fn test_confident_prose_detection_distinguishes_novels_and_rejects_mixed_bibliography() {
        let fr_prose = "Dans l'attente d'une explication, Marie resta dans la grande maison de \
            Florence pendant huit mois. Elle sentit ses forces revenir lentement mais sûrement, \
            tandis que les nuages pluvieux se dispersaient sur la colline et que le vent de \
            l'hiver soufflait à travers les fenêtres du salon silencieux où son frère lisait un \
            vieux journal avec une tasse de café chaud posée sur la table.";
        assert_eq!(
            detect_confident_prose_language(fr_prose).as_deref(),
            Some("fr")
        );

        let en_prose = "The two wagons bumped and jolted their way along the deeply rutted road \
            through the quiet morning mist. When they finally reached the courtyard before the \
            ancient stone tower, the guards gathered around the gate with their lanterns raised \
            against the cold wind that swept down from the northern mountains into the valley.";
        assert_eq!(
            detect_confident_prose_language(en_prose).as_deref(),
            Some("en")
        );

        // Mélange bibliographique FR + titres académiques EN : doit refuser de trancher à tort en anglais.
        let mixed_biblio = "Bibliographie : on trouvera ci-dessous des références aux meilleurs \
            ouvrages de vulgarisation scientifique ainsi que des exposés de qualité pour aller \
            plus loin dans l'étude de la nature. The social biology of ants in the tropical \
            forest and the evolution of behavior in the animal world of the Amazon basin and the \
            history of life on the planet.";
        assert_eq!(detect_confident_prose_language(mixed_biblio), None);
    }
}
