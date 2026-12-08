//! Native EPUB → AZW3 (KF8) writer: builds a synthetic EPUB, converts it with the native engine
//! and parses the result back (`PalmDB`, record 0, EXTH, text, indices, resources).

#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Cursor, Write};
use std::path::Path;

use serde_json::Value;
use tempfile::TempDir;
use vellum_domain::{BookConverterPlugin, BookFormatPlugin, VellumPlugin};
use vellum_plugins::converter::epub_to_azw3::EpubToAzw3ConverterPlugin;
use vellum_plugins::converter::kf8::reader::{
    kf8_parts, read_fdst, read_index, read_text, MobiHeader, PalmDb,
};
use vellum_plugins::converter::kf8::utils::NULL_INDEX;
use vellum_plugins::converter::mobi_to_epub::MobiToEpubConverterPlugin;
use vellum_plugins::format::mobi::MobiFormatPlugin;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const UUID: &str = "1b4e28ba-2fa1-11d2-883f-0016cb7d0d6e";

fn jpeg(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
    });
    let mut buf = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Jpeg)
        .unwrap();
    buf
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([x as u8, y as u8, 200, 255]));
    let mut buf = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
        .unwrap();
    buf
}

fn build_epub(path: &Path) {
    let mut zip = ZipWriter::new(std::fs::File::create(path).unwrap());
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflate = SimpleFileOptions::default();
    let mut add = |name: &str, data: &[u8], opts: SimpleFileOptions| {
        zip.start_file(name, opts).unwrap();
        zip.write_all(data).unwrap();
    };
    add("mimetype", b"application/epub+zip", stored);
    add(
        "META-INF/container.xml",
        br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        deflate,
    );
    let opf = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:title>L’Été des Ébène</dc:title>
    <dc:creator opf:role="aut">Émile Zola</dc:creator>
    <dc:creator opf:role="aut">Jane Doe</dc:creator>
    <dc:language>fr</dc:language>
    <dc:publisher>Éditions Test</dc:publisher>
    <dc:description>Un livre &amp; une description.</dc:description>
    <dc:identifier id="uid" opf:scheme="uuid">urn:uuid:{UUID}</dc:identifier>
    <dc:identifier opf:scheme="ISBN">9782070360024</dc:identifier>
    <dc:date>2020-05-17</dc:date>
    <dc:subject>Roman</dc:subject>
    <dc:subject>Classique</dc:subject>
    <meta name="cover" content="cover-img"/>
  </metadata>
  <manifest>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="css" href="Styles/style.css" media-type="text/css"/>
    <item id="cover-img" href="Images/cover.jpg" media-type="image/jpeg"/>
    <item id="pic" href="Images/pic%20one.png" media-type="image/png"/>
    <item id="bg" href="Images/bg.png" media-type="image/png"/>
    <item id="ch1" href="Text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="Text/ch2.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine toc="ncx"><itemref idref="ch1"/><itemref idref="ch2"/></spine>
  <guide><reference type="text" title="Début" href="Text/ch1.xhtml"/></guide>
</package>"#
    );
    add("OEBPS/content.opf", opf.as_bytes(), deflate);
    add(
        "OEBPS/toc.ncx",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><head/><docTitle><text>T</text></docTitle><navMap>
<navPoint id="n1" playOrder="1"><navLabel><text>Chapitre 1</text></navLabel><content src="Text/ch1.xhtml"/>
  <navPoint id="n2" playOrder="2"><navLabel><text>Section 1.1 « été »</text></navLabel><content src="Text/ch1.xhtml#s11"/></navPoint>
</navPoint>
<navPoint id="n3" playOrder="3"><navLabel><text>Chapitre 2</text></navLabel><content src="Text/ch2.xhtml"/></navPoint>
</navMap></ncx>"#
            .as_bytes(),
        deflate,
    );
    add(
        "OEBPS/Styles/style.css",
        b"body { margin: 0 } .bg { background-image: url('../Images/bg.png') }",
        deflate,
    );
    add("OEBPS/Images/cover.jpg", &jpeg(600, 900), deflate);
    add("OEBPS/Images/pic one.png", &png(40, 30), deflate);
    add("OEBPS/Images/bg.png", &png(8, 8), deflate);

    let mut ch1 = String::from(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Chapitre 1</title>
<link rel="stylesheet" type="text/css" href="../Styles/style.css"/></head>
<body><h1 class="bg">Chapitre&nbsp;1</h1>
<p>Café crème&nbsp;: déjà vu, «&#160;guillemets&#160;» et <a href="ch2.xhtml#note1">note</a>.</p>
<p><img src="../Images/pic%20one.png" alt="image"/></p>
"#,
    );
    for i in 0..150 {
        let _ = writeln!(
            ch1,
            "<p>Paragraphe numéro {i} : il était une fois une histoire très longue, pleine d’accents éèàù.</p>"
        );
        if i == 75 {
            ch1.push_str("<h2 id=\"s11\">Section 1.1</h2>\n");
        }
    }
    ch1.push_str("</body></html>");
    add("OEBPS/Text/ch1.xhtml", ch1.as_bytes(), deflate);
    add(
        "OEBPS/Text/ch2.xhtml",
        br#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Chapitre 2</title><style type="text/css">p { text-indent: 1em }</style></head>
<body><h1>Chapitre 2</h1><p id="note1">Texte de la note &eacute;tonnante.</p><p><a href="ch1.xhtml#s11">Retour</a></p></body></html>"#,
        deflate,
    );
    zip.finish().unwrap();
}

fn native_config() -> HashMap<String, Value> {
    let mut c = HashMap::new();
    c.insert("engine".to_string(), Value::String("native".to_string()));
    c
}

fn exth_string(h: &MobiHeader, code: u32) -> String {
    h.exth_string(code).unwrap_or_default()
}

#[test]
fn test_native_epub_to_azw3_round_trip() {
    let temp = TempDir::new().unwrap();
    let epub = temp.path().join("book.epub");
    let azw3 = temp.path().join("out").join("book.azw3");
    build_epub(&epub);

    let plugin = EpubToAzw3ConverterPlugin::new();
    assert!(plugin.test_configuration(&native_config()).success);
    plugin.convert(&epub, &azw3, &native_config()).unwrap();
    let data = std::fs::read(&azw3).unwrap();

    // PalmDB header
    assert_eq!(&data[60..68], b"BOOKMOBI");
    assert!(
        data[..32].starts_with(b"L_Ete_des_Ebene"),
        "{:?}",
        &data[..32]
    );
    let db = PalmDb::parse(&data).unwrap();
    assert!(db.len() > 10);

    // Record 0: PalmDOC + MOBI 8 header
    let h = MobiHeader::parse(db.record(0).unwrap()).unwrap();
    assert_eq!(h.compression, 2);
    assert_eq!(h.encryption, 0);
    assert_eq!(h.header_length, 264);
    assert_eq!(h.version, 8);
    assert_eq!(h.encoding, 65001);
    assert_eq!(h.book_type, 2);
    assert_eq!(h.language_code, 12);
    assert_eq!(h.extra_data_flags, 0b11, "multibyte + TBS");
    assert_eq!(h.title, "L’Été des Ébène");
    assert!(h.text_records > 1);

    // EXTH
    let creators: Vec<String> = h
        .exth_values(100)
        .map(|v| String::from_utf8_lossy(v).into_owned())
        .collect();
    assert_eq!(creators, ["Émile Zola", "Jane Doe"]);
    assert_eq!(exth_string(&h, 101), "Éditions Test");
    assert_eq!(exth_string(&h, 103), "Un livre & une description.");
    assert_eq!(exth_string(&h, 104), "9782070360024");
    assert_eq!(h.exth_values(105).count(), 2);
    assert_eq!(exth_string(&h, 106), "2020-05-17");
    assert_eq!(exth_string(&h, 113), UUID);
    assert_eq!(exth_string(&h, 501), "EBOK");
    assert_eq!(exth_string(&h, 503), "L’Été des Ébène");
    assert_eq!(exth_string(&h, 524), "fr");
    assert_eq!(h.exth_u32(201), Some(0), "cover is the first resource");
    assert_eq!(h.exth_u32(202), Some(1), "thumbnail follows the cover");
    assert_eq!(exth_string(&h, 129), "kindle:embed:0001");
    assert_eq!(h.exth_u32(125), Some(4), "cover, thumbnail, 2 images");
    assert_eq!(h.exth_u32(205), Some(2));
    assert!(
        h.exth_u32(116).is_some(),
        "start reading offset from the guide"
    );

    // Text: decompression (trailing entries stripped) gives back exactly text_length bytes
    let text = read_text(&db, &h);
    assert_eq!(text.len(), h.text_length);
    let flows = read_fdst(&db, &h);
    assert!(
        flows.len() >= 3,
        "text + linked CSS + inline CSS: {flows:?}"
    );
    assert_eq!(flows.last().unwrap().1, text.len());
    let flow0 = &text[flows[0].0..flows[0].1];
    let css: String = flows[1..]
        .iter()
        .map(|&(s, e)| String::from_utf8_lossy(&text[s..e]).into_owned())
        .collect();
    assert!(css.contains("url(kindle:embed:"), "{css}");
    assert!(css.contains("text-indent: 1em"), "{css}");

    // Skeletons + fragments rebuild the two documents
    let parts = kf8_parts(&db, &h, flow0).unwrap();
    assert_eq!(parts.len(), 2);
    let p1 = String::from_utf8(parts[0].clone()).unwrap();
    let p2 = String::from_utf8(parts[1].clone()).unwrap();
    assert!(p1.starts_with(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\""
    ));
    assert!(p1.contains("Café crème\u{a0}: déjà vu, «\u{a0}guillemets\u{a0}»"));
    assert!(p1.contains("Paragraphe numéro 149"));
    assert!(p1.contains("href=\"kindle:flow:0001?mime=text/css\""));
    assert!(
        p1.contains("src=\"kindle:embed:0004?mime=image/png\""),
        "{}",
        &p1[..600]
    );
    assert!(p1.contains("aid=\""));
    assert!(p2.contains("Texte de la note étonnante."));
    assert!(p2.ends_with("</html>\n"));

    // Internal link → kindle:pos:fid:XXXX:off:YYYYYYYYYY pointing at the note paragraph
    let frags = read_index(&db, h.chunk_index).unwrap();
    assert!(frags.entries.len() >= 3, "ch1 is larger than one chunk");
    let rebuilt = [parts[0].clone(), parts[1].clone()].concat();
    let link =
        regex::Regex::new(r#"<a href="kindle:pos:fid:([0-9A-V]{4}):off:([0-9A-V]{10})"#).unwrap();
    let caps = link.captures(&p1).expect("rewritten internal link");
    let fid = usize::from_str_radix(&caps[1], 32).unwrap();
    let off = usize::from_str_radix(&caps[2], 32).unwrap();
    let insert_pos: usize = frags.entries[fid].key.parse().unwrap();
    let target = &rebuilt[insert_pos + off..];
    assert!(
        target.starts_with(b"<p id=\"note1\""),
        "{}",
        String::from_utf8_lossy(&target[..60.min(target.len())])
    );
    assert!(frags
        .entries
        .iter()
        .all(|e| e.tags.get(&6).is_some_and(|g| g[1] <= 8192 + 64)));
    let selectors: Vec<&String> = frags.cncx.values().collect();
    assert!(selectors.iter().any(|s| s.starts_with("P-//*[@aid='")));

    // NCX: nested ToC with labels in CNCX
    assert_ne!(h.ncx_index, NULL_INDEX);
    let ncx = read_index(&db, h.ncx_index).unwrap();
    let labels: Vec<String> = ncx
        .entries
        .iter()
        .map(|e| ncx.cncx[&e.tags[&3][0]].clone())
        .collect();
    assert_eq!(labels, ["Chapitre 1", "Chapitre 2", "Section 1.1 « été »"]);
    assert_eq!(ncx.entries[2].tags[&4], [1], "depth");
    assert_eq!(ncx.entries[2].tags[&21], [0], "parent");
    assert_eq!(ncx.entries[0].tags[&22], [2], "first child");
    let section_offset = ncx.entries[2].tags[&1][0] as usize;
    assert!(rebuilt[section_offset..].starts_with(b"<h2 id=\"s11\""));

    // Resources: cover JPEG, thumbnail JPEG, PNGs; then FDST, FLIS, FCIS, EOF
    let first = h.first_resource as usize;
    assert!(db.record(first).unwrap().starts_with(&[0xFF, 0xD8, 0xFF]));
    let thumb = image::load_from_memory(db.record(first + 1).unwrap()).unwrap();
    assert!(thumb.width() <= 180 && thumb.height() <= 240);
    assert!(db.record(first + 2).unwrap().starts_with(b"\x89PNG"));
    assert!(db
        .record(h.fdst_record as usize)
        .unwrap()
        .starts_with(b"FDST"));
    assert!(db.record(db.len() - 3).unwrap().starts_with(b"FLIS"));
    assert!(db.record(db.len() - 2).unwrap().starts_with(b"FCIS"));
    assert_eq!(db.record(db.len() - 1).unwrap(), b"\xe9\x8e\r\n");

    // Existing readers understand the file
    let meta = MobiFormatPlugin::new()
        .extract_metadata(&azw3, &HashMap::new())
        .unwrap();
    assert_eq!(meta.title.as_deref(), Some("L’Été des Ébène"));
    assert_eq!(meta.author.as_deref(), Some("Émile Zola"));
    assert!(meta
        .cover_data
        .is_some_and(|c| c.starts_with(&[0xFF, 0xD8])));

    let back = temp.path().join("back.epub");
    MobiToEpubConverterPlugin::new()
        .convert(&azw3, &back, &HashMap::new())
        .unwrap();
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&back).unwrap()).unwrap();
    let mut content = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("OEBPS/content.xhtml").unwrap(),
        &mut content,
    )
    .unwrap();
    assert!(content.contains("Paragraphe numéro 42"));
    assert!(content.contains("Texte de la note étonnante."));
    assert!(
        !content.contains("text-indent"),
        "CSS flows are not part of the text"
    );
}

#[test]
fn test_engine_selection() {
    let plugin = EpubToAzw3ConverterPlugin::new();
    assert!(plugin
        .descriptor()
        .config_schema
        .iter()
        .any(|f| f.key == "engine" && f.options == ["auto", "native", "calibre"]));

    let mut calibre = HashMap::new();
    calibre.insert("engine".to_string(), Value::String("calibre".to_string()));
    calibre.insert(
        "calibreConvertPath".to_string(),
        Value::String("/nonexistent/ebook-convert".to_string()),
    );
    let calibre_available = plugin.test_configuration(&calibre).success;

    // `auto` always works: Calibre if present, the native engine otherwise
    let auto = plugin.test_configuration(&HashMap::new());
    assert!(auto.success, "{}", auto.message);
    if !calibre_available {
        assert!(auto.message.contains("natif"), "{}", auto.message);
        let temp = TempDir::new().unwrap();
        let epub = temp.path().join("b.epub");
        build_epub(&epub);
        let err = plugin
            .convert(&epub, &temp.path().join("b.azw3"), &calibre)
            .unwrap_err();
        assert!(err.to_string().contains("Calibre"));
    }
}

#[test]
fn test_malformed_epub_still_converts() {
    let temp = TempDir::new().unwrap();
    let epub = temp.path().join("bad.epub");
    let mut zip = ZipWriter::new(std::fs::File::create(&epub).unwrap());
    let opts = SimpleFileOptions::default();
    for (name, data) in [
        ("mimetype", "application/epub+zip"),
        (
            "META-INF/container.xml",
            r#"<container><rootfiles><rootfile full-path="content.opf"/></rootfiles></container>"#,
        ),
        (
            "content.opf",
            r#"<package xmlns="http://www.idpf.org/2007/opf"><metadata/><manifest><item id="a" href="a.html" media-type="application/xhtml+xml"/><item id="m" href="missing.html" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/><itemref idref="m"/></spine></package>"#,
        ),
        (
            "a.html",
            "<html><body><p>Un<br>deux &copy; <b>gras<p>trois<img src='nope.jpg'></body>",
        ),
    ] {
        zip.start_file(name, opts).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap();

    let out = temp.path().join("bad.azw3");
    EpubToAzw3ConverterPlugin::new()
        .convert(&epub, &out, &native_config())
        .unwrap();
    let data = std::fs::read(&out).unwrap();
    let db = PalmDb::parse(&data).unwrap();
    let h = MobiHeader::parse(db.record(0).unwrap()).unwrap();
    assert_eq!(h.title, "bad", "falls back to the file name");
    assert_eq!(h.ncx_index, NULL_INDEX);
    let text = read_text(&db, &h);
    let flows = read_fdst(&db, &h);
    let parts = kf8_parts(&db, &h, &text[..flows[0].1]).unwrap();
    let html = String::from_utf8(parts.concat()).unwrap();
    assert!(html.contains("deux ©"), "{html}");
    assert!(html.contains("trois"), "{html}");
}
