#![allow(clippy::unwrap_used)]

use vellum_domain::{
    Book, BookFormat, CustomColumnDefinition, CustomColumnType, Param, SyncAction, SyncEvent, Tag,
    VirtualLibrary,
};
use vellum_storage::{
    BookRepository, CustomColumnRepository, Database, DbKind, ParamRepository, SyncRepository,
    TagRepository, VirtualLibraryRepository,
};

fn run_full_crud_suite(db: Database) {
    let book_repo = BookRepository::new(db.clone());
    let tag_repo = TagRepository::new(db.clone());
    let param_repo = ParamRepository::new(db.clone());
    let sync_repo = SyncRepository::new(db.clone());
    let vl_repo = VirtualLibraryRepository::new(db.clone());
    let col_repo = CustomColumnRepository::new(db.clone());

    book_repo.delete_all().unwrap();

    // 1. Book + Formats + Tags + Language + Batch update
    let mut b1 = Book::new("Dune", "Frank Herbert");
    b1.series = Some("Dune Chronicles".to_string());
    b1.series_index = Some(1.0);
    b1.language = Some("en".to_string());
    b1.add_format(BookFormat::new(
        "epub",
        "dune.epub",
        "Frank Herbert/Dune/dune.epub",
        12345,
    ));
    let tag_sf = Tag::new("Sci-Fi");
    tag_repo.save(&tag_sf).unwrap();
    b1.add_tag(tag_sf);

    book_repo.save(&b1).unwrap();
    assert_eq!(book_repo.count().unwrap(), 1);

    let loaded = book_repo.find_by_id(&b1.id).unwrap().expect("book found");
    assert_eq!(loaded.title, "Dune");
    assert_eq!(loaded.language.as_deref(), Some("en"));
    assert_eq!(loaded.formats.len(), 1);
    assert_eq!(loaded.tags.len(), 1);

    // Search & language batch update
    let found = book_repo
        .search_books(Some("dune"), Some("Sci-Fi"))
        .unwrap();
    assert_eq!(found.len(), 1);

    let updated = book_repo
        .update_language_batch(&[(b1.id.clone(), Some("fr".to_string()))])
        .unwrap();
    assert_eq!(updated, 1);
    let reloaded = book_repo.find_by_id(&b1.id).unwrap().unwrap();
    assert_eq!(reloaded.language.as_deref(), Some("fr"));

    // Content indexing & search
    book_repo
        .replace_book_content(
            &b1.id,
            &[(
                0,
                "Chapter 1".to_string(),
                "Arrakis is a desert planet.".to_string(),
            )],
        )
        .unwrap();
    let hits = book_repo.search_book_content("Arrakis", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].book_id, b1.id);

    // 2. Tag counts
    let tag_counts = tag_repo.find_tags_with_book_counts().unwrap();
    assert_eq!(tag_counts.get("Sci-Fi"), Some(&1));

    // 3. Params
    param_repo.set_value("theme", "dark").unwrap();
    assert_eq!(
        param_repo.get_value("theme").unwrap().as_deref(),
        Some("dark")
    );
    let p = Param::new("p1", "plug", "k1", "{\"a\":1}");
    param_repo.save(&p).unwrap();
    assert!(param_repo
        .find_by_plugin_id_and_key("plug", "k1")
        .unwrap()
        .is_some());

    // 4. Sync events & deltas
    let evt = SyncEvent {
        id: uuid::Uuid::new_v4().to_string(),
        client_id: "c1".to_string(),
        timestamp: chrono::Utc::now().to_rfc3339(),
        action: SyncAction::BookCreated {
            book: reloaded.clone(),
            formats: reloaded.formats.clone(),
            tags: Vec::new(),
        },
    };
    sync_repo.record_event(&evt).unwrap();
    assert_eq!(sync_repo.count_unsynced_events().unwrap(), 1);
    sync_repo
        .mark_events_synced(
            std::slice::from_ref(&evt.id),
            &chrono::Utc::now().to_rfc3339(),
        )
        .unwrap();
    assert_eq!(sync_repo.count_unsynced_events().unwrap(), 0);
    sync_repo.mark_delta_applied("delta_1.json", "c1").unwrap();
    assert!(sync_repo.is_delta_applied("delta_1.json").unwrap());

    // 5. Virtual Libraries
    let vl = VirtualLibrary {
        id: uuid::Uuid::new_v4().to_string(),
        name: "French Books".to_string(),
        query: "language:fr".to_string(),
        color: Some("#6366f1".to_string()),
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    vl_repo.save(&vl).unwrap();
    assert_eq!(vl_repo.find_all().unwrap().len(), 1);
    assert!(vl_repo.delete(&vl.id).unwrap());

    // 6. Custom Columns
    let col = CustomColumnDefinition {
        id: uuid::Uuid::new_v4().to_string(),
        key: "edition".to_string(),
        label: "Édition".to_string(),
        column_type: CustomColumnType::Text,
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    col_repo.save_definition(&col).unwrap();
    col_repo.set_value(&b1.id, &col.id, "Pocket").unwrap();
    let vals = col_repo.get_values_for_book(&b1.id).unwrap();
    assert_eq!(vals.get("edition").map(String::as_str), Some("Pocket"));
    assert!(col_repo.delete_definition(&col.id).unwrap());

    // Cleanup
    book_repo.delete_all().unwrap();
    assert_eq!(book_repo.count().unwrap(), 0);
}

#[test]
#[ignore = "requires VELLUM_TEST_POSTGRES_URL (run with `cargo test -- --ignored`)"]
fn test_postgres_integration_when_configured() {
    let url = std::env::var("VELLUM_TEST_POSTGRES_URL")
        .expect("VELLUM_TEST_POSTGRES_URL must be set to run PostgreSQL integration tests");
    let db = Database::open_url(&url).expect("connect to PostgreSQL");
    assert_eq!(db.kind(), DbKind::Postgres);
    run_full_crud_suite(db);
}

#[test]
#[ignore = "requires VELLUM_TEST_MYSQL_URL (run with `cargo test -- --ignored`)"]
fn test_mysql_integration_when_configured() {
    let url = std::env::var("VELLUM_TEST_MYSQL_URL")
        .expect("VELLUM_TEST_MYSQL_URL must be set to run MySQL integration tests");
    let db = Database::open_url(&url).expect("connect to MySQL");
    assert_eq!(db.kind(), DbKind::Mysql);
    run_full_crud_suite(db);
}
