//! Ports de persistance (architecture hexagonale) : le cœur métier dépend de ces traits,
//! `vellum-storage` les implémente sur SQLite. Ils permettent aussi de tester les services
//! avec des dépôts en mémoire.

use std::collections::{BTreeMap, HashSet};

use crate::{
    Book, ContentSearchHit, CustomColumnDefinition, Param, SyncEvent, Tag, VellumResult,
    VirtualLibrary,
};

/// Persistance des livres, de leurs formats et de l'index plein texte.
pub trait BookStore: Send + Sync {
    fn save(&self, book: &Book) -> VellumResult<Book>;
    fn save_batch(&self, books: &[Book]) -> VellumResult<()>;
    fn find_by_id(&self, id: &str) -> VellumResult<Option<Book>>;
    fn find_all(&self) -> VellumResult<Vec<Book>>;
    fn search_books(&self, search: Option<&str>, tag_name: Option<&str>)
        -> VellumResult<Vec<Book>>;
    fn search_fts(&self, query: &str, tag_name: Option<&str>) -> VellumResult<Vec<Book>>;
    fn count(&self) -> VellumResult<usize>;
    fn delete(&self, id: &str) -> VellumResult<()>;
    fn delete_all(&self) -> VellumResult<()>;
    fn list_all_series(&self) -> VellumResult<Vec<(String, usize)>>;
    /// `(book_id, series, series_index)` ; renvoie le nombre de livres mis à jour.
    fn update_series_batch(&self, updates: &[(String, String, Option<f64>)])
        -> VellumResult<usize>;
    /// `(book_id, langue)` ; renvoie le nombre de livres mis à jour.
    fn update_language_batch(&self, updates: &[(String, Option<String>)]) -> VellumResult<usize>;
    /// Remplace l'index plein texte du contenu d'un livre : `(index, titre, texte)` par chapitre.
    fn replace_book_content(
        &self,
        book_id: &str,
        chapters: &[(usize, String, String)],
    ) -> VellumResult<()>;
    fn search_book_content(&self, query: &str, limit: usize)
        -> VellumResult<Vec<ContentSearchHit>>;
}

/// Paramètres applicatifs clé/valeur.
pub trait ParamStore: Send + Sync {
    fn get_value(&self, key: &str) -> VellumResult<Option<String>>;
    fn set_value(&self, key: &str, value: &str) -> VellumResult<()>;
    fn find_by_plugin_id_and_key(&self, plugin_id: &str, key: &str) -> VellumResult<Option<Param>>;
    fn save(&self, param: &Param) -> VellumResult<Param>;
}

/// Tags et comptage par tag.
pub trait TagStore: Send + Sync {
    fn save(&self, tag: &Tag) -> VellumResult<Tag>;
    fn find_by_id(&self, name: &str) -> VellumResult<Option<Tag>>;
    fn find_tags_with_book_counts(&self) -> VellumResult<BTreeMap<String, usize>>;
}

/// Journal des événements de synchronisation multi-clients.
pub trait SyncStore: Send + Sync {
    fn record_event(&self, event: &SyncEvent) -> VellumResult<()>;
    fn record_events_batch(&self, events: &[SyncEvent]) -> VellumResult<()> {
        for event in events {
            self.record_event(event)?;
        }
        Ok(())
    }
    fn get_created_book_ids(&self) -> VellumResult<HashSet<String>>;
    fn get_unsynced_events(&self) -> VellumResult<Vec<SyncEvent>>;
    fn count_unsynced_events(&self) -> VellumResult<usize>;
    fn mark_events_synced(&self, ids: &[String], synced_at: &str) -> VellumResult<()>;
    fn is_delta_applied(&self, filename: &str) -> VellumResult<bool>;
    fn mark_delta_applied(&self, filename: &str, client_id: &str) -> VellumResult<()>;
    fn get_applied_deltas(&self) -> VellumResult<Vec<String>>;
}

/// Persistance des bibliothèques virtuelles (vues de recherche enregistrées).
pub trait VirtualLibraryStore: Send + Sync {
    fn save(&self, vl: &VirtualLibrary) -> VellumResult<()>;
    fn find_all(&self) -> VellumResult<Vec<VirtualLibrary>>;
    fn find_by_id(&self, id: &str) -> VellumResult<Option<VirtualLibrary>>;
    fn delete(&self, id: &str) -> VellumResult<bool>;
}

/// Persistance des définitions et valeurs de colonnes personnalisées.
pub trait CustomColumnStore: Send + Sync {
    fn save_definition(&self, col: &CustomColumnDefinition) -> VellumResult<()>;
    fn list_definitions(&self) -> VellumResult<Vec<CustomColumnDefinition>>;
    fn find_by_key(&self, key: &str) -> VellumResult<Option<CustomColumnDefinition>>;
    fn delete_definition(&self, id: &str) -> VellumResult<bool>;
    fn set_value(&self, book_id: &str, column_id: &str, value: &str) -> VellumResult<()>;
    fn clear_value(&self, book_id: &str, column_id: &str) -> VellumResult<bool>;
    fn get_values_for_book(&self, book_id: &str) -> VellumResult<BTreeMap<String, String>>;
}
