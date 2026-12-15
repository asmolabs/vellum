#![allow(clippy::unwrap_used)]

use vellum_cli::dispatch_sync_command;
use vellum_core::conversion_service::ConversionService;
use vellum_core::metadata_service::MetadataService;
use vellum_core::plugin_service::PluginService;
use vellum_core::BookService;
use vellum_storage::{BookRepository, Database, ParamRepository, TagRepository};

fn setup_test_book_service() -> (tempfile::TempDir, BookService) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let lib_dir = tmp.path().join("library");
    std::fs::create_dir_all(&lib_dir).unwrap();
    let db = Database::open_in_memory().expect("in memory db");
    let book_repo = BookRepository::new(db.clone());
    let param_repo = ParamRepository::new(db.clone());
    let tag_repo = TagRepository::new(db);
    let plugin_service = PluginService::new(param_repo.clone(), Some(tmp.path().join("plugins")));
    let metadata_service = MetadataService::new(plugin_service.clone());
    let conversion_service = ConversionService::new(plugin_service.clone());
    let bs = BookService::new(
        book_repo,
        param_repo,
        tag_repo,
        metadata_service,
        plugin_service,
        conversion_service,
        lib_dir,
    );
    (tmp, bs)
}

#[test]
fn test_cli_import_list_audit_and_export() {
    let (tmp, bs) = setup_test_book_service();
    let txt_path = tmp.path().join("Le Petit Prince.txt");
    std::fs::write(&txt_path, "Dessine-moi un mouton sur l'astéroïde B612.").unwrap();

    let imp_out = dispatch_sync_command(
        &["import".to_string(), txt_path.to_string_lossy().to_string()],
        &bs,
    )
    .expect("import");
    assert!(imp_out.contains("Importé :"));

    let list_out = dispatch_sync_command(&["list".to_string()], &bs).expect("list");
    assert!(list_out.starts_with("1 livre(s) :"));

    let audit_out = dispatch_sync_command(&["audit".to_string()], &bs).expect("audit");
    assert!(audit_out.contains("Audit (score"));

    let csv_out = tmp.path().join("catalog.csv");
    let exp_out = dispatch_sync_command(
        &[
            "export".to_string(),
            "csv".to_string(),
            csv_out.to_string_lossy().to_string(),
        ],
        &bs,
    )
    .expect("export");
    assert!(exp_out.contains("Catalogue exporté (1 livres)"));
    assert!(csv_out.exists());
}

#[test]
fn test_cli_index_and_search_content() {
    let (tmp, bs) = setup_test_book_service();
    let txt_path = tmp.path().join("Dune.txt");
    std::fs::write(
        &txt_path,
        "L'épice gériatrique prolonge la vie sur la planète Arrakis.",
    )
    .unwrap();

    dispatch_sync_command(
        &["import".to_string(), txt_path.to_string_lossy().to_string()],
        &bs,
    )
    .expect("import");
    let books = bs.get_books(None, None).unwrap();
    let book_id = books[0].id.clone();

    let idx_out = dispatch_sync_command(&["index".to_string(), book_id], &bs).expect("index");
    assert!(idx_out.contains("Indexé 1 chapitre(s)"));

    let search_out =
        dispatch_sync_command(&["search-content".to_string(), "Arrakis".to_string()], &bs)
            .expect("search-content");
    assert!(search_out.contains("1 résultat(s) :"));
    assert!(search_out.contains("Arrakis"));
}

#[test]
fn test_cli_unknown_command_and_missing_args() {
    let (_tmp, bs) = setup_test_book_service();
    let err1 = dispatch_sync_command(&["foobar".to_string()], &bs).unwrap_err();
    assert!(err1.contains("Commande inconnue"));

    let err2 = dispatch_sync_command(&["import".to_string()], &bs).unwrap_err();
    assert!(err2.contains("Usage: vellum-cli import"));
}

#[test]
fn test_cli_bulk_convert_txt_to_epub() {
    let (tmp, bs) = setup_test_book_service();
    let txt1 = tmp.path().join("Livre1.txt");
    let txt2 = tmp.path().join("Livre2.txt");
    std::fs::write(&txt1, "Chapitre 1\n\nContenu du premier livre.").unwrap();
    std::fs::write(&txt2, "Chapitre 1\n\nContenu du second livre.").unwrap();

    dispatch_sync_command(
        &["import".to_string(), txt1.to_string_lossy().to_string()],
        &bs,
    )
    .unwrap();
    dispatch_sync_command(
        &["import".to_string(), txt2.to_string_lossy().to_string()],
        &bs,
    )
    .unwrap();

    let out = dispatch_sync_command(
        &[
            "convert".to_string(),
            "epub".to_string(),
            "--all".to_string(),
        ],
        &bs,
    )
    .expect("bulk convert");
    assert!(out.contains("2 converti(s), 0 ignoré(s), 0 erreur(s)"));

    let out2 = dispatch_sync_command(
        &[
            "convert".to_string(),
            "epub".to_string(),
            "--all".to_string(),
        ],
        &bs,
    )
    .expect("bulk convert second pass");
    assert!(out2.contains("0 converti(s), 2 ignoré(s), 0 erreur(s)"));

    let out_kepub = dispatch_sync_command(
        &[
            "convert".to_string(),
            "kepub".to_string(),
            "--all".to_string(),
        ],
        &bs,
    )
    .expect("bulk convert to kepub");
    assert!(out_kepub.contains("2 converti(s), 0 ignoré(s), 0 erreur(s)"));
    let books = bs.get_books(None, None).unwrap();
    assert!(books[0]
        .formats
        .iter()
        .any(|f| f.format.eq_ignore_ascii_case("kepub") && f.filename.ends_with(".kepub.epub")));
}
