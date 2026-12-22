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

/// Origine de la suggestion de série lors de l'import ou de l'analyse d'un livre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeriesSuggestionSource {
    AiAssistant,
    CustomRule,
    TitleBracket,
    TitlePattern,
    LibraryAuthor,
    LibraryTitleMatch,
}

/// Résultat structuré d'une analyse bibliographique par l'assistant IA (`agy`, `claude`, etc.).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AiSeriesAnalysis {
    pub is_series: bool,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    pub clean_title: Option<String>,
    pub corrected_author: Option<String>,
    pub reason: Option<String>,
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
    let raw_title = caps.name("title").map_or_else(
        || original_title.trim().to_string(),
        |m| m.as_str().trim().to_string(),
    );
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
                .is_some_and(char::is_alphanumeric);
        let after_idx = pos + series_lower.len();
        let after_ok = after_idx >= title_lower.len()
            || !title_lower[after_idx..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric);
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
            .ok_or_else(|| VellumError::BookNotFound(book_id.to_string()))?;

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

    /// Interroge le moteur IA configuré (`agy`, `claude`, `gemini`, CLI personnalisé ou HTTP)
    /// pour identifier la série, le numéro de tome et le titre propre d'un livre.
    pub fn analyze_book_series_with_ai(
        &self,
        book: &Book,
        ai_config: &vellum_domain::AiAssistantConfig,
    ) -> VellumResult<AiSeriesAnalysis> {
        let all_books = self.book_repo.find_all()?;
        let mut all_series_set = BTreeSet::new();
        let target_author_key = author_words_key(&book.author);
        let mut author_series_volumes: BTreeMap<String, Vec<String>> = BTreeMap::new();

        for b in &all_books {
            if let Some(ref s) = b.series {
                let clean_s = s.trim();
                if clean_s.is_empty() {
                    continue;
                }
                all_series_set.insert(clean_s.to_string());
                if b.id != book.id
                    && !target_author_key.is_empty()
                    && author_words_key(&b.author) == target_author_key
                {
                    let entry = author_series_volumes
                        .entry(clean_s.to_string())
                        .or_default();
                    if let Some(idx) = b.series_index {
                        let lbl = format_index(Some(idx));
                        if !lbl.is_empty() && !entry.contains(&lbl) {
                            entry.push(lbl);
                        }
                    }
                }
            }
        }

        let existing_series: Vec<String> = all_series_set.into_iter().collect();

        let author_series_summary = if author_series_volumes.is_empty() {
            "Aucune série enregistrée pour cet auteur dans la bibliothèque.".to_string()
        } else {
            author_series_volumes
                .into_iter()
                .map(|(s, mut vols)| {
                    vols.sort_by(|a, b| {
                        a.parse::<f64>()
                            .unwrap_or(0.0)
                            .partial_cmp(&b.parse::<f64>().unwrap_or(0.0))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                    if vols.is_empty() {
                        format!("- {s}")
                    } else {
                        let sample: Vec<String> = vols.into_iter().take(20).collect();
                        format!("- {s} (tomes déjà présents: {})", sample.join(", "))
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        };

        let plain_desc = book
            .description
            .as_deref()
            .map(|d| {
                ammonia::Builder::new()
                    .tags(HashSet::new())
                    .clean(d)
                    .to_string()
            })
            .unwrap_or_default();
        let desc_excerpt: String = plain_desc.trim().chars().take(500).collect();
        let filename_hint = book.formats.first().map_or("", |f| f.filename.as_str());
        let lang_hint = book.language.as_deref().unwrap_or("inconnue");

        let system_prompt = "Tu es un bibliothécaire expert en séries littéraires (francophones et anglophones). \
À partir des métadonnées d'un ebook, détermine s'il appartient à une série de livres, son numéro exact de tome, et son titre propre nettoyé. \
RÈGLES STRICTES : \
1. Réponds UNIQUEMENT par un objet JSON valide, sans texte autour ni balises markdown. \
2. Si une série correspond à l'une des séries existantes de l'auteur dans la bibliothèque fournie, RÉUTILISE EXACTEMENT son nom orthographié à l'identique. \
3. Si c'est un roman indépendant (standalone), mets \"is_series\": false, \"series\": null, \"series_index\": null. \
4. Dans \"clean_title\", donne le titre pur de l'ouvrage dans sa langue, SANS préfixe de série entre crochets, SANS mention \"Tome X\" / \"Book X\" / \"Vol. X\", SANS répétition du nom d'auteur ni extension de fichier. \
5. Dans \"corrected_author\", indique le vrai nom \"Prénom Nom\" uniquement si l'auteur actuel est vide, \"Auteur inconnu\" ou manifestement inversé/bruité ; sinon null. \
Schéma JSON attendu : {\"is_series\": boolean, \"series\": string|null, \"series_index\": number|null, \"clean_title\": string, \"corrected_author\": string|null, \"reason\": string}";

        let user_prompt = format!(
            "Métadonnées du livre :\n\
- Titre actuel : {}\n\
- Auteur actuel : {}\n\
- Langue : {}\n\
- Série déjà présente dans le fichier : {}\n\
- Tome déjà présent dans le fichier : {}\n\
- Nom de fichier : {}\n\
- Éditeur / Date / ISBN : {} / {} / {}\n\
- Résumé (extrait) : {}\n\n\
Séries existantes de cet auteur dans la bibliothèque Vellum :\n{}",
            book.title.trim(),
            book.author.trim(),
            lang_hint,
            book.series.as_deref().unwrap_or("(aucune)"),
            book.series_index
                .map_or_else(|| "(aucun)".to_string(), |i| format_index(Some(i))),
            filename_hint,
            book.publisher.as_deref().unwrap_or("-"),
            book.publish_date.as_deref().unwrap_or("-"),
            book.isbn.as_deref().unwrap_or("-"),
            if desc_excerpt.is_empty() {
                "(aucun)"
            } else {
                &desc_excerpt
            },
            author_series_summary
        );

        let mut client =
            vellum_plugins::translator::llm_client::LlmClient::from_ai_config(ai_config, 0.1);
        client.timeout = std::time::Duration::from_secs(45);
        let raw_response = client.chat(system_prompt, &user_prompt)?;

        let mut analysis = parse_ai_series_analysis(&raw_response)?;

        // Aligner la casse / graphie sur une série déjà existante dans la bibliothèque
        if let Some(ref ai_series) = analysis.series {
            if let Some(existing) = existing_series
                .iter()
                .find(|s| s.eq_ignore_ascii_case(ai_series.trim()))
            {
                analysis.series = Some(existing.clone());
            }
        }

        // S'assurer que clean_title ne garde pas de préfixe entre crochets redondant
        if let Some(ref ct) = analysis.clean_title {
            let stripped = RE_BRACKET_PREFIX.replace(ct.trim(), "").trim().to_string();
            if !stripped.is_empty() {
                analysis.clean_title = Some(stripped);
            }
        }

        Ok(analysis)
    }

    /// Combine l'analyse IA et les règles déterministes pour produire une `SeriesSuggestion` complète.
    pub fn suggest_series_for_book_with_ai(
        &self,
        book: &Book,
        ai_config: &vellum_domain::AiAssistantConfig,
    ) -> VellumResult<Option<SeriesSuggestion>> {
        let det = self.suggest_series_for_book(book)?;
        let analysis = self.analyze_book_series_with_ai(book, ai_config)?;

        let all_existing = if let Some(ref d) = det {
            d.existing_series.clone()
        } else {
            let mut set = BTreeSet::new();
            for b in self.book_repo.find_all()? {
                if let Some(s) = b.series {
                    let c = s.trim();
                    if !c.is_empty() {
                        set.insert(c.to_string());
                    }
                }
            }
            set.into_iter().collect()
        };

        let mut choices = Vec::new();
        let mut seen = HashSet::new();

        if analysis.is_series {
            if let Some(series_name) = analysis
                .series
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let clean_title = analysis
                    .clean_title
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(String::from);
                push_unique_choice(
                    &mut choices,
                    &mut seen,
                    SeriesChoice {
                        series: series_name.to_string(),
                        series_index: analysis.series_index.or(book.series_index),
                        clean_title,
                        source: SeriesSuggestionSource::AiAssistant,
                        rule_name: Some(analysis.reason.unwrap_or_else(|| "✨ IA".to_string())),
                    },
                );
            }
        }

        if let Some(det_sugg) = det {
            for c in det_sugg.choices {
                push_unique_choice(&mut choices, &mut seen, c);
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
            existing_series: all_existing,
        }))
    }

    /// Utilisé automatiquement lors de l'import d'un livre :
    /// - Si une règle déterministe explicite du titre (`[Série-01]`, `Tome X`, règle regex) a déjà trouvé la série et le tome, on la retourne immédiatement.
    /// - Sinon, si l'option IA à l'import est activée et que le moteur IA est prêt, on interroge l'IA en repli gracieux.
    pub fn suggest_series_on_import(
        &self,
        book: &Book,
        ai_config: &vellum_domain::AiAssistantConfig,
    ) -> VellumResult<Option<SeriesSuggestion>> {
        let det = self.suggest_series_for_book(book)?;
        let has_explicit_title_match = det.as_ref().is_some_and(|d| {
            matches!(
                d.source,
                SeriesSuggestionSource::CustomRule
                    | SeriesSuggestionSource::TitleBracket
                    | SeriesSuggestionSource::TitlePattern
            ) && d.suggested_index.is_some()
        });

        if has_explicit_title_match {
            return Ok(det);
        }

        if !ai_config.auto_suggest_series_on_import
            || !crate::SettingsService::is_ai_backend_ready(ai_config)
        {
            return Ok(det);
        }

        match self.analyze_book_series_with_ai(book, ai_config) {
            Ok(analysis) => {
                if !analysis.is_series {
                    // L'IA confirme que c'est un roman indépendant : ne pas ouvrir de modale inutile
                    // sauf si une règle explicite sur le titre avait matché.
                    let keep_det = det.filter(|d| {
                        matches!(
                            d.source,
                            SeriesSuggestionSource::CustomRule
                                | SeriesSuggestionSource::TitleBracket
                                | SeriesSuggestionSource::TitlePattern
                        )
                    });
                    return Ok(keep_det);
                }

                let Some(series_name) = analysis
                    .series
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    return Ok(det);
                };

                let all_existing = if let Some(ref d) = det {
                    d.existing_series.clone()
                } else {
                    let mut set = BTreeSet::new();
                    for b in self.book_repo.find_all()? {
                        if let Some(s) = b.series {
                            let c = s.trim();
                            if !c.is_empty() {
                                set.insert(c.to_string());
                            }
                        }
                    }
                    set.into_iter().collect()
                };

                let mut choices = Vec::new();
                let mut seen = HashSet::new();
                let clean_title = analysis
                    .clean_title
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(String::from);

                push_unique_choice(
                    &mut choices,
                    &mut seen,
                    SeriesChoice {
                        series: series_name.to_string(),
                        series_index: analysis.series_index.or(book.series_index),
                        clean_title,
                        source: SeriesSuggestionSource::AiAssistant,
                        rule_name: Some(analysis.reason.unwrap_or_else(|| "✨ IA".to_string())),
                    },
                );

                if let Some(det_sugg) = det {
                    for c in det_sugg.choices {
                        push_unique_choice(&mut choices, &mut seen, c);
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
                    existing_series: all_existing,
                }))
            }
            Err(e) => {
                tracing::warn!("Suggestion IA à l'import indisponible (repli déterministe) : {e}");
                Ok(det)
            }
        }
    }
}

use std::collections::BTreeMap;

fn author_words_key(author: &str) -> Vec<String> {
    if is_unknown_author(author) {
        return Vec::new();
    }
    let mut words: Vec<String> = author
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 2)
        .map(String::from)
        .collect();
    words.sort();
    words
}

fn parse_flexible_f64(val: &serde_json::Value) -> Option<f64> {
    static NUM_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(\d+(?:\.\d+)?)").expect("valid num regex"));
    if let Some(n) = val.as_f64() {
        return Some(n);
    }
    if let Some(s) = val.as_str() {
        let normalized = s.trim().replace(',', ".");
        if let Ok(n) = normalized.parse::<f64>() {
            return Some(n);
        }
        if let Some(caps) = NUM_RE.captures(&normalized) {
            return caps.get(1)?.as_str().parse::<f64>().ok();
        }
    }
    None
}

fn clean_nullable_json_str(val: Option<&serde_json::Value>) -> Option<String> {
    let s = val?.as_str()?.trim();
    if s.is_empty()
        || s.eq_ignore_ascii_case("null")
        || s.eq_ignore_ascii_case("none")
        || s.eq_ignore_ascii_case("aucune")
        || s.eq_ignore_ascii_case("n/a")
    {
        None
    } else {
        Some(s.to_string())
    }
}

/// Parse de manière tolérante la réponse JSON d'un CLI ou LLM pour l'analyse de série.
pub fn parse_ai_series_analysis(raw_response: &str) -> VellumResult<AiSeriesAnalysis> {
    let json_slice = vellum_plugins::translator::llm_client::extract_json_object(raw_response)
        .ok_or_else(|| {
            VellumError::Plugin(format!(
                "Réponse IA non-JSON pour l'analyse de série : {}",
                raw_response.chars().take(180).collect::<String>()
            ))
        })?;

    let v: serde_json::Value = serde_json::from_str(json_slice)
        .map_err(|e| VellumError::Plugin(format!("JSON IA invalide : {e}")))?;

    let series = clean_nullable_json_str(v.get("series").or_else(|| v.get("series_name")));
    let is_series = match v.get("is_series").or_else(|| v.get("is_part_of_series")) {
        Some(serde_json::Value::Bool(b)) => *b && series.is_some(),
        Some(serde_json::Value::String(s)) => {
            (s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("yes")) && series.is_some()
        }
        _ => series.is_some(),
    };

    let series_index = if is_series {
        v.get("series_index")
            .or_else(|| v.get("volume"))
            .or_else(|| v.get("tome"))
            .and_then(parse_flexible_f64)
    } else {
        None
    };

    let clean_title = clean_nullable_json_str(v.get("clean_title").or_else(|| v.get("title")));
    let corrected_author =
        clean_nullable_json_str(v.get("corrected_author").or_else(|| v.get("author")));
    let reason = clean_nullable_json_str(v.get("reason").or_else(|| v.get("explanation")));

    Ok(AiSeriesAnalysis {
        is_series,
        series: if is_series { series } else { None },
        series_index,
        clean_title,
        corrected_author,
        reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn test_parse_ai_series_analysis_handles_fences_and_flexible_numbers() {
        let raw = r#"Voici l'analyse :
```json
{
  "is_series": true,
  "series": "Jack Ryan",
  "series_index": "13",
  "clean_title": "Command Authority",
  "corrected_author": null,
  "reason": "Tome 13 de la saga Jack Ryan"
}
```"#;
        let parsed = parse_ai_series_analysis(raw).unwrap();
        assert!(parsed.is_series);
        assert_eq!(parsed.series.as_deref(), Some("Jack Ryan"));
        assert_eq!(parsed.series_index, Some(13.0));
        assert_eq!(parsed.clean_title.as_deref(), Some("Command Authority"));
        assert!(parsed.corrected_author.is_none());

        let standalone = r#"{"is_series": false, "series": "null", "series_index": null, "clean_title": "1984", "reason": "Roman indépendant"}"#;
        let p2 = parse_ai_series_analysis(standalone).unwrap();
        assert!(!p2.is_series);
        assert!(p2.series.is_none());
        assert_eq!(p2.clean_title.as_deref(), Some("1984"));
    }
}
