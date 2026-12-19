//! Logique de répartition des commandes synchrones de `vellum-cli`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use vellum_core::{BookService, CatalogExporter, CatalogFormat, PolishOptions, WatchFolderService};

/// Exécute une sous-commande CLI synchrone sur [`BookService`] et retourne la sortie formatée.
pub fn dispatch_sync_command(args: &[String], bs: &BookService) -> Result<String, String> {
    let Some(cmd) = args.first().map(String::as_str) else {
        return Err("Aucune commande fournie".to_string());
    };

    match cmd {
        "list" => {
            let mut search = None;
            let mut tag = None;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--search" if i + 1 < args.len() => {
                        search = Some(args[i + 1].as_str());
                        i += 2;
                    }
                    "--tag" if i + 1 < args.len() => {
                        tag = Some(args[i + 1].as_str());
                        i += 2;
                    }
                    _ => i += 1,
                }
            }
            let books = bs
                .get_books(search, tag)
                .map_err(|e| format!("Erreur list : {e}"))?;
            let mut lines = vec![format!("{} livre(s) :", books.len())];
            for b in books {
                let fmts: Vec<&str> = b.formats.iter().map(|f| f.format.as_str()).collect();
                lines.push(format!(
                    "- [{}] {} — {} ({})",
                    b.id,
                    b.title,
                    b.author,
                    fmts.join(", ")
                ));
            }
            Ok(lines.join("\n"))
        }
        "import" => {
            let path = args
                .get(1)
                .ok_or_else(|| "Usage: vellum-cli import <fichier>".to_string())?;
            let book = bs
                .import_book(Path::new(path))
                .map_err(|e| format!("Erreur import : {e}"))?;
            Ok(format!(
                "Importé : [{}] {} — {}",
                book.id, book.title, book.author
            ))
        }
        "polish" => {
            let book_id = args
                .get(1)
                .ok_or_else(|| "Usage: vellum-cli polish <book_id>".to_string())?;
            let r = bs
                .polish_book(book_id, PolishOptions::default())
                .map_err(|e| format!("Erreur polish : {e}"))?;
            Ok(format!(
                "Polish terminé : metadata={}, cover={}, chapitres={}, toc={}, repaired={}",
                r.metadata_updated,
                r.cover_embedded,
                r.chapters_smartened,
                r.toc_rebuilt,
                r.repaired
            ))
        }
        "convert" => {
            if args.len() < 3 {
                return Err(
                    "Usage: vellum-cli convert <epub|kepub|pdf|cbz|txt> [--all | <book_id>...]"
                        .to_string(),
                );
            }
            let fmt = &args[1];
            let ids: Vec<String> = if args[2] == "--all" {
                bs.get_books(None, None)
                    .map_err(|e| format!("Erreur lecture catalogue : {e}"))?
                    .into_iter()
                    .map(|b| b.id)
                    .collect()
            } else {
                args[2..].to_vec()
            };
            let report = bs.bulk_convert_books(&ids, fmt);
            let mut out = format!(
                "Conversion batch -> {} : {} converti(s), {} ignoré(s), {} erreur(s)",
                report.target_format,
                report.converted_count,
                report.skipped_count,
                report.errors.len()
            );
            for err in report.errors {
                let _ = write!(out, "\n  - {err}");
            }
            Ok(out)
        }
        "audit" => {
            let report = bs
                .audit_library()
                .map_err(|e| format!("Erreur audit : {e}"))?;
            Ok(format!(
                "Audit (score {}%) : {} livres, {} doublons potentiels, {} fiches incomplètes, {} fichiers manquants",
                report.overall_score,
                report.total_books,
                report.duplicate_pairs.len(),
                report.incomplete_issues.len(),
                report.missing_file_issues.len()
            ))
        }
        "detect-languages" => {
            let overwrite = !args.iter().any(|a| a == "--missing-only");
            let report = bs
                .detect_and_update_languages(overwrite)
                .map_err(|e| format!("Erreur detect-languages : {e}"))?;
            Ok(format!(
                "Langues analysées sur {} livre(s) : {} détectée(s), {} mise(s) à jour",
                report.total_books, report.detected_count, report.updated_count
            ))
        }
        "export" => {
            if args.len() < 3 {
                return Err(
                    "Usage: vellum-cli export <csv|json|bibtex> <fichier_sortie>".to_string(),
                );
            }
            let fmt = match args[1].to_lowercase().as_str() {
                "csv" => CatalogFormat::Csv,
                "json" => CatalogFormat::Json,
                "bib" | "bibtex" => CatalogFormat::Bibtex,
                other => {
                    return Err(format!(
                        "Format inconnu : {other} (attendu: csv, json, bibtex)"
                    ));
                }
            };
            let books = bs.get_books(None, None).unwrap_or_default();
            CatalogExporter::export_to_file(&books, fmt, Path::new(&args[2]))
                .map_err(|e| format!("Erreur export : {e}"))?;
            Ok(format!(
                "Catalogue exporté ({} livres) -> {}",
                books.len(),
                args[2]
            ))
        }
        "watch" => {
            let dir = args
                .get(1)
                .ok_or_else(|| "Usage: vellum-cli watch <dossier> [--keep]".to_string())?;
            let move_processed = !args.iter().any(|a| a == "--keep");
            let r = WatchFolderService::scan_once(bs, &PathBuf::from(dir), move_processed)
                .map_err(|e| format!("Erreur watch : {e}"))?;
            Ok(format!(
                "Watch Folder : {} scanné(s), {} importé(s), {} doublon(s), {} erreur(s)",
                r.scanned_files,
                r.imported_book_ids.len(),
                r.skipped_duplicates,
                r.errors.len()
            ))
        }
        "index" => {
            let book_id = args
                .get(1)
                .ok_or_else(|| "Usage: vellum-cli index <book_id>".to_string())?;
            let n = bs
                .index_book_content(book_id)
                .map_err(|e| format!("Erreur index : {e}"))?;
            Ok(format!("Indexé {n} chapitre(s) pour {book_id}"))
        }
        "search-content" => {
            let query = args
                .get(1)
                .ok_or_else(|| "Usage: vellum-cli search-content <requête>".to_string())?;
            let hits = bs
                .search_inside_books(query, 20)
                .map_err(|e| format!("Erreur search-content : {e}"))?;
            let mut lines = vec![format!("{} résultat(s) :", hits.len())];
            for h in hits {
                lines.push(format!(
                    "- [{}#{}] {} : {}",
                    h.book_id, h.chapter_index, h.chapter_title, h.snippet
                ));
            }
            Ok(lines.join("\n"))
        }
        other => Err(format!("Commande inconnue : {other}")),
    }
}
