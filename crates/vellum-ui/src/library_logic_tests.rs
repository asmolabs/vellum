use super::*;
use crate::components::bulk_edit_modal::BulkEditRequest;
use crate::components::detail_drawer::SaveMetadataRequest;
use chrono::TimeZone;
use vellum_domain::Tag;

const TABLE_ROW_HEIGHT_PX: f64 = 57.0;

fn sample_book(id: &str, title: &str, author: &str, added_day: u32) -> Book {
    let mut b = Book::new(title, author);
    b.id = id.to_string();
    b.added_at = chrono::Utc
        .with_ymd_and_hms(2026, 3, added_day, 12, 0, 0)
        .unwrap()
        .to_rfc3339();
    b
}

#[test]
fn test_compute_tags_counts_sorts_by_count_desc_then_name() {
    let mut b1 = sample_book("1", "Dune", "Frank Herbert", 1);
    b1.tags = vec![Tag::new("Sci-Fi"), Tag::new("Classic")];
    let mut b2 = sample_book("2", "Foundation", "Isaac Asimov", 2);
    b2.tags = vec![Tag::new("Sci-Fi"), Tag::new("Space")];

    let counts = compute_tags_counts(&[b1, b2]);
    assert_eq!(
        counts,
        vec![
            ("Sci-Fi".to_string(), 2),
            ("Classic".to_string(), 1),
            ("Space".to_string(), 1),
        ]
    );
}

#[test]
fn test_compute_series_counts_ignores_blank_and_trims() {
    let mut b1 = sample_book("1", "Dune", "Frank Herbert", 1);
    b1.series = Some(" Dune Chronicles ".to_string());
    let mut b2 = sample_book("2", "Dune Messiah", "Frank Herbert", 2);
    b2.series = Some("Dune Chronicles".to_string());
    let mut b3 = sample_book("3", "Standalone", "Author", 3);
    b3.series = Some("   ".to_string());

    let counts = compute_series_counts(&[b1, b2, b3]);
    assert_eq!(counts, vec![("Dune Chronicles".to_string(), 2)]);
}

#[test]
fn test_filter_by_status_tag_series_and_virtual_library() {
    let mut b1 = sample_book("1", "Book A", "Alice", 1);
    b1.progress_percent = 40.0;
    b1.tags = vec![Tag::new("Fantasy")];
    b1.series = Some("Realm".to_string());

    let mut b2 = sample_book("2", "Book B", "Bob", 2);
    b2.is_finished = true;
    b2.progress_percent = 100.0;
    b2.tags = vec![Tag::new("Fantasy")];
    b2.series = Some("Realm".to_string());

    let b3 = sample_book("3", "Book C", "Charlie", 3);
    let books = [b1, b2, b3];

    let reading = filter_and_sort_books(
        &books,
        FilterStatus::Reading,
        SortOption::TitleAsc,
        Some("Fantasy"),
        Some("Realm"),
        "",
        None,
    );
    assert_eq!(reading.len(), 1);
    assert_eq!(reading[0].id, "1");

    let vl = filter_and_sort_books(
        &books,
        FilterStatus::All,
        SortOption::RecentAdded,
        None,
        None,
        "",
        Some("author:Bob"),
    );
    assert_eq!(vl.len(), 1);
    assert_eq!(vl[0].id, "2");
}

#[test]
fn test_filter_and_sort_options() {
    let mut b1 = sample_book("1", "Zulu", "B Author", 1);
    b1.progress_percent = 10.0;
    let mut b2 = sample_book("2", "Alpha", "A Author", 5);
    b2.progress_percent = 90.0;
    let books = [b1, b2];

    let title_asc = filter_and_sort_books(
        &books,
        FilterStatus::All,
        SortOption::TitleAsc,
        None,
        None,
        "",
        None,
    );
    assert_eq!(title_asc[0].title, "Alpha");

    let title_desc = filter_and_sort_books(
        &books,
        FilterStatus::All,
        SortOption::TitleDesc,
        None,
        None,
        "",
        None,
    );
    assert_eq!(title_desc[0].title, "Zulu");

    let author_asc = filter_and_sort_books(
        &books,
        FilterStatus::All,
        SortOption::AuthorAsc,
        None,
        None,
        "",
        None,
    );
    assert_eq!(author_asc[0].author, "A Author");

    let progress_desc = filter_and_sort_books(
        &books,
        FilterStatus::All,
        SortOption::ProgressDesc,
        None,
        None,
        "",
        None,
    );
    assert_eq!(progress_desc[0].id, "2");
}

#[test]
fn test_selection_stepping_and_next_focused_book_id() {
    let books = vec![
        sample_book("a", "A", "Author", 1),
        sample_book("b", "B", "Author", 2),
        sample_book("c", "C", "Author", 3),
    ];

    assert_eq!(resolve_active_index(&books, Some("b")), Some(1));
    assert_eq!(resolve_active_index(&books, Some("missing")), Some(0));
    assert_eq!(resolve_active_index(&[], None), None);

    assert_eq!(step_selection_index(0, -1, 3), 0);
    assert_eq!(step_selection_index(1, 1, 3), 2);
    assert_eq!(step_selection_index(2, 5, 3), 2);

    assert_eq!(
        next_focused_book_id(&books, Some("a"), 1),
        Some("b".to_string())
    );
    assert_eq!(
        next_focused_book_id(&books, Some("c"), -1),
        Some("b".to_string())
    );
    assert_eq!(next_focused_book_id(&[], None, 1), None);
}

#[test]
fn test_typed_ui_request_structs() {
    let save_req = SaveMetadataRequest {
        book_id: "id-1".to_string(),
        title: "Titre".to_string(),
        author: "Auteur".to_string(),
        publisher: Some("Editeur".to_string()),
        description: Some("Desc".to_string()),
        isbn: Some("9780000000002".to_string()),
        publish_date: Some("2026-01-01".to_string()),
        series: Some("Serie".to_string()),
        series_index: Some(2.0),
        tags: vec!["tag1".to_string(), "tag2".to_string()],
    };
    assert_eq!(save_req.series_index, Some(2.0));
    assert_eq!(save_req.tags, vec!["tag1", "tag2"]);

    let bulk_req = BulkEditRequest {
        author: Some("Nouvel Auteur".to_string()),
        series: Some("Cycle".to_string()),
        auto_index: true,
        add_tags: vec!["SF".to_string()],
        remove_tags: vec!["Old".to_string()],
    };
    assert!(bulk_req.auto_index);
    assert_eq!(bulk_req.add_tags, vec!["SF"]);
    assert_eq!(bulk_req.remove_tags, vec!["Old"]);
}

#[test]
fn test_grid_window_from_measured_metrics() {
    let m = GridMetrics {
        cols: 6,
        row_px: 300.0,
        scroll_px: 0.0,
        viewport_px: 900.0,
    };
    let top = grid_window_from_metrics(1000, &m);
    assert_eq!((top.start_idx, top.top_spacer_px), (0, 0.0));
    assert_eq!(top.end_idx, 72);
    let total_rows = 1000_usize.div_ceil(6) as f64;
    assert_eq!(top.bottom_spacer_px, (total_rows - 12.0) * 300.0);

    let mid = grid_window_from_metrics(
        1000,
        &GridMetrics {
            scroll_px: 30_000.0,
            ..m
        },
    );
    assert_eq!(mid.start_idx, 96 * 6);
    assert_eq!(mid.top_spacer_px, 96.0 * 300.0);
    let nudged = grid_window_from_metrics(
        1000,
        &GridMetrics {
            scroll_px: 30_150.0,
            ..m
        },
    );
    assert_eq!(
        (nudged.start_idx, nudged.end_idx),
        (mid.start_idx, mid.end_idx)
    );
    let rendered_rows = (mid.end_idx - mid.start_idx).div_ceil(6) as f64;
    assert_eq!(
        mid.top_spacer_px + rendered_rows * 300.0 + mid.bottom_spacer_px,
        total_rows * 300.0
    );

    let unmeasured = grid_window_from_metrics(50, &GridMetrics { row_px: 0.0, ..m });
    assert_eq!((unmeasured.start_idx, unmeasured.end_idx), (0, 50));
}

#[test]
fn test_compute_table_window_bounds() {
    let empty = compute_table_window(0, 0.0, 500.0, TABLE_ROW_HEIGHT_PX);
    assert_eq!(empty.start_idx, 0);
    assert_eq!(empty.end_idx, 0);

    let top = compute_table_window(2000, 0.0, 570.0, TABLE_ROW_HEIGHT_PX);
    assert_eq!(top.start_idx, 0);
    assert_eq!(top.end_idx, 40);
    assert_eq!(top.top_spacer_px, 0.0);
    assert!(top.bottom_spacer_px > 0.0);

    let scrolled = compute_table_window(2000, 5700.0, 570.0, TABLE_ROW_HEIGHT_PX);
    assert_eq!(scrolled.start_idx, 80);
    assert_eq!(scrolled.end_idx, 140);
    assert!(scrolled.top_spacer_px > 0.0);
    assert!(scrolled.bottom_spacer_px > 0.0);

    assert!(same_table_window(
        (0.0, 570.0, TABLE_ROW_HEIGHT_PX),
        (180.0, 570.0, TABLE_ROW_HEIGHT_PX),
    ));
    assert!(!same_table_window(
        (0.0, 570.0, TABLE_ROW_HEIGHT_PX),
        (5700.0, 570.0, TABLE_ROW_HEIGHT_PX),
    ));

    let gm_a = GridMetrics {
        cols: 6,
        row_px: 260.0,
        scroll_px: 10.0,
        viewport_px: 780.0,
    };
    let gm_b = GridMetrics {
        scroll_px: 195.0,
        ..gm_a
    };
    let gm_far = GridMetrics {
        scroll_px: 3200.0,
        ..gm_a
    };
    assert!(same_grid_window(&gm_a, &gm_b));
    assert!(!same_grid_window(&gm_a, &gm_far));
}
