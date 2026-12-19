#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;

use tempfile::TempDir;
use vellum_domain::{BookConverterPlugin, BookFormatPlugin, BookTransformationPlugin};
use vellum_plugins::cleaner::OceanOfPdfCleanerPlugin;
use vellum_plugins::converter::epub_to_pdf::EpubToPdfConverterPlugin;
use vellum_plugins::converter::epub_to_text::EpubToTextConverterPlugin;
use vellum_plugins::converter::mobi_to_epub::decompress_palmdoc;
use vellum_plugins::converter::text_to_epub::TextToEpubConverterPlugin;
use vellum_plugins::external::ExternalPluginLoader;
use vellum_plugins::format::audiobook::AudiobookFormatPlugin;
use vellum_plugins::format::epub::EpubFormatPlugin;
use vellum_plugins::translator::glossary_manager::GlossaryManager;
use vellum_plugins::translator::html_parser::{
    build_bilingual_chapter, extract_paragraphs, rebuild_chapter_html, restore_inline_tags,
};
use vellum_plugins::translator::qa_validator::QualityAssuranceValidator;
use vellum_plugins::translator::segment_cache::TranslationSegmentCache;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

#[test]
fn test_epub_format_extraction_and_cleaning() {
    let temp = TempDir::new().expect("tempdir");
    let epub_path = temp.path().join("dirty.epub");

    {
        let f = File::create(&epub_path).expect("create epub");
        let mut zip = ZipWriter::new(f);
        let opts = SimpleFileOptions::default();

        zip.start_file("META-INF/container.xml", opts).unwrap();
        zip.write_all(
            br#"<?xml version="1.0"?>
            <container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
              <rootfiles>
                <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
              </rootfiles>
            </container>"#,
        )
        .unwrap();

        zip.start_file("OEBPS/content.opf", opts).unwrap();
        zip.write_all(
            br#"<?xml version="1.0" encoding="utf-8"?>
            <package xmlns="http://www.idpf.org/2007/opf" version="2.0">
              <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
                <dc:title>Dune - OceanofPDF.com</dc:title>
                <dc:creator>Frank Herbert</dc:creator>
                <dc:language>en</dc:language>
                <dc:description>Downloaded from OceanofPDF.com for free</dc:description>
              </metadata>
            </package>"#,
        )
        .unwrap();

        zip.start_file("OEBPS/chapter1.xhtml", opts).unwrap();
        zip.write_all(
            br#"<?xml version="1.0" encoding="utf-8"?>
            <html xmlns="http://www.w3.org/1999/xhtml">
              <body>
                <p>In the beginning was the desert.</p>
                <p>OceanofPDF.com</p>
                <p>Arrakis awaits.</p>
              </body>
            </html>"#,
        )
        .unwrap();
        zip.finish().unwrap();
    }

    let epub_plugin = EpubFormatPlugin::new();
    let meta = epub_plugin
        .extract_metadata(&epub_path, &HashMap::new())
        .expect("extract metadata");
    assert_eq!(meta.author.as_deref(), Some("Frank Herbert"));

    let cleaner = OceanOfPdfCleanerPlugin::new();
    let cleaned_path = cleaner
        .transform(&epub_path, &HashMap::new())
        .expect("clean epub");

    let cleaned_meta = epub_plugin
        .extract_metadata(&cleaned_path, &HashMap::new())
        .expect("extract cleaned metadata");
    assert_eq!(cleaned_meta.title.as_deref(), Some("Dune"));

    let txt_converter = EpubToTextConverterPlugin::new();
    let txt_path = temp.path().join("cleaned.txt");
    txt_converter
        .convert(&cleaned_path, &txt_path, &HashMap::new())
        .expect("convert epub to txt");

    let text_content = std::fs::read_to_string(&txt_path).expect("read txt");
    assert!(text_content.contains("In the beginning was the desert."));
    assert!(!text_content.to_lowercase().contains("oceanofpdf"));
}

#[test]
fn test_text_to_epub_and_epub_to_pdf_conversion() {
    let temp = TempDir::new().expect("tempdir");
    let txt_file = temp.path().join("Foundation.txt");
    std::fs::write(
        &txt_file,
        "Hari Seldon looked out over Trantor.\n\nPsychohistory predicted the fall of the Empire.",
    )
    .unwrap();

    let epub_file = temp.path().join("Foundation.epub");
    let txt_to_epub = TextToEpubConverterPlugin::new();
    txt_to_epub
        .convert(&txt_file, &epub_file, &HashMap::new())
        .expect("txt to epub");
    assert!(epub_file.exists());

    let pdf_file = temp.path().join("Foundation.pdf");
    let epub_to_pdf = EpubToPdfConverterPlugin::new();
    epub_to_pdf
        .convert(&epub_file, &pdf_file, &HashMap::new())
        .expect("epub to pdf");
    assert!(pdf_file.exists());
    assert!(std::fs::metadata(&pdf_file).unwrap().len() > 200);
}

#[test]
fn test_palmdoc_decompression() {
    let raw = b"Hello World";
    let decompressed = decompress_palmdoc(raw);
    assert_eq!(&decompressed, b"Hello World");
}

#[test]
fn test_translator_html_parser_qa_glossary_and_cache() {
    let html = r"<html><body><h1>Chapter 1</h1><p>She whispered <em>quietly</em> in the dark.</p></body></html>";
    let paragraphs = extract_paragraphs(html);
    assert_eq!(paragraphs.len(), 2);
    assert_eq!(paragraphs[0].marked_text, "Chapter 1");
    assert_eq!(
        paragraphs[1].marked_text,
        "She whispered {0}quietly{/0} in the dark."
    );

    let restored = restore_inline_tags(
        "Elle murmura {0}doucement{/0} dans l'obscurité.",
        &paragraphs[1].inline_tags,
    );
    assert_eq!(
        restored,
        "Elle murmura <em>doucement</em> dans l'obscurité."
    );

    let translated_inners = vec!["Chapitre 1".to_string(), restored];
    let rebuilt = rebuild_chapter_html(html, &paragraphs, &translated_inners);
    assert!(rebuilt.contains("<h1>Chapitre 1</h1>"));
    assert!(rebuilt.contains("<em>doucement</em>"));

    let bilingual = build_bilingual_chapter(html, &paragraphs, &translated_inners);
    assert!(bilingual.contains("vellum-bilingual-source"));
    assert!(bilingual.contains("vellum-bilingual-target"));

    let mut glossary = GlossaryManager::new();
    glossary.load_from_config("Winterfell -> Winterfell\nNight's Watch -> Garde de Nuit");
    let issues = QualityAssuranceValidator::validate_paragraph(
        0,
        "The Night's Watch protects the realm.",
        "Les patrouilleurs protègent le royaume.",
        Some(&glossary),
    );
    assert!(!issues.is_empty());

    let temp = TempDir::new().expect("tempdir");
    let cache =
        TranslationSegmentCache::new(Some(temp.path().to_path_buf()), "qwen2.5", "Français");
    cache.put("Hello world", "Bonjour le monde");
    assert_eq!(
        cache.get("Hello world").as_deref(),
        Some("Bonjour le monde")
    );
}

#[test]
fn test_audiobook_id3v2_metadata() {
    let temp = TempDir::new().expect("tempdir");
    let mp3_path = temp.path().join("sample.mp3");

    // Build minimal ID3v2.3 header with TIT2 ("Hyperion") and TPE1 ("Dan Simmons")
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"ID3");
    bytes.push(3); // v2.3
    bytes.push(0);
    bytes.push(0); // flags

    let mut frames = Vec::new();
    // TIT2 frame
    frames.extend_from_slice(b"TIT2");
    let title_payload = b"\x00Hyperion";
    frames.extend_from_slice(&(title_payload.len() as u32).to_be_bytes());
    frames.extend_from_slice(&[0, 0]);
    frames.extend_from_slice(title_payload);

    // TPE1 frame
    frames.extend_from_slice(b"TPE1");
    let author_payload = b"\x00Dan Simmons";
    frames.extend_from_slice(&(author_payload.len() as u32).to_be_bytes());
    frames.extend_from_slice(&[0, 0]);
    frames.extend_from_slice(author_payload);

    // Synchsafe size of frames
    let len = frames.len() as u32;
    bytes.push(((len >> 21) & 0x7F) as u8);
    bytes.push(((len >> 14) & 0x7F) as u8);
    bytes.push(((len >> 7) & 0x7F) as u8);
    bytes.push((len & 0x7F) as u8);
    bytes.extend_from_slice(&frames);

    std::fs::write(&mp3_path, &bytes).unwrap();

    let plugin = AudiobookFormatPlugin::new();
    let meta = plugin
        .extract_metadata(&mp3_path, &HashMap::new())
        .expect("extract mp3");
    assert_eq!(meta.title.as_deref(), Some("Hyperion"));
    assert_eq!(meta.author.as_deref(), Some("Dan Simmons"));
}

#[test]
fn test_external_plugin_loader_creates_and_loads_sample_plugin() {
    let temp = TempDir::new().expect("tempdir");
    let loader = ExternalPluginLoader::new(temp.path().to_path_buf());
    let loaded = loader.load_external_plugins();
    assert!(!loaded.is_empty());
    assert_eq!(loaded[0].descriptor().id, "ext-sample-stamper");
    let test_res = loaded[0].test_plugin(&HashMap::new());
    assert!(test_res.success);
}

#[test]
fn test_google_books_enricher_plugin_metadata() {
    use vellum_domain::VellumPlugin;
    use vellum_plugins::enricher::GoogleBooksEnricherPlugin;

    let enricher = GoogleBooksEnricherPlugin::new();
    let desc = enricher.descriptor();
    assert_eq!(desc.id, "google-books-enricher");
    assert!(desc.config_schema.iter().any(|c| c.key == "api_key"));
    assert!(desc
        .config_schema
        .iter()
        .any(|c| c.key == "fallback_openlibrary"));

    let test_result = enricher.test_configuration(&HashMap::new());
    // In CI or offline test, it will return either success HTTP 200 or connection error, but shouldn't panic
    assert!(!test_result.message.is_empty());
}

#[test]
fn test_comic_and_pdf_formats_and_cbz_pdf_roundtrip() {
    use std::io::Write as _;
    use vellum_plugins::converter::cbz_to_pdf::CbzToPdfConverterPlugin;
    use vellum_plugins::converter::pdf_to_cbz::PdfToCbzConverterPlugin;
    use vellum_plugins::format::comic::ComicFormatPlugin;
    use vellum_plugins::format::pdf::PdfFormatPlugin;

    let temp = TempDir::new().expect("tempdir");
    let cbz_path = temp.path().join("akira.cbz");

    // Generate a valid 8x8 PNG image
    let mut png_bytes = Vec::new();
    {
        let img = image::RgbImage::from_pixel(8, 8, image::Rgb([40, 120, 220]));
        img.write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .expect("encode png");
    }

    {
        let f = std::fs::File::create(&cbz_path).unwrap();
        let mut zip = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("ComicInfo.xml", opts).unwrap();
        zip.write_all(
            b"<?xml version=\"1.0\"?><ComicInfo><Title>Akira T1</Title><Writer>Katsuhiro Otomo</Writer><Series>Akira</Series><Number>1</Number></ComicInfo>",
        )
        .unwrap();
        zip.start_file("001.png", opts).unwrap();
        zip.write_all(&png_bytes).unwrap();
        zip.finish().unwrap();
    }

    let comic_fmt = ComicFormatPlugin::new();
    let meta = comic_fmt
        .extract_metadata(&cbz_path, &HashMap::new())
        .expect("comic metadata");
    assert_eq!(meta.title.as_deref(), Some("Akira - Akira T1 #1"));
    assert_eq!(meta.author.as_deref(), Some("Katsuhiro Otomo"));
    assert_eq!(meta.series.as_deref(), Some("Akira"));
    assert_eq!(meta.series_index, Some(1.0));
    assert!(meta.cover_data.is_some());

    // Convert CBZ -> PDF
    let pdf_path = temp.path().join("akira.pdf");
    CbzToPdfConverterPlugin::new()
        .convert(&cbz_path, &pdf_path, &HashMap::new())
        .expect("cbz to pdf");
    let pdf_bytes = std::fs::read(&pdf_path).unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF"));

    // Extract PDF metadata without error
    let _pdf_meta = PdfFormatPlugin::new()
        .extract_metadata(&pdf_path, &HashMap::new())
        .expect("pdf metadata");

    // Convert PDF -> CBZ
    let roundtrip_cbz = temp.path().join("roundtrip.cbz");
    PdfToCbzConverterPlugin::new()
        .convert(&pdf_path, &roundtrip_cbz, &HashMap::new())
        .expect("pdf to cbz");
    assert!(roundtrip_cbz.exists());
    let archive = zip::ZipArchive::new(std::fs::File::open(&roundtrip_cbz).unwrap()).unwrap();
    assert!(!archive.is_empty());
}

#[test]
fn test_epub_translation_pipeline_with_mock_llm_server() {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use vellum_plugins::translator::pipeline::translate_epub;

    let temp = TempDir::new().expect("tempdir");
    let src_epub = temp.path().join("source.epub");
    let out_epub = temp.path().join("translated.epub");

    {
        let f = std::fs::File::create(&src_epub).unwrap();
        let mut zip = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("mimetype", opts).unwrap();
        zip.write_all(b"application/epub+zip").unwrap();
        zip.start_file("OEBPS/content.opf", opts).unwrap();
        zip.write_all(
            b"<?xml version=\"1.0\"?><package><metadata><dc:language>en</dc:language></metadata></package>",
        )
        .unwrap();
        zip.start_file("OEBPS/ch1.xhtml", opts).unwrap();
        zip.write_all(
            b"<?xml version=\"1.0\"?><html><body><h1>Chapter One</h1><p>Hello brave new world of books.</p></body></html>",
        )
        .unwrap();
        zip.finish().unwrap();
    }

    // Minimal local mock OpenAI-compatible /chat/completions endpoint
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server_handle = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut req_buf = [0u8; 4096];
            let _ = stream.read(&mut req_buf);
            let body = r#"{"choices":[{"message":{"content":"[1] Chapitre Un\n[2] Bonjour le meilleur des mondes des livres."}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let mut cfg = HashMap::new();
    cfg.insert("provider".to_string(), "OpenAI Compatible".to_string());
    cfg.insert("baseUrl".to_string(), format!("http://127.0.0.1:{port}/v1"));
    cfg.insert("model".to_string(), "mock-llm".to_string());
    cfg.insert("targetLanguage".to_string(), "Français".to_string());
    cfg.insert("enableCharter".to_string(), "false".to_string());
    cfg.insert("enableQa".to_string(), "false".to_string());
    cfg.insert("enableCache".to_string(), "false".to_string());
    cfg.insert("bilingualMode".to_string(), "true".to_string());

    let stats = translate_epub(&src_epub, &out_epub, &cfg).expect("translate epub");
    let _ = server_handle.join();

    assert_eq!(stats.chapters_processed, 1);
    assert_eq!(stats.paragraphs_translated, 2);

    let mut out_archive = zip::ZipArchive::new(std::fs::File::open(&out_epub).unwrap()).unwrap();
    let mut ch_html = String::new();
    out_archive
        .by_name("OEBPS/ch1.xhtml")
        .unwrap()
        .read_to_string(&mut ch_html)
        .unwrap();
    assert!(ch_html.contains("Bonjour le meilleur des mondes"));
}

#[test]
fn test_epub_language_detection_overrides_bogus_opf_tags() {
    let temp = TempDir::new().expect("tempdir");
    let epub_path = temp.path().join("indesign_bug.epub");

    {
        let f = File::create(&epub_path).expect("create epub");
        let mut zip = ZipWriter::new(f);
        let opts = SimpleFileOptions::default();

        zip.start_file("META-INF/container.xml", opts).unwrap();
        zip.write_all(
            br#"<?xml version="1.0"?>
            <container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
              <rootfiles>
                <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
              </rootfiles>
            </container>"#,
        )
        .unwrap();

        // Simule l'export Adobe InDesign / Sigil avec <dc:language>ar</dc:language> et <dc:language>en</dc:language>
        // sur un roman intégralement en français.
        zip.start_file("OEBPS/content.opf", opts).unwrap();
        zip.write_all(
            r#"<?xml version="1.0" encoding="utf-8"?>
            <package xmlns="http://www.idpf.org/2007/opf" version="2.0">
              <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
                <dc:title>La Femme de Ménage</dc:title>
                <dc:creator>Freida McFadden</dc:creator>
                <dc:language>ar</dc:language>
                <dc:language>en</dc:language>
              </metadata>
              <manifest>
                <item id="ch1" href="Text/chapitre1.xhtml" media-type="application/xhtml+xml"/>
              </manifest>
              <spine>
                <itemref idref="ch1"/>
              </spine>
            </package>"#
                .as_bytes(),
        )
        .unwrap();

        zip.start_file("OEBPS/Text/chapitre1.xhtml", opts).unwrap();
        zip.write_all(
            r#"<?xml version="1.0" encoding="utf-8"?>
            <html xmlns="http://www.w3.org/1999/xhtml">
              <head><title>Chapitre 1</title><style>body { font-family: serif; }</style></head>
              <body>
                <p>Dans l&rsquo;attente d&rsquo;une explication, Marie resta dans la grande maison
                pendant huit mois. Elle sentit ses forces revenir lentement mais sûrement, tandis
                que les nuages pluvieux se dispersaient sur la colline et que le vent de l&rsquo;hiver
                soufflait à travers les fenêtres du salon silencieux où son frère lisait un vieux
                journal avec une tasse de café chaud posée sur la table.</p>
              </body>
            </html>"#
                .as_bytes(),
        )
        .unwrap();
        zip.finish().unwrap();
    }

    let epub_plugin = EpubFormatPlugin::new();
    let meta = epub_plugin
        .extract_metadata(&epub_path, &HashMap::new())
        .expect("extract metadata");
    assert_eq!(meta.language.as_deref(), Some("fr"));
}
