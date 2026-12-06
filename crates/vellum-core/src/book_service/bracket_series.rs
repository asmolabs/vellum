use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use vellum_domain::VellumResult;

use super::BookService;

static RE_INSIDE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[(?P<inside>[^\]]+)\]").expect("valid regex"));

static RE_LANG_INDEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?P<series>.+?)[- _]+(?P<lang>EN|FR|VO|US|UK|ES|DE|IT|NL|PT|RU|JA|ZH)[- _]+T?(?P<idx>\d+(?:\.\d+)?)(?P<subidx>[a-zA-Z])?$").expect("valid regex")
});

static RE_INDEX_ONLY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?P<series>.+?)[- _]+T?(?P<idx>\d+(?:\.\d+)?)(?P<subidx>[a-zA-Z])?$")
        .expect("valid regex")
});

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
    if inside.is_empty() || inside.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    // 1. Motif avec code langue explicite (ex: [Ben Hope-En-07] ou [Avatar - EN - 01])
    if let Some(caps) = RE_LANG_INDEX.captures(inside) {
        let series = caps
            .name("series")?
            .as_str()
            .trim_matches(&[' ', '-', '_'] as &[_])
            .to_string();
        let lang = caps.name("lang").map(|m| m.as_str().to_uppercase());
        let idx_str = caps.name("idx")?.as_str();
        let mut idx: f64 = idx_str.parse().ok()?;
        if let Some(sub) = caps.name("subidx") {
            let ch = sub
                .as_str()
                .chars()
                .next()
                .unwrap_or('a')
                .to_ascii_lowercase();
            idx += ((ch as u8).saturating_sub(b'a') + 1) as f64 * 0.1;
        }
        return Some((series, Some(idx), lang));
    }

    // 2. Motif avec série et numéro de tome (ex: [Le Virus Morningstar-03] ou [Gotrek et Felix-07])
    if let Some(caps) = RE_INDEX_ONLY.captures(inside) {
        let series = caps
            .name("series")?
            .as_str()
            .trim_matches(&[' ', '-', '_'] as &[_])
            .to_string();
        let idx_str = caps.name("idx")?.as_str();
        let mut idx: f64 = idx_str.parse().ok()?;
        if let Some(sub) = caps.name("subidx") {
            let ch = sub
                .as_str()
                .chars()
                .next()
                .unwrap_or('a')
                .to_ascii_lowercase();
            idx += ((ch as u8).saturating_sub(b'a') + 1) as f64 * 0.1;
        }
        return Some((series, Some(idx), None));
    }

    // 3. Motif sans numéro de tome (ex: [Warhammer] ...)
    let clean = inside.trim_matches(&[' ', '-', '_'] as &[_]).to_string();
    if !clean.is_empty() {
        return Some((clean, None, None));
    }

    None
}

impl BookService {
    /// Analyse l'ensemble de la bibliothèque pour détecter tous les livres contenant un motif de série entre crochets.
    pub fn scan_bracket_series(&self) -> VellumResult<BracketSeriesScanReport> {
        let all_books = self.book_repo.find_all()?;
        let total = all_books.len();
        let mut candidates = Vec::new();

        for b in &all_books {
            if let Some((series, idx, lang)) = parse_bracket_series(&b.title) {
                candidates.push(BracketSeriesCandidate {
                    book_id: b.id.clone(),
                    title: b.title.clone(),
                    series,
                    series_index: idx,
                    language: lang,
                });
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
        self.book_repo.update_series_batch(&updates)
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
                self.record_sync_action(vellum_domain::SyncAction::BookUpdated {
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
}
