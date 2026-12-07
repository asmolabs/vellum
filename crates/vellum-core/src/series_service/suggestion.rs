use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;
use vellum_domain::{Book, VellumError, VellumResult};

use super::{parse_bracket_series, SeriesService};

const SERIES_TITLE_RULES_KEY: &str = "series_title_rules";

static RE_BRACKET_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[[^\]]+\]\s*[-–—:_]*\s*").expect("valid regex"));

static RE_BRACKET_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?P<title>.+?)\s*\[(?P<inside>[^\]]+)\]\s*$").expect("valid regex")
});

static RE_PREFIX_TOME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?P<series>.+?)\s*[-–—,:]\s*(?:tome|vol(?:ume)?\.?|t\.?|#)\s*(?P<idx>\d+(?:\.\d+)?)\s*[-–—:]\s*(?P<title>.+)$",
    )
    .expect("valid regex")
});

static RE_COLON_TOME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?P<series>.+?)\s+(?:tome|vol(?:ume)?\.?|t\.?|#)\s*(?P<idx>\d+(?:\.\d+)?)\s*[:\-–—]\s*(?P<title>.+)$",
    )
    .expect("valid regex")
});

static RE_SUFFIX_PAREN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?P<title>.+?)\s*\((?P<series>[^()#]+?)(?:,?\s*(?:tome|vol(?:ume)?\.?|t\.?|#)\s*(?P<idx>\d+(?:\.\d+)?))\)\s*$",
    )
    .expect("valid regex")
});

/// Règle personnalisable d'extraction de série et de reformattage de titre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleSeriesRule {
    pub id: String,
    pub name: String,
    /// Expression régulière avec groupes nommés `(?P<series>...)`, `(?P<index>...)` (optionnel) et `(?P<title>...)` (optionnel).
    pub pattern: String,
    /// Modèle de renommage du titre (ex: `{title}` pour nettoyer, ou `[{series}] {title}` pour conserver les crochets).
    pub title_template: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

impl TitleSeriesRule {
    pub fn new(
        name: impl Into<String>,
        pattern: impl Into<String>,
        title_template: impl Into<String>,
    ) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            pattern: pattern.into(),
            title_template: title_template.into(),
            enabled: true,
        }
    }
}

/// Origine de la suggestion de série lors de l'import d'un livre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeriesSuggestionSource {
    CustomRule,
    TitleBracket,
    TitlePattern,
    LibraryAuthor,
    LibraryTitleMatch,
}

/// Une proposition individuelle de série (avec tome et titre reformatté éventuels).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesChoice {
    pub series: String,
    pub series_index: Option<f64>,
    pub clean_title: Option<String>,
    pub source: SeriesSuggestionSource,
    pub rule_name: Option<String>,
}

/// Suggestion de série (et de renommage de titre éventuel) pour un livre fraîchement importé.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesSuggestion {
    pub book_id: String,
    pub original_title: String,
    pub author: String,
    pub suggested_series: String,
    pub suggested_index: Option<f64>,
    pub suggested_clean_title: Option<String>,
    pub source: SeriesSuggestionSource,
    pub choices: Vec<SeriesChoice>,
    pub existing_series: Vec<String>,
}

fn format_index(idx: Option<f64>) -> String {
    match idx {
        Some(i) if i.fract() == 0.0 => format!("{}", i as i64),
        Some(i) => format!("{i:.1}"),
        None => String::new(),
    }
}

fn apply_title_template(
    template: &str,
    raw_title: &str,
    series: &str,
    index: Option<f64>,
    original_title: &str,
) -> Option<String> {
    let tpl = template.trim();
    if tpl.is_empty() {
        return None;
    }
    let idx_str = format_index(index);
    let rendered = tpl
        .replace("{title}", raw_title.trim())
        .replace("{series}", series.trim())
        .replace("{index}", &idx_str)
        .trim()
        .to_string();
    if rendered.is_empty() || rendered == original_title.trim() {
        None
    } else {
        Some(rendered)
    }
}

fn eval_custom_rule(rule: &TitleSeriesRule, original_title: &str) -> Option<SeriesChoice> {
    if !rule.enabled || rule.pattern.trim().is_empty() {
        return None;
    }
    let re = Regex::new(rule.pattern.trim()).ok()?;
    let caps = re.captures(original_title.trim())?;
    let series = caps
        .name("series")?
        .as_str()
        .trim_matches(&[' ', '-', '_', ':'] as &[_])
        .to_string();
    if series.is_empty() {
        return None;
    }
    let idx = caps
        .name("index")
        .or_else(|| caps.name("idx"))
        .and_then(|m| m.as_str().trim().parse::<f64>().ok());
    let raw_title = caps
        .name("title")
        .map(|m| m.as_str().trim().to_string())
        .unwrap_or_else(|| original_title.trim().to_string());
    let clean_title = apply_title_template(
        &rule.title_template,
        &raw_title,
        &series,
        idx,
        original_title,
    );
    Some(SeriesChoice {
        series,
        series_index: idx,
        clean_title,
        source: SeriesSuggestionSource::CustomRule,
        rule_name: Some(rule.name.clone()),
    })
}

/// Extrait une série, un index et un titre nettoyé éventuel depuis un titre de livre.
pub fn extract_series_from_title(
    title: &str,
) -> Option<(String, Option<f64>, Option<String>, SeriesSuggestionSource)> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. Motif entre crochets en début de titre (ex: [Ben Hope-En-07] The Sacred Sword)
    if let Some((series, idx, _lang)) = parse_bracket_series(trimmed) {
        let stripped = RE_BRACKET_PREFIX.replace(trimmed, "").trim().to_string();
        let clean_title = if !stripped.is_empty() && stripped != trimmed {
            Some(stripped)
        } else {
            None
        };
        return Some((
            series,
            idx,
            clean_title,
            SeriesSuggestionSource::TitleBracket,
        ));
    }

    // 1b. Motif entre crochets en fin de titre (ex: The Sacred Sword [Ben Hope-En-07])
    if let Some(caps) = RE_BRACKET_SUFFIX.captures(trimmed) {
        let inside = caps.name("inside")?.as_str().trim();
        let clean_head = caps.name("title")?.as_str().trim();
        let probe = format!("[{inside}] {clean_head}");
        if let Some((series, idx, _lang)) = parse_bracket_series(&probe) {
            let clean_title = if !clean_head.is_empty() && clean_head != trimmed {
                Some(clean_head.to_string())
            } else {
                None
            };
            return Some((
                series,
                idx,
                clean_title,
                SeriesSuggestionSource::TitleBracket,
            ));
        }
    }

    // 2. Motif préfixe avec séparateur (ex: Dune - Tome 2 - Le Messie de Dune)
    if let Some(caps) = RE_PREFIX_TOME.captures(trimmed) {
        let series = caps.name("series")?.as_str().trim().to_string();
        let clean = caps.name("title")?.as_str().trim().to_string();
        let idx: f64 = caps.name("idx")?.as_str().parse().ok()?;
        if !series.is_empty() && !clean.is_empty() {
            return Some((
                series,
                Some(idx),
                Some(clean),
                SeriesSuggestionSource::TitlePattern,
            ));
        }
    }

    // 3. Motif préfixe sans tiret avant Tome/# (ex: Fondation Tome 1 : Prélude)
    if let Some(caps) = RE_COLON_TOME.captures(trimmed) {
        let series = caps.name("series")?.as_str().trim().to_string();
        let clean = caps.name("title")?.as_str().trim().to_string();
        let idx: f64 = caps.name("idx")?.as_str().parse().ok()?;
        if !series.is_empty() && !clean.is_empty() {
            return Some((
                series,
                Some(idx),
                Some(clean),
                SeriesSuggestionSource::TitlePattern,
            ));
        }
    }

    // 4. Motif entre parenthèses en fin de titre (ex: Le Messie (Dune #2))
    if let Some(caps) = RE_SUFFIX_PAREN.captures(trimmed) {
        let clean = caps.name("title")?.as_str().trim().to_string();
        let series = caps
            .name("series")?
            .as_str()
            .trim_matches(&[' ', '-', ',', ':'] as &[_])
            .to_string();
        let idx: f64 = caps.name("idx")?.as_str().parse().ok()?;
        if !series.is_empty() && !clean.is_empty() {
            return Some((
                series,
                Some(idx),
                Some(clean),
                SeriesSuggestionSource::TitlePattern,
            ));
        }
    }

    None
}

fn is_unknown_author(author: &str) -> bool {
    let lower = author.trim().to_lowercase();
    lower.is_empty() || lower == "auteur inconnu" || lower == "unknown" || lower == "inconnu"
}

fn title_contains_series(title_lower: &str, series_lower: &str) -> bool {
    if let Some(pos) = title_lower.find(series_lower) {
        let before_ok = pos == 0
            || !title_lower[..pos]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric());
        let after_idx = pos + series_lower.len();
        let after_ok = after_idx >= title_lower.len()
            || !title_lower[after_idx..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric());
        before_ok && after_ok
    } else {
        false
    }
}

fn push_unique_choice(
    choices: &mut Vec<SeriesChoice>,
    seen: &mut HashSet<String>,
    choice: SeriesChoice,
) {
    let key = format!(
        "{}|{}|{}",
        choice.series.to_lowercase(),
        choice
            .series_index
            .map(|i| format!("{i:.2}"))
            .unwrap_or_default(),
        choice.clean_title.as_deref().unwrap_or("")
    );
    if seen.insert(key) {
        choices.push(choice);
    }
}

/// Valide une expression régulière de règle de titre (syntaxe regex).
pub fn validate_title_series_pattern(pattern: &str) -> Result<(), String> {
    Regex::new(pattern.trim())
        .map(|_| ())
        .map_err(|e| e.to_string())
}

impl SeriesService {
    /// Retourne les règles personnalisées de détection/formatage de titre pour les séries.
    pub fn get_title_series_rules(&self) -> Vec<TitleSeriesRule> {
        self.param_repo
            .get_value(SERIES_TITLE_RULES_KEY)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str::<Vec<TitleSeriesRule>>(&json).ok())
            .unwrap_or_default()
    }

    /// Sauvegarde les règles personnalisées de détection/formatage de titre.
    pub fn save_title_series_rules(&self, rules: &[TitleSeriesRule]) -> VellumResult<()> {
        let json = serde_json::to_string(rules)
            .map_err(|e| VellumError::System(format!("Sérialisation règles titre: {e}")))?;
        self.param_repo.set_value(SERIES_TITLE_RULES_KEY, &json)
    }

    /// Analyse un livre importé et propose une ou plusieurs séries (et éventuellement un titre nettoyé).
    pub fn suggest_series_for_book(&self, book: &Book) -> VellumResult<Option<SeriesSuggestion>> {
        let all_books = self.book_repo.find_all()?;
        let mut series_set = BTreeSet::new();
        for b in &all_books {
            if let Some(ref s) = b.series {
                let clean = s.trim();
                if !clean.is_empty() {
                    series_set.insert(clean.to_string());
                }
            }
        }
        let existing_series: Vec<String> = series_set.into_iter().collect();

        let mut choices: Vec<SeriesChoice> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();

        // 1. Règles personnalisées de l'utilisateur
        for rule in self.get_title_series_rules() {
            if let Some(choice) = eval_custom_rule(&rule, &book.title) {
                push_unique_choice(&mut choices, &mut seen, choice);
            }
        }

        // 2. Extraction intégrée depuis le titre
        if let Some((series, idx, clean_title, source)) = extract_series_from_title(&book.title) {
            if book.series.is_none() || clean_title.is_some() {
                push_unique_choice(
                    &mut choices,
                    &mut seen,
                    SeriesChoice {
                        series: book.series.clone().unwrap_or(series),
                        series_index: book.series_index.or(idx),
                        clean_title,
                        source,
                        rule_name: None,
                    },
                );
            }
        }

        if book.series.is_none() {
            // 3. Toutes les séries associées au même auteur dans la bibliothèque
            if !is_unknown_author(&book.author) {
                let author_norm = book.author.trim().to_lowercase();
                let mut counts: HashMap<String, usize> = HashMap::new();
                for b in &all_books {
                    if b.id == book.id {
                        continue;
                    }
                    if b.author.trim().to_lowercase() == author_norm {
                        if let Some(ref s) = b.series {
                            let clean = s.trim();
                            if !clean.is_empty() {
                                *counts.entry(clean.to_string()).or_insert(0) += 1;
                            }
                        }
                    }
                }
                let mut author_series: Vec<(String, usize)> = counts.into_iter().collect();
                author_series.sort_by(|(sa, ca), (sb, cb)| cb.cmp(ca).then_with(|| sa.cmp(sb)));
                for (series_name, _) in author_series {
                    push_unique_choice(
                        &mut choices,
                        &mut seen,
                        SeriesChoice {
                            series: series_name,
                            series_index: None,
                            clean_title: None,
                            source: SeriesSuggestionSource::LibraryAuthor,
                            rule_name: None,
                        },
                    );
                }
            }

            // 4. Rapprochement avec des noms de séries existants présents dans le titre
            let title_lower = book.title.to_lowercase();
            let mut matched_series: Vec<&String> = existing_series
                .iter()
                .filter(|s| {
                    s.chars().count() >= 4 && title_contains_series(&title_lower, &s.to_lowercase())
                })
                .collect();
            matched_series.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
            for matched in matched_series {
                push_unique_choice(
                    &mut choices,
                    &mut seen,
                    SeriesChoice {
                        series: matched.clone(),
                        series_index: None,
                        clean_title: None,
                        source: SeriesSuggestionSource::LibraryTitleMatch,
                        rule_name: None,
                    },
                );
            }
        }

        let Some(primary) = choices.first().cloned() else {
            return Ok(None);
        };

        Ok(Some(SeriesSuggestion {
            book_id: book.id.clone(),
            original_title: book.title.clone(),
            author: book.author.clone(),
            suggested_series: primary.series,
            suggested_index: primary.series_index,
            suggested_clean_title: primary.clean_title,
            source: primary.source,
            choices,
            existing_series,
        }))
    }

    /// Applique la suggestion de série (et le renommage optionnel du titre) sur un livre.
    pub fn apply_series_suggestion(
        &self,
        book_id: &str,
        series: &str,
        series_index: Option<f64>,
        new_title: Option<&str>,
    ) -> VellumResult<Book> {
        let mut book = self
            .book_repo
            .find_by_id(book_id)?
            .ok_or_else(|| VellumError::NotFound(format!("Livre introuvable: {book_id}")))?;

        let prev_series = book.series.clone();
        let prev_series_index = book.series_index;
        let clean_series = series.trim();
        book.series = if clean_series.is_empty() {
            None
        } else {
            Some(clean_series.to_string())
        };
        book.series_index = series_index;

        let chosen_title = new_title.map(str::trim).filter(|t| !t.is_empty());
        if let Some(t) = chosen_title {
            // Respect the title the user picked: keep its own bracket prefix (e.g. a custom rule
            // template) and only add the series prefix when it has none.
            book.title = super::apply_series_title_prefix(
                t,
                book.series.as_deref(),
                book.series_index,
                false,
            );
        } else if book.series != prev_series || book.series_index != prev_series_index {
            book.title = super::retitle_for_series_change(
                &book.title,
                prev_series.as_deref(),
                book.series.as_deref(),
                book.series_index,
            );
        }

        let saved = self.book_repo.save(&book)?;

        self.sync.record(vellum_domain::SyncAction::BookUpdated {
            book: saved.clone(),
            tags: saved.tags.clone(),
        });

        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BookService, ConversionService, MetadataService, PluginService};
    use tempfile::TempDir;
    use vellum_domain::Book;
    use vellum_storage::{BookRepository, Database, ParamRepository, TagRepository};

    #[test]
    fn test_extract_series_from_title_patterns() {
        let (s1, i1, t1, src1) =
            extract_series_from_title("[Ben Hope-En-07] The Sacred Sword").unwrap();
        assert_eq!(s1, "Ben Hope");
        assert_eq!(i1, Some(7.0));
        assert_eq!(t1.as_deref(), Some("The Sacred Sword"));
        assert_eq!(src1, SeriesSuggestionSource::TitleBracket);

        let (s1b, i1b, t1b, _) =
            extract_series_from_title("The Sacred Sword [Ben Hope-En-07]").unwrap();
        assert_eq!(s1b, "Ben Hope");
        assert_eq!(i1b, Some(7.0));
        assert_eq!(t1b.as_deref(), Some("The Sacred Sword"));

        let (s2, i2, t2, src2) =
            extract_series_from_title("Dune - Tome 2 - Le Messie de Dune").unwrap();
        assert_eq!(s2, "Dune");
        assert_eq!(i2, Some(2.0));
        assert_eq!(t2.as_deref(), Some("Le Messie de Dune"));
        assert_eq!(src2, SeriesSuggestionSource::TitlePattern);

        let (s3, i3, t3, src3) =
            extract_series_from_title("La Quête d'Ewilan (Ewilan #1)").unwrap();
        assert_eq!(s3, "Ewilan");
        assert_eq!(i3, Some(1.0));
        assert_eq!(t3.as_deref(), Some("La Quête d'Ewilan"));
        assert_eq!(src3, SeriesSuggestionSource::TitlePattern);

        let (s4, i4, t4, _) =
            extract_series_from_title("Fondation Tome 3 : Seconde Fondation").unwrap();
        assert_eq!(s4, "Fondation");
        assert_eq!(i4, Some(3.0));
        assert_eq!(t4.as_deref(), Some("Seconde Fondation"));

        assert!(extract_series_from_title("1984").is_none());
    }

    #[test]
    fn test_suggest_multiple_author_choices_and_custom_title_rule() {
        let tmp = TempDir::new().unwrap();
        let db = Database::open_in_memory().unwrap();
        let book_repo = BookRepository::new(db.clone());
        let tag_repo = TagRepository::new(db.clone());
        let param_repo = ParamRepository::new(db);
        let plugin_svc = PluginService::new(param_repo.clone(), None);
        let svc = BookService::new(
            book_repo.clone(),
            param_repo,
            tag_repo,
            MetadataService::new(plugin_svc.clone()),
            plugin_svc.clone(),
            ConversionService::new(plugin_svc),
            tmp.path().to_path_buf(),
        );

        let mut b1 = Book::new("Dune", "Frank Herbert");
        b1.series = Some("Dune".to_string());
        book_repo.save(&b1).unwrap();

        let mut b2 = Book::new("La Mort blanche", "Frank Herbert");
        b2.series = Some("Cycle des Saboteurs".to_string());
        book_repo.save(&b2).unwrap();

        let imported = Book::new("Les Enfants de Dune", "Frank Herbert");
        let saved_imported = book_repo.save(&imported).unwrap();

        let suggestion = svc
            .series()
            .suggest_series_for_book(&saved_imported)
            .unwrap()
            .unwrap();
        assert_eq!(suggestion.choices.len(), 2);

        // Règle personnalisée conservant les crochets dans le titre si souhaité
        let rule = TitleSeriesRule::new(
            "Garder crochets",
            r"^\[(?P<series>[^-\]]+)-(?P<index>\d+)\]\s*(?P<title>.+)$",
            "[{series}] {title}",
        );
        svc.series().save_title_series_rules(&[rule]).unwrap();

        let bracket_book = book_repo
            .save(&Book::new(
                "[Fondation-02] Fondation et Empire",
                "Isaac Asimov",
            ))
            .unwrap();
        let s_custom = svc
            .series()
            .suggest_series_for_book(&bracket_book)
            .unwrap()
            .unwrap();
        assert_eq!(s_custom.suggested_series, "Fondation");
        assert_eq!(s_custom.suggested_index, Some(2.0));
        assert_eq!(
            s_custom.suggested_clean_title.as_deref(),
            Some("[Fondation] Fondation et Empire")
        );
        assert!(s_custom.choices.len() >= 2);
    }
}
