//! Séries : détection dans les titres (`[Série-02] Titre`), suggestions à l'import,
//! règles personnalisées et préfixes de série des titres.

mod bracket;
mod suggestion;

use std::sync::Arc;

use vellum_domain::{BookStore, ParamStore};

use crate::book_service::SyncRecorder;

pub use bracket::{
    apply_series_title_prefix, format_bracket_title, parse_bracket_series, parse_series_inside,
    retitle_for_series_change, strip_series_title_prefix, BracketSeriesCandidate,
    BracketSeriesScanReport, BracketTitleCandidate, BracketTitleScanReport,
};
pub use suggestion::{
    extract_series_from_title, parse_ai_series_analysis, validate_title_series_pattern,
    AiSeriesAnalysis, SeriesChoice, SeriesSuggestion, SeriesSuggestionSource, TitleSeriesRule,
};

/// Cas d'usage liés aux séries, sur les mêmes dépôts que `BookService`
/// (obtenu via `BookService::series()`).
#[derive(Clone)]
pub struct SeriesService {
    book_repo: Arc<dyn BookStore>,
    param_repo: Arc<dyn ParamStore>,
    sync: SyncRecorder,
}

impl SeriesService {
    pub(crate) fn new(
        book_repo: Arc<dyn BookStore>,
        param_repo: Arc<dyn ParamStore>,
        sync: SyncRecorder,
    ) -> Self {
        Self {
            book_repo,
            param_repo,
            sync,
        }
    }
}
