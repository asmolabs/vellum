#![allow(clippy::unwrap_used)]

use std::fs::File;
use std::io::Write;
use tempfile::TempDir;
use vellum_domain::{Book, DeviceKind, DeviceSyncPlugin};
use vellum_plugins::ereader::{
    convert_epub_to_kepub, GenericSyncPlugin, KindleSyncPlugin, KoboSyncPlugin,
};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

#[test]
fn test_kepubify_injection() {
    let temp = TempDir::new().unwrap();
    let epub_in = temp.path().join("source.epub");
    let kepub_out = temp.path().join("target.kepub.epub");

    // Create minimal valid epub
    {
        let file = File::create(&epub_in).unwrap();
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default();

        zip.start_file("mimetype", opts).unwrap();
        zip.write_all(b"application/epub+zip").unwrap();

        zip.start_file("OEBPS/chapter1.xhtml", opts).unwrap();
        zip.write_all(
            r#"<?xml version="1.0" encoding="utf-8"?>
            <html xmlns="http://www.w3.org/1999/xhtml">
              <body>
                <p>Premier paragraphe du chapitre 1.</p>
                <p>Deuxième paragraphe avec du texte intéressant.</p>
              </body>
            </html>"#
                .as_bytes(),
        )
        .unwrap();

        zip.finish().unwrap();
    }

    // Convert to kepub
    convert_epub_to_kepub(&epub_in, &kepub_out).expect("conversion to kepub");
    assert!(kepub_out.exists());

    // Inspect kepub output
    let file = File::open(&kepub_out).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    // 1. mimetype must be the first ZIP entry and stored uncompressed
    {
        let first = zip.by_index(0).unwrap();
        assert_eq!(first.name().unwrap(), "mimetype");
        assert_eq!(first.compression(), zip::CompressionMethod::Stored);
    }

    let mut ch1 = zip.by_name("OEBPS/chapter1.xhtml").unwrap();
    let mut content = String::new();
    std::io::Read::read_to_string(&mut ch1, &mut content).unwrap();

    assert!(content.contains(r#"<div id="book-columns"><div id="book-inner">"#));
    assert!(content.contains("</div></div>"));
    assert!(content.contains(r#"<span class="koboSpan" id="kobo.1.1">"#));
    assert!(content.contains(r#"<span class="koboSpan" id="kobo.2.1">"#));
    assert!(content.contains("Premier paragraphe du chapitre 1."));
    // Output must remain valid strict XML/XHTML for the Kobo ACCESS engine
    roxmltree::Document::parse(&content).expect("KEPUB XHTML must be strictly valid XML");
}

#[test]
fn test_kepubify_preserves_nested_tags_and_skips_code_blocks() {
    let temp = TempDir::new().unwrap();
    let epub_in = temp.path().join("rich.epub");
    let kepub_out = temp.path().join("rich.kepub.epub");

    {
        let file = File::create(&epub_in).unwrap();
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default();

        zip.start_file("OEBPS/ch.xhtml", opts).unwrap();
        zip.write_all(
            r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
  <head><title>Test</title></head>
  <body>
    <h1>Chapitre 1</h1>
    <p>Texte avec <em>italique</em> et <strong>gras</strong>.</p>
    <pre><code>let x = 1;</code></pre>
  </body>
</html>"#
                .as_bytes(),
        )
        .unwrap();

        zip.start_file("mimetype", opts).unwrap();
        zip.write_all(b"application/epub+zip").unwrap();

        zip.finish().unwrap();
    }

    convert_epub_to_kepub(&epub_in, &kepub_out).expect("kepubify rich epub");

    let file = File::open(&kepub_out).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    assert_eq!(zip.by_index(0).unwrap().name().unwrap(), "mimetype");

    let mut ch = zip.by_name("OEBPS/ch.xhtml").unwrap();
    let mut content = String::new();
    std::io::Read::read_to_string(&mut ch, &mut content).unwrap();

    // Must parse strictly as valid XML (no <span> crossing <em>/<strong> boundaries)
    roxmltree::Document::parse(&content).expect("rich KEPUB XHTML must be valid XML");
    assert!(content.contains(r#"<div id="book-columns"><div id="book-inner">"#));
    assert!(content.contains("kobo-vellum-style"));
    assert!(content.contains(r#"<em><span class="koboSpan""#));
    // Code blocks must not be polluted with koboSpan
    assert!(content.contains("<pre><code>let x = 1;</code></pre>"));
}

#[test]
fn test_kobo_export_preserves_existing_file_by_default() {
    let temp = TempDir::new().unwrap();
    let kobo_mount = temp.path().join("KOBOeReader");
    std::fs::create_dir_all(kobo_mount.join(".kobo")).unwrap();

    let src_v1 = temp.path().join("book_v1.txt");
    let src_v2 = temp.path().join("book_v2.txt");
    std::fs::write(&src_v1, b"version-1-original").unwrap();
    std::fs::write(&src_v2, b"version-2-new").unwrap();

    let plugin = KoboSyncPlugin::new();
    let book = Book::new("Dune", "Frank Herbert");

    let exported1 = plugin
        .export_book(
            &book,
            &src_v1,
            &kobo_mount,
            &std::collections::HashMap::new(),
        )
        .unwrap();
    assert_eq!(std::fs::read(&exported1).unwrap(), b"version-1-original");

    // Re-exporting with default config must NOT overwrite the existing file (preserves Kobo reading position)
    let exported2 = plugin
        .export_book(
            &book,
            &src_v2,
            &kobo_mount,
            &std::collections::HashMap::new(),
        )
        .unwrap();
    assert_eq!(exported1, exported2);
    assert_eq!(std::fs::read(&exported2).unwrap(), b"version-1-original");

    // Explicit overwriteExisting = true updates the file
    let mut cfg = std::collections::HashMap::new();
    cfg.insert(
        "overwriteExisting".to_string(),
        serde_json::Value::Bool(true),
    );
    let exported3 = plugin
        .export_book(&book, &src_v2, &kobo_mount, &cfg)
        .unwrap();
    assert_eq!(std::fs::read(&exported3).unwrap(), b"version-2-new");
}

#[test]
fn test_kobo_sync_plugin_lifecycle() {
    let temp = TempDir::new().unwrap();
    let kobo_mount = temp.path().join("KOBOeReader");
    let dot_kobo = kobo_mount.join(".kobo");
    std::fs::create_dir_all(&dot_kobo).unwrap();

    // 1. Setup mock Kobo SQLite database
    let db_path = dot_kobo.join("KoboReader.sqlite");
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute(
            "CREATE TABLE content (
                ContentID TEXT PRIMARY KEY,
                ContentType INTEGER,
                Title TEXT,
                Attribution TEXT,
                ___PercentRead REAL,
                ReadStatus INTEGER,
                DateLastRead TEXT,
                MimeType TEXT
            )",
            [],
        )
        .unwrap();

        conn.execute(
            "CREATE TABLE Bookmark (
                VolumeID TEXT,
                Text TEXT,
                Annotation TEXT,
                ChapterProgress REAL,
                DateCreated TEXT
            )",
            [],
        )
        .unwrap();

        conn.execute(
            "INSERT INTO content (ContentID, ContentType, Title, Attribution, ___PercentRead, ReadStatus, DateLastRead)
             VALUES ('Books/Frank Herbert/Dune.epub', 6, 'Dune', 'Frank Herbert', 45.5, 1, '2026-10-18T10:00:00Z')",
            [],
        ).unwrap();

        conn.execute(
            "INSERT INTO Bookmark (VolumeID, Text, Annotation, ChapterProgress, DateCreated)
             VALUES ('Books/Frank Herbert/Dune.epub', 'Je ne connaîtrai pas la peur.', 'Citation culte', 0.12, '2026-10-18T11:00:00Z')",
            [],
        ).unwrap();
    }

    let plugin = KoboSyncPlugin::new();
    assert_eq!(plugin.device_kind(), DeviceKind::Kobo);

    // 2. Detection
    let detected = plugin.detect_device(Some(&kobo_mount));
    assert_eq!(detected.as_deref(), Some(kobo_mount.as_path()));

    // 3. List books
    let books = plugin.list_books(&kobo_mount).unwrap();
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].title, "Dune");
    assert_eq!(books[0].author, "Frank Herbert");
    assert_eq!(books[0].progress_percent, Some(45.5));

    // 4. Export a book
    let src_file = temp.path().join("Neuromancer.txt");
    std::fs::write(
        &src_file,
        "Le ciel au-dessus du port était couleur de télé calée sur un canal vide.",
    )
    .unwrap();
    let book = Book::new("Neuromancer", "William Gibson");
    let exported = plugin
        .export_book(
            &book,
            &src_file,
            &kobo_mount,
            &std::collections::HashMap::new(),
        )
        .unwrap();

    assert!(exported.exists());
    assert!(exported.to_string_lossy().contains("William Gibson"));

    // 5. Reading progress
    let progress = plugin.get_reading_progress(&kobo_mount).unwrap();
    assert_eq!(progress.len(), 1);
    assert_eq!(progress[0].book_title, "Dune");
    assert_eq!(progress[0].progress_percent, 45.5);

    // 6. Annotations
    let ann = plugin.get_annotations(&kobo_mount).unwrap();
    assert_eq!(ann.len(), 1);
    assert!(ann[0].text.contains("Je ne connaîtrai pas la peur"));
    assert_eq!(ann[0].note.as_deref(), Some("Citation culte"));
}

#[test]
fn test_kobo_list_books_filters_missing_sideloaded_files_and_includes_disk_files() {
    let temp = TempDir::new().unwrap();
    let kobo_mount = temp.path().join("KOBOeReader");
    let kobo_dir = kobo_mount.join(".kobo");
    let books_dir = kobo_mount.join("Books/Author");
    std::fs::create_dir_all(&kobo_dir).unwrap();
    std::fs::create_dir_all(&books_dir).unwrap();

    // Existing sideloaded book
    std::fs::write(books_dir.join("Present.kepub.epub"), b"epub").unwrap();
    // Newly transferred book not yet in KoboReader.sqlite
    std::fs::write(books_dir.join("NewTransfer.kepub.epub"), b"epub").unwrap();
    // macOS AppleDouble file that must be ignored
    std::fs::write(books_dir.join("._Present.kepub.epub"), b"appledouble").unwrap();

    let db_path = kobo_dir.join("KoboReader.sqlite");
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute(
            "CREATE TABLE content (
                ContentID TEXT PRIMARY KEY,
                ContentType INTEGER,
                Title TEXT,
                Attribution TEXT,
                ___PercentRead REAL,
                ReadStatus INTEGER,
                DateLastRead TEXT,
                MimeType TEXT
            )",
            [],
        )
        .unwrap();

        conn.execute(
            "INSERT INTO content (ContentID, ContentType, Title, Attribution, ___PercentRead)
             VALUES ('file:///mnt/onboard/Books/Author/Present.kepub.epub', 6, 'Present Book', 'Some Author', 25.0)",
            [],
        )
        .unwrap();
        // Stale entry whose file was deleted or became FSCK0000.000
        conn.execute(
            "INSERT INTO content (ContentID, ContentType, Title, Attribution, ___PercentRead)
             VALUES ('file:///mnt/onboard/Books/Author/Missing.kepub.epub', 6, 'Missing Book', 'Some Author', 0.0)",
            [],
        )
        .unwrap();
    }

    let plugin = KoboSyncPlugin::new();
    let books = plugin.list_books(&kobo_mount).unwrap();
    let titles: Vec<&str> = books.iter().map(|b| b.title.as_str()).collect();

    assert!(titles.contains(&"Present Book"));
    assert!(titles.iter().any(|t| t.contains("NewTransfer")));
    assert!(!titles.contains(&"Missing Book"));
    assert!(!books.iter().any(|b| b.filename.starts_with("._")));
}

#[test]
fn test_kindle_sync_plugin_lifecycle() {
    let temp = TempDir::new().unwrap();
    let kindle_mount = temp.path().join("Kindle");
    let docs_dir = kindle_mount.join("documents");
    let sys_dir = kindle_mount.join("system");
    std::fs::create_dir_all(&docs_dir).unwrap();
    std::fs::create_dir_all(&sys_dir).unwrap();

    // 1. Put a book and clippings file
    let mobi_file = docs_dir.join("Hyperion.mobi");
    std::fs::write(&mobi_file, b"MOBI mock binary data").unwrap();

    let clippings = docs_dir.join("My Clippings.txt");
    std::fs::write(
        &clippings,
        r"
Hyperion (Dan Simmons)
- Votre surlignement sur la page 15 | emplacement 210-212 | Ajouté le mardi 10 mars 2026 14:00:00

Le criquet du temps chantait dans les herbes mortes.
==========
",
    )
    .unwrap();

    let plugin = KindleSyncPlugin::new();
    assert_eq!(plugin.device_kind(), DeviceKind::Kindle);

    // 2. Detection
    let detected = plugin.detect_device(Some(&kindle_mount));
    assert_eq!(detected.as_deref(), Some(kindle_mount.as_path()));

    // 3. List books
    let books = plugin.list_books(&kindle_mount).unwrap();
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].filename, "Hyperion.mobi");

    // 4. Export book
    let src_file = temp.path().join("Solaris.azw3");
    std::fs::write(&src_file, b"AZW3 mock data").unwrap();
    let book = Book::new("Solaris", "Stanislaw Lem");
    let exported = plugin
        .export_book(
            &book,
            &src_file,
            &kindle_mount,
            &std::collections::HashMap::new(),
        )
        .unwrap();
    assert!(exported.exists());
    assert!(exported.to_string_lossy().contains("Stanislaw Lem"));

    // 5. Annotations
    let ann = plugin.get_annotations(&kindle_mount).unwrap();
    assert_eq!(ann.len(), 1);
    assert_eq!(ann[0].book_title, "Hyperion");
    assert!(ann[0].text.contains("Le criquet du temps chantait"));
}

#[test]
fn test_generic_sync_plugin_lifecycle() {
    let temp = TempDir::new().unwrap();
    let generic_mount = temp.path().join("Xteink");
    let books_dir = generic_mount.join("books");
    std::fs::create_dir_all(&books_dir).unwrap();

    let sample = books_dir.join("Ursula Le Guin - Les Depossedes.epub");
    std::fs::write(&sample, b"EPUB mock data").unwrap();

    let plugin = GenericSyncPlugin::new();
    assert_eq!(plugin.device_kind(), DeviceKind::Generic);

    let detected = plugin.detect_device(Some(&generic_mount));
    assert_eq!(detected.as_deref(), Some(generic_mount.as_path()));

    let books = plugin.list_books(&generic_mount).unwrap();
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].title, "Les Depossedes");
    assert_eq!(books[0].author, "Ursula Le Guin");

    let src_file = temp.path().join("Dune.epub");
    std::fs::write(&src_file, b"Dune mock data").unwrap();
    let book = Book::new("Dune", "Frank Herbert");
    let exported = plugin
        .export_book(
            &book,
            &src_file,
            &generic_mount,
            &std::collections::HashMap::new(),
        )
        .unwrap();

    assert!(exported.exists());
    assert!(exported.to_string_lossy().contains("Frank Herbert"));
}
