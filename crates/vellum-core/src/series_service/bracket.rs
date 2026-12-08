use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::LazyLock;
use vellum_domain::VellumResult;

use super::SeriesService;

static RE_INSIDE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[(?P<inside>[^\]]+)\]").expect("valid regex"));

// Ex: [Ben Hope-En-07], [Ben Hope-En-08bis], [Scot Harvath-En-1/3], [Atlantis Legacy-En-01/03]
static RE_LANG_INDEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?P<series>.+?)[- _]+(?P<lang>EN|FR|VO|US|UK|ES|DE|IT|NL|PT|RU|JA|ZH)[- _]+T?(?P<idx>\d+(?:\.\d+)?)(?P<subidx>[a-zA-Z]|bis)?(?:\s*(?:/\s*\d+|et\b|\.))*\s*$").expect("valid regex")
});

// Ex: [Dirk Pitt-21-En]
static RE_INDEX_LANG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?P<series>.+?)[- _]+T?(?P<idx>\d+(?:\.\d+)?)(?P<subidx>[a-zA-Z]|bis)?[- _]+(?P<lang>EN|FR|VO|US|UK|ES|DE|IT|NL|PT|RU|JA|ZH)\s*$").expect("valid regex")
});

// Ex: [Le Virus Morningstar-03], [Jack West, Jr.-03 bis], [D.A.S.-16.], [Le Talisman de Nergal-1 et]
static RE_INDEX_ONLY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?P<series>.+?)[- _]+T?(?P<idx>\d+(?:\.\d+)?)(?:\s*(?P<subidx>[a-zA-Z]|bis))?(?:\s*(?:/\s*\d+|et\b|\.))*\s*$").expect("valid regex")
});

// Ex: "Dresden Files [0"
static RE_TRAILING_OPEN_BRACKET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*\[[^\]]*$").expect("valid regex"));

/// Candidat à la génération d'un titre préfixé par la série entre crochets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BracketTitleCandidate {
    pub book_id: String,
    pub current_title: String,
    pub proposed_title: String,
    pub series: String,
    pub series_index: Option<f64>,
    pub language: Option<String>,
}

/// Rapport d'analyse pour la génération de titres avec crochets.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BracketTitleScanReport {
    pub total_books: usize,
    pub matched_count: usize,
    pub candidates: Vec<BracketTitleCandidate>,
}

fn format_series_index(idx: f64) -> String {
    if idx.fract() == 0.0 && idx >= 0.0 {
        format!("{:02}", idx as u64)
    } else {
        let whole = idx.trunc().max(0.0) as u64;
        let raw = format!("{idx}");
        let frac = raw.split('.').nth(1).unwrap_or("5");
        format!("{whole:02}.{frac}")
    }
}

fn format_lang_tag(lang: &str) -> Option<String> {
    let clean = lang.trim();
    if clean.is_empty() {
        return None;
    }
    let mut chars = clean.chars();
    let first = chars.next()?.to_uppercase().to_string();
    let rest = chars.as_str().to_lowercase();
    Some(format!("{first}{rest}"))
}

/// Génère un titre préfixé par `[Série-Tome]` ou `[Série-Langue-Tome]` à partir des métadonnées.
pub fn format_bracket_title(
    title: &str,
    series: &str,
    series_index: Option<f64>,
    language: Option<&str>,
    include_language: bool,
) -> String {
    let base_title = RE_INSIDE.replace(title.trim(), "").trim().to_string();
    let clean_series = clean_series_name(series);
    let mut parts = vec![clean_series];
    if include_language {
        if let Some(tag) = language.and_then(format_lang_tag) {
            parts.push(tag);
        }
    }
    if let Some(idx) = series_index {
        parts.push(format_series_index(idx));
    }
    let prefix = format!("[{}]", parts.join("-"));
    if base_title.is_empty() {
        prefix
    } else {
        format!("{prefix} {base_title}")
    }
}

/// Candidat à l'extraction de série depuis un titre entre crochets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BracketSeriesCandidate {
    pub book_id: String,
    pub title: String,
    pub series: String,
    pub series_index: Option<f64>,
    pub language: Option<String>,
}

/// Rapport d'analyse de la bibliothèque pour les séries entre crochets.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BracketSeriesScanReport {
    pub total_books: usize,
    pub matched_count: usize,
    pub candidates: Vec<BracketSeriesCandidate>,
}

fn parse_subindex(idx_str: &str, subidx: Option<&str>) -> Option<f64> {
    let mut idx: f64 = idx_str.parse().ok()?;
    if let Some(sub) = subidx {
        let lower = sub.trim().to_ascii_lowercase();
        if lower == "bis" {
            idx += 0.5;
        } else if let Some(ch) = lower.chars().next() {
            idx += ((ch as u8).saturating_sub(b'a') + 1) as f64 * 0.1;
        }
    }
    Some(idx)
}

fn clean_series_name(raw: &str) -> String {
    let without_open = RE_TRAILING_OPEN_BRACKET.replace(raw, "");
    without_open
        .trim_matches(&[' ', '-', '_', '[', ']'] as &[_])
        .to_string()
}

/// Nettoie une chaîne de série brute (issue de crochets ou d'une métadonnée `series` bruitée).
pub fn parse_series_inside(inside: &str) -> Option<(String, Option<f64>, Option<String>)> {
    let trimmed = inside.trim();
    if trimmed.is_empty() || trimmed.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    if let Some(caps) = RE_LANG_INDEX.captures(trimmed) {
        let series = clean_series_name(caps.name("series")?.as_str());
        let lang = caps.name("lang").map(|m| m.as_str().to_uppercase());
        let idx = parse_subindex(
            caps.name("idx")?.as_str(),
            caps.name("subidx").map(|m| m.as_str()),
        )?;
        if !series.is_empty() {
            return Some((series, Some(idx), lang));
        }
    }

    if let Some(caps) = RE_INDEX_LANG.captures(trimmed) {
        let series = clean_series_name(caps.name("series")?.as_str());
        let lang = caps.name("lang").map(|m| m.as_str().to_uppercase());
        let idx = parse_subindex(
            caps.name("idx")?.as_str(),
            caps.name("subidx").map(|m| m.as_str()),
        )?;
        if !series.is_empty() {
            return Some((series, Some(idx), lang));
        }
    }

    if let Some(caps) = RE_INDEX_ONLY.captures(trimmed) {
        let series = clean_series_name(caps.name("series")?.as_str());
        let idx = parse_subindex(
            caps.name("idx")?.as_str(),
            caps.name("subidx").map(|m| m.as_str()),
        )?;
        if !series.is_empty() {
            return Some((series, Some(idx), None));
        }
    }

    let clean = clean_series_name(trimmed);
    if !clean.is_empty() {
        return Some((clean, None, None));
    }

    None
}

/// Formate un titre avec son préfixe de série entre crochets (`[Série-02] Titre` ou `[Série] Titre`).
/// Si `replace_existing` est vrai et que le titre commence déjà par `[...]`, l'ancien préfixe est remplacé.
pub fn apply_series_title_prefix(
    title: &str,
    series: Option<&str>,
    series_index: Option<f64>,
    replace_existing: bool,
) -> String {
    let trimmed_title = title.trim();
    let Some(series_name) = series.map(str::trim).filter(|s| !s.is_empty()) else {
        return trimmed_title.to_string();
    };

    let base_title = if trimmed_title.starts_with('[') {
        if !replace_existing {
            return trimmed_title.to_string();
        }
        RE_INSIDE
            .find(trimmed_title)
            .map(|m| trimmed_title[m.end()..].trim_start())
            .filter(|rest| !rest.is_empty())
            .unwrap_or(trimmed_title)
    } else {
        trimmed_title
    };

    format!(
        "{} {base_title}",
        vellum_domain::series_title_prefix(series_name, series_index)
    )
}

/// Retire le préfixe `[Série-NN]` d'un titre lorsqu'il désigne `previous_series`
/// (les préfixes sans rapport, ex. `[Intégrale]`, sont conservés).
pub fn strip_series_title_prefix(title: &str, previous_series: &str) -> String {
    let trimmed_title = title.trim();
    let is_previous_series = parse_bracket_series(trimmed_title)
        .is_some_and(|(series, _, _)| series.eq_ignore_ascii_case(previous_series.trim()));
    if !is_previous_series {
        return trimmed_title.to_string();
    }
    RE_INSIDE
        .find(trimmed_title)
        .map(|m| trimmed_title[m.end()..].trim_start())
        .filter(|rest| !rest.is_empty())
        .unwrap_or(trimmed_title)
        .to_string()
}

/// Met à jour le préfixe de série d'un titre après une modification de série/tome :
/// remplace le préfixe existant, ou le retire si la série a été vidée.
pub fn retitle_for_series_change(
    title: &str,
    previous_series: Option<&str>,
    series: Option<&str>,
    series_index: Option<f64>,
) -> String {
    let has_series = series.map(str::trim).is_some_and(|s| !s.is_empty());
    match previous_series {
        Some(prev) if !has_series => strip_series_title_prefix(title, prev),
        _ => apply_series_title_prefix(title, series, series_index, true),
    }
}

/// Analyse un titre de livre pour en extraire la série, le numéro de tome et la langue sans toucher au titre.
pub fn parse_bracket_series(title: &str) -> Option<(String, Option<f64>, Option<String>)> {
    let cap_inside = RE_INSIDE.captures(title.trim())?;
    let inside = cap_inside.name("inside")?.as_str().trim();
    parse_series_inside(inside)
}

impl SeriesService {
    /// Analyse la bibliothèque pour extraire les séries entre crochets et nettoyer les séries bruitées existantes,
    /// sans jamais modifier les titres des livres.
    pub fn scan_bracket_series(&self) -> VellumResult<BracketSeriesScanReport> {
        let all_books = self.book_repo.find_all()?;
        let total = all_books.len();

        // Recense les noms de séries propres déjà utilisés majoritairement pour harmoniser la casse
        let mut clean_counts: HashMap<String, HashMap<String, usize>> = HashMap::new();
        for b in &all_books {
            if let Some(ref s) = b.series {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    if let Some((cleaned, idx, _)) = parse_series_inside(trimmed) {
                        if idx.is_none() && cleaned == trimmed {
                            let lower = cleaned.to_lowercase();
                            *clean_counts
                                .entry(lower)
                                .or_default()
                                .entry(cleaned)
                                .or_insert(0) += 1;
                        }
                    }
                }
            }
        }
        let canonical_series: HashMap<String, String> = clean_counts
            .into_iter()
            .filter_map(|(lower, variants)| {
                variants
                    .into_iter()
                    .max_by_key(|(_, c)| *c)
                    .map(|(best, _)| (lower, best))
            })
            .collect();

        let mut candidates = Vec::new();
        for b in &all_books {
            let from_title = parse_bracket_series(&b.title);
            let from_series =
                b.series
                    .as_deref()
                    .and_then(parse_series_inside)
                    .filter(|(cleaned, idx, lang)| {
                        b.series.as_deref().map(str::trim) != Some(cleaned.as_str())
                            || idx.is_some()
                            || lang.is_some()
                    });

            let extracted = match (from_title, from_series) {
                (Some((ts, tidx, tlang)), _) => Some((ts, tidx, tlang)),
                (None, Some(fs)) => Some(fs),
                (None, None) => None,
            };

            if let Some((raw_series, idx, lang)) = extracted {
                let series = canonical_series
                    .get(&raw_series.to_lowercase())
                    .cloned()
                    .unwrap_or(raw_series);

                let series_changed = b.series.as_deref().map(str::trim) != Some(series.as_str());
                let index_changed = idx.is_some() && b.series_index != idx;
                if series_changed || index_changed {
                    candidates.push(BracketSeriesCandidate {
                        book_id: b.id.clone(),
                        title: b.title.clone(),
                        series,
                        series_index: idx.or(b.series_index),
                        language: lang,
                    });
                }
            }
        }

        Ok(BracketSeriesScanReport {
            total_books: total,
            matched_count: candidates.len(),
            candidates,
        })
    }

    /// Applique les séries et tomes déduits sur les livres sélectionnés, SANS modifier les titres.
    pub fn apply_bracket_series(
        &self,
        candidates: &[BracketSeriesCandidate],
    ) -> VellumResult<usize> {
        let updates: Vec<(String, String, Option<f64>)> = candidates
            .iter()
            .map(|c| (c.book_id.clone(), c.series.clone(), c.series_index))
            .collect();
        let count = self.book_repo.update_series_batch(&updates)?;

        let lang_updates: Vec<(String, Option<String>)> = candidates
            .iter()
            .filter_map(|c| {
                c.language
                    .as_deref()
                    .and_then(crate::book_service::normalize_language_code)
                    .map(|code| (c.book_id.clone(), Some(code)))
            })
            .collect();
        if !lang_updates.is_empty() {
            if let Err(e) = self.book_repo.update_language_batch(&lang_updates) {
                tracing::warn!("Langues déduites des séries non enregistrées : {e}");
            }
        }

        Ok(count)
    }

    /// Analyse la bibliothèque pour proposer des titres préfixés par `[Série-Tome]` (ou `[Série-Langue-Tome]`)
    /// pour les livres appartenant à une série.
    pub fn scan_generate_bracket_titles(
        &self,
        include_language: bool,
        overwrite_existing: bool,
    ) -> VellumResult<BracketTitleScanReport> {
        let all_books = self.book_repo.find_all()?;
        let total = all_books.len();
        let mut candidates = Vec::new();

        for b in &all_books {
            let Some(ref raw_series) = b.series else {
                continue;
            };
            let clean_series = clean_series_name(raw_series);
            if clean_series.is_empty() {
                continue;
            }
            let has_leading_bracket = RE_INSIDE.is_match(b.title.trim());
            if has_leading_bracket && !overwrite_existing {
                continue;
            }
            let proposed = format_bracket_title(
                &b.title,
                &clean_series,
                b.series_index,
                b.language.as_deref(),
                include_language,
            );
            if proposed != b.title {
                candidates.push(BracketTitleCandidate {
                    book_id: b.id.clone(),
                    current_title: b.title.clone(),
                    proposed_title: proposed,
                    series: clean_series,
                    series_index: b.series_index,
                    language: b.language.clone(),
                });
            }
        }

        Ok(BracketTitleScanReport {
            total_books: total,
            matched_count: candidates.len(),
            candidates,
        })
    }

    /// Renomme les titres de toute la bibliothèque pour tous les livres ayant une série
    /// (`[Série-02] Titre` ou `[Série] Titre`), sans modifier ceux qui commencent déjà par `[...]`.
    pub fn rename_all_series_titles(&self) -> VellumResult<usize> {
        let all_books = self.book_repo.find_all()?;
        let mut updated_count = 0usize;

        for mut book in all_books {
            let has_series = book
                .series
                .as_deref()
                .map(str::trim)
                .is_some_and(|s| !s.is_empty());
            if !has_series {
                continue;
            }

            let new_title = apply_series_title_prefix(
                &book.title,
                book.series.as_deref(),
                book.series_index,
                false,
            );
            if new_title != book.title {
                book.title = new_title;
                let saved = self.book_repo.save(&book)?;
                self.sync.record(vellum_domain::SyncAction::BookUpdated {
                    book: saved.clone(),
                    tags: saved.tags.clone(),
                });
                updated_count += 1;
            }
        }

        Ok(updated_count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_bracket_series() {
        // Avec langue et tome
        let res = parse_bracket_series("[Ben Hope-En-07] The Sacred Sword").unwrap();
        assert_eq!(res.0, "Ben Hope");
        assert_eq!(res.1, Some(7.0));
        assert_eq!(res.2.as_deref(), Some("EN"));

        // Avec bis, plage /03, tome avant langue, et bruit final
        let res_bis = parse_series_inside("Ben Hope-En-08bis").unwrap();
        assert_eq!(res_bis.0, "Ben Hope");
        assert_eq!(res_bis.1, Some(8.5));
        assert_eq!(res_bis.2.as_deref(), Some("EN"));

        let res_range = parse_series_inside("Scot Harvath-En-1/3").unwrap();
        assert_eq!(res_range.0, "Scot Harvath");
        assert_eq!(res_range.1, Some(1.0));
        assert_eq!(res_range.2.as_deref(), Some("EN"));

        let res_idx_lang = parse_series_inside("Dirk Pitt-21-En").unwrap();
        assert_eq!(res_idx_lang.0, "Dirk Pitt");
        assert_eq!(res_idx_lang.1, Some(21.0));
        assert_eq!(res_idx_lang.2.as_deref(), Some("EN"));

        let res_dot = parse_series_inside("D.A.S.-16.").unwrap();
        assert_eq!(res_dot.0, "D.A.S.");
        assert_eq!(res_dot.1, Some(16.0));

        let res_open = parse_series_inside("Dresden Files [0").unwrap();
        assert_eq!(res_open.0, "Dresden Files");
        assert_eq!(res_open.1, None);

        // Avec tome seul
        let res2 = parse_bracket_series("[Le Virus Morningstar-03] Survivants").unwrap();
        assert_eq!(res2.0, "Le Virus Morningstar");
        assert_eq!(res2.1, Some(3.0));
        assert_eq!(res2.2, None);

        // Sans tome
        let res3 = parse_bracket_series("[Warhammer] Wulfrik").unwrap();
        assert_eq!(res3.0, "Warhammer");
        assert_eq!(res3.1, None);
        assert_eq!(res3.2, None);

        // Pas de crochets
        assert!(parse_bracket_series("Fondation").is_none());
    }

    #[test]
    fn test_apply_series_title_prefix() {
        assert_eq!(
            apply_series_title_prefix("Dune Messiah", Some("Dune"), Some(2.0), false),
            "[Dune-02] Dune Messiah"
        );
        assert_eq!(
            apply_series_title_prefix("Wulfrik", Some("Warhammer"), None, false),
            "[Warhammer] Wulfrik"
        );
        // On import (replace_existing = false), keep existing bracket prefix intact
        assert_eq!(
            apply_series_title_prefix(
                "[Ben Hope-En-07] The Sacred Sword",
                Some("Ben Hope"),
                Some(7.0),
                false
            ),
            "[Ben Hope-En-07] The Sacred Sword"
        );
        // On series/index change (replace_existing = true), replace old bracket prefix
        assert_eq!(
            apply_series_title_prefix("[Dune-01] Dune", Some("Dune"), Some(2.0), true),
            "[Dune-02] Dune"
        );
        // No series: keep title unchanged
        assert_eq!(
            apply_series_title_prefix("Standalone", None, None, true),
            "Standalone"
        );
        assert_eq!(
            apply_series_title_prefix("Dune Messiah", Some("Dune"), Some(2.5), false),
            "[Dune-02.5] Dune Messiah"
        );
    }

    #[test]
    fn test_retitle_for_series_change() {
        // Series cleared: the automatic prefix goes away
        assert_eq!(
            retitle_for_series_change("[Dune-02] Messiah", Some("Dune"), None, None),
            "Messiah"
        );
        // Unrelated bracket prefixes are kept when the series is cleared
        assert_eq!(
            retitle_for_series_change("[Intégrale] Dune", Some("Dune"), None, None),
            "[Intégrale] Dune"
        );
        // Index change replaces the prefix
        assert_eq!(
            retitle_for_series_change("[Dune-01] Messiah", Some("Dune"), Some("Dune"), Some(2.0)),
            "[Dune-02] Messiah"
        );
    }

    #[test]
    fn test_format_bracket_title() {
        assert_eq!(
            format_bracket_title("The Sacred Sword", "Ben Hope", Some(7.0), Some("en"), true),
            "[Ben Hope-En-07] The Sacred Sword"
        );
        assert_eq!(
            format_bracket_title(
                "Survivants",
                "Le Virus Morningstar",
                Some(3.0),
                Some("fr"),
                false
            ),
            "[Le Virus Morningstar-03] Survivants"
        );
        assert_eq!(
            format_bracket_title("Wulfrik", "Warhammer", None, None, false),
            "[Warhammer] Wulfrik"
        );
        assert_eq!(
            format_bracket_title(
                "[Old-01] The Sacred Sword",
                "Ben Hope",
                Some(7.5),
                Some("fr"),
                true
            ),
            "[Ben Hope-Fr-07.5] The Sacred Sword"
        );
    }
}
