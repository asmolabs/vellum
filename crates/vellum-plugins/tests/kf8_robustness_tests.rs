//! Robustness of the native EPUB → AZW3 (KF8) converter and of the MOBI/KF8 reader on malformed
//! or hostile input: every case must end in `Ok` or `Err`, never in a panic (nor a stack overflow,
//! which would abort the whole test binary).

#![allow(clippy::unwrap_used)]

use std::fmt::Write as _;
use std::io::{Cursor, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use tempfile::TempDir;
use vellum_plugins::converter::kf8::convert_epub_to_azw3;
use vellum_plugins::converter::kf8::reader::{
    kf8_parts, read_fdst, read_index, read_text, MobiHeader, PalmDb,
};
use vellum_plugins::converter::mobi_to_epub::extract_mobi_html;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

type Files = Vec<(String, Vec<u8>)>;

/// Deterministic xorshift64* generator (no external dependency, fixed seed).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

fn zip_files(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, data) in files {
        let opts = if name == "mimetype" {
            stored
        } else {
            SimpleFileOptions::default()
        };
        zip.start_file(name.as_str(), opts).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn image_bytes(img: image::DynamicImage, format: image::ImageFormat) -> Vec<u8> {
    let mut buf = Vec::new();
    img.write_to(&mut Cursor::new(&mut buf), format).unwrap();
    buf
}

fn jpeg(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([x as u8, y as u8, 128]));
    image_bytes(
        image::DynamicImage::ImageRgb8(img),
        image::ImageFormat::Jpeg,
    )
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([x as u8, y as u8, 9, 200]));
    image_bytes(
        image::DynamicImage::ImageRgba8(img),
        image::ImageFormat::Png,
    )
}

/// Small PNG whose IHDR claims `w`×`h` (CRC fixed, so decoders reach the dimension checks).
fn png_with_dims(w: u32, h: u32) -> Vec<u8> {
    let mut data = png(4, 4);
    data[16..20].copy_from_slice(&w.to_be_bytes());
    data[20..24].copy_from_slice(&h.to_be_bytes());
    let mut crc = flate2::Crc::new();
    crc.update(&data[12..29]);
    data[29..33].copy_from_slice(&crc.sum().to_be_bytes());
    data
}

const CONTAINER: &str = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

fn opf(manifest: &str, spine: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Robustesse</dc:title><dc:creator>Test</dc:creator><dc:language>fr</dc:language>
    <dc:identifier id="uid">urn:uuid:1b4e28ba-2fa1-11d2-883f-0016cb7d0d6e</dc:identifier>
    <meta name="cover" content="cover"/>
  </metadata>
  <manifest>{manifest}</manifest>
  <spine toc="ncx">{spine}</spine>
  <guide><reference type="text" title="Début" href="Text/ch1.xhtml#s1"/></guide>
</package>"#
    )
    .into_bytes()
}

fn xhtml(body: &str) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"><head><title>T</title><link rel=\"stylesheet\" href=\"../Styles/style.css\"/></head><body>{body}</body></html>"
    )
    .into_bytes()
}

/// A small but feature-complete EPUB (images, CSS with url/@import, NCX + nav, links, SVG, font).
fn sample_files() -> Files {
    let manifest = r#"
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="css" href="Styles/style.css" media-type="text/css"/>
    <item id="css2" href="Styles/base.css" media-type="text/css"/>
    <item id="cover" href="Images/cover.jpg" media-type="image/jpeg"/>
    <item id="pic" href="Images/pic.png" media-type="image/png"/>
    <item id="svg" href="Images/draw.svg" media-type="image/svg+xml"/>
    <item id="font" href="Fonts/f.ttf" media-type="font/ttf"/>
    <item id="ch1" href="Text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="Text/ch2.xhtml" media-type="application/xhtml+xml"/>"#;
    let spine = r#"<itemref idref="ch1"/><itemref idref="ch2"/>"#;
    let mut ch1 = String::from(
        "<h1 id=\"s1\">Chapitre&nbsp;1</h1><p><img src=\"../Images/pic.png\"/><img src=\"../Images/draw.svg\"/><a href=\"ch2.xhtml#n1\">note</a></p>",
    );
    for i in 0..60 {
        let _ = write!(
            ch1,
            "<p class=\"c{i}\">Paragraphe {i} &amp; « été » éèàù, une phrase assez longue pour remplir.</p>"
        );
    }
    ch1.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"><image xlink:href=\"../Images/pic.png\"/></svg>");
    vec![
        ("mimetype".into(), b"application/epub+zip".to_vec()),
        ("META-INF/container.xml".into(), CONTAINER.as_bytes().to_vec()),
        ("OEBPS/content.opf".into(), opf(manifest, spine)),
        (
            "OEBPS/toc.ncx".into(),
            br#"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><navMap>
<navPoint id="a"><navLabel><text>Un</text></navLabel><content src="Text/ch1.xhtml"/>
<navPoint id="b"><navLabel><text>Un.1</text></navLabel><content src="Text/ch1.xhtml#s1"/></navPoint></navPoint>
<navPoint id="c"><navLabel><text>Deux</text></navLabel><content src="Text/ch2.xhtml#n1"/></navPoint></navMap></ncx>"#
                .to_vec(),
        ),
        (
            "OEBPS/nav.xhtml".into(),
            br#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="toc"><ol><li><a href="Text/ch1.xhtml">Un</a><ol><li><a href="Text/ch2.xhtml">Deux</a></li></ol></li></ol></nav><nav epub:type="landmarks"><ol><li><a epub:type="bodymatter" href="Text/ch1.xhtml">Start</a></li></ol></nav></body></html>"#
                .to_vec(),
        ),
        (
            "OEBPS/Styles/style.css".into(),
            b"@import \"base.css\"; body { background: url('../Images/pic.png') } @font-face { src: url(../Fonts/f.ttf) }".to_vec(),
        ),
        ("OEBPS/Styles/base.css".into(), b"p { margin: 0 }".to_vec()),
        ("OEBPS/Images/cover.jpg".into(), jpeg(300, 450)),
        ("OEBPS/Images/pic.png".into(), png(16, 12)),
        (
            "OEBPS/Images/draw.svg".into(),
            br#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><image xlink:href="pic.png"/><rect width="1" height="1"/></svg>"#.to_vec(),
        ),
        ("OEBPS/Fonts/f.ttf".into(), [&[0u8, 1, 0, 0][..], &[7; 60]].concat()),
        ("OEBPS/Text/ch1.xhtml".into(), xhtml(&ch1)),
        (
            "OEBPS/Text/ch2.xhtml".into(),
            xhtml("<h2>Deux</h2><p id=\"n1\">Note <a href=\"ch1.xhtml#s1\">retour</a></p><style>p { color: red }</style>"),
        ),
    ]
}

fn with_file(mut files: Files, name: &str, data: Vec<u8>) -> Files {
    if let Some(slot) = files.iter_mut().find(|(n, _)| n == name) {
        slot.1 = data;
    } else {
        files.push((name.to_string(), data));
    }
    files
}

fn without_file(files: Files, name: &str) -> Files {
    files.into_iter().filter(|(n, _)| n != name).collect()
}

/// Runs the converter on raw EPUB bytes and fails the test on a panic.
fn convert_bytes(dir: &Path, label: &str, epub: &[u8]) -> Result<(), String> {
    let input = dir.join("in.epub");
    let output = dir.join("out.azw3");
    std::fs::write(&input, epub).unwrap();
    let _ = std::fs::remove_file(&output);
    let res = catch_unwind(AssertUnwindSafe(|| convert_epub_to_azw3(&input, &output)));
    match res {
        Ok(Ok(_)) => {
            // Whatever we wrote must itself be readable without panicking
            let data = std::fs::read(&output).unwrap();
            read_back(&data).map_err(|e| format!("{label}: lecture du résultat: {e}"))?;
            Ok(())
        }
        Ok(Err(_)) => Ok(()),
        Err(p) => Err(format!("{label}: panic: {}", panic_message(&p))),
    }
}

fn panic_message(p: &Box<dyn std::any::Any + Send>) -> String {
    p.downcast_ref::<String>()
        .cloned()
        .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string()))
        .unwrap_or_else(|| "?".to_string())
}

/// Parses a MOBI/KF8 file with every reader entry point, catching panics.
fn read_back(data: &[u8]) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(|| {
        let _ = extract_mobi_html(data);
        if let Some(db) = PalmDb::parse(data) {
            if let Some(h) = db.record(0).and_then(MobiHeader::parse) {
                let text = read_text(&db, &h);
                let _ = read_fdst(&db, &h);
                let _ = kf8_parts(&db, &h, &text);
                for idx in [h.ncx_index, h.chunk_index, h.skel_index, h.guide_index] {
                    let _ = read_index(&db, idx);
                }
            }
        }
    }))
    .map_err(|p| panic_message(&p))
}

fn malformed_cases() -> Vec<(String, Vec<u8>)> {
    let sample = sample_files();
    let valid = zip_files(&sample);
    let mut cases: Vec<(String, Vec<u8>)> = vec![
        ("fichier vide".into(), Vec::new()),
        (
            "octets aléatoires".into(),
            (0..4096u32).map(|i| (i * 7919 % 251) as u8).collect(),
        ),
        ("zip tronqué".into(), valid[..valid.len() / 2].to_vec()),
        ("zip tronqué fin".into(), valid[..valid.len() - 10].to_vec()),
        ("zip début seul".into(), valid[..64].to_vec()),
        ("zip vide".into(), zip_files(&[])),
    ];
    let mut add = |label: &str, files: Files| cases.push((label.to_string(), zip_files(&files)));

    add(
        "sans container.xml",
        without_file(sample.clone(), "META-INF/container.xml"),
    );
    add(
        "container.xml vide",
        with_file(sample.clone(), "META-INF/container.xml", Vec::new()),
    );
    add(
        "container.xml corrompu",
        with_file(
            sample.clone(),
            "META-INF/container.xml",
            b"<container><rootfiles><rootfile full-path=".to_vec(),
        ),
    );
    add(
        "container.xml sans rootfile",
        with_file(
            sample.clone(),
            "META-INF/container.xml",
            b"<container/>".to_vec(),
        ),
    );
    add("container.xml chemin absurde", with_file(sample.clone(), "META-INF/container.xml", br#"<container><rootfiles><rootfile full-path="../../../../etc/passwd"/></rootfiles></container>"#.to_vec()));
    add(
        "container.xml chemin vide",
        with_file(
            sample.clone(),
            "META-INF/container.xml",
            br#"<container><rootfiles><rootfile full-path=""/></rootfiles></container>"#.to_vec(),
        ),
    );
    add(
        "OPF absent",
        without_file(sample.clone(), "OEBPS/content.opf"),
    );
    add(
        "OPF vide",
        with_file(sample.clone(), "OEBPS/content.opf", Vec::new()),
    );
    add(
        "OPF corrompu",
        with_file(
            sample.clone(),
            "OEBPS/content.opf",
            b"<package><metadata><dc:title>x</metadata".to_vec(),
        ),
    );
    add(
        "OPF sans spine ni manifest",
        with_file(
            sample.clone(),
            "OEBPS/content.opf",
            br#"<package xmlns="http://www.idpf.org/2007/opf"/>"#.to_vec(),
        ),
    );
    add(
        "OPF binaire",
        with_file(
            sample.clone(),
            "OEBPS/content.opf",
            (0..=255u8).cycle().take(5000).collect(),
        ),
    );
    add(
        "spine vers fichiers absents",
        with_file(
            sample.clone(),
            "OEBPS/content.opf",
            opf(
                r#"<item id="a" href="Text/absent.xhtml" media-type="application/xhtml+xml"/><item id="b" href="" media-type="application/xhtml+xml"/><item id="c" href="http://x/y.html" media-type="text/html"/><item id="d" href="%zz%C3%" media-type="text/html"/><item id="cover" href="Images/none.jpg" media-type="image/jpeg"/>"#,
                r#"<itemref idref="a"/><itemref idref="b"/><itemref idref="c"/><itemref idref="d"/><itemref idref="zzz"/>"#,
            ),
        ),
    );
    add(
        "manifest dupliqué / couverture non image",
        with_file(
            sample.clone(),
            "OEBPS/content.opf",
            opf(
                r#"<item id="ch1" href="Text/ch1.xhtml" media-type="application/xhtml+xml"/><item id="ch1" href="Text/ch2.xhtml" media-type="application/xhtml+xml"/><item id="cover" href="Text/ch1.xhtml" media-type="image/jpeg" properties="cover-image nav"/>"#,
                r#"<itemref idref="ch1"/><itemref idref="ch1"/><itemref idref="cover"/>"#,
            ),
        ),
    );
    add(
        "XHTML vide",
        with_file(sample.clone(), "OEBPS/Text/ch1.xhtml", Vec::new()),
    );
    add(
        "XHTML non fermé",
        with_file(
            sample.clone(),
            "OEBPS/Text/ch1.xhtml",
            b"<html><body><p>a<b>b<i>c<div><table><tr><td>x".to_vec(),
        ),
    );
    add(
        "XHTML balises cassées",
        with_file(
            sample.clone(),
            "OEBPS/Text/ch1.xhtml",
            b"<html><body><p <<>> </p></a></b><img src=\"x\" <br <br/ <".to_vec(),
        ),
    );
    add(
        "XHTML se terminant par <",
        with_file(
            sample.clone(),
            "OEBPS/Text/ch1.xhtml",
            b"<body><p>x</p><".to_vec(),
        ),
    );
    add(
        "XHTML attribut non fermé",
        with_file(
            sample.clone(),
            "OEBPS/Text/ch1.xhtml",
            b"<body><p><img src=\"a.png alt='x>".to_vec(),
        ),
    );

    let deep_ok = format!(
        "{}fond{}",
        "<div>".repeat(100_000),
        "</div>".repeat(100_000)
    );
    add(
        "100k div imbriqués (bien formés)",
        with_file(sample.clone(), "OEBPS/Text/ch1.xhtml", xhtml(&deep_ok)),
    );
    let deep_bad = format!("<html><body>{}fond<p>", "<div><span>".repeat(50_000));
    add(
        "100k éléments imbriqués non fermés",
        with_file(
            sample.clone(),
            "OEBPS/Text/ch1.xhtml",
            deep_bad.into_bytes(),
        ),
    );
    let deep_inline = format!("<html><body>{}fond", "<b><i>".repeat(50_000));
    add(
        "100k inline non fermés",
        with_file(
            sample.clone(),
            "OEBPS/Text/ch1.xhtml",
            deep_inline.into_bytes(),
        ),
    );
    let deep_foreign = format!(
        "{}x{}",
        "<o:p xmlns:o=\"urn:o\">".repeat(50_000),
        "</o:p>".repeat(50_000)
    );
    add(
        "50k espaces de noms inconnus imbriqués",
        with_file(sample.clone(), "OEBPS/Text/ch1.xhtml", xhtml(&deep_foreign)),
    );
    let deep_switch = format!(
        "{}x{}",
        "<epub:switch><epub:default>".repeat(20_000),
        "</epub:default></epub:switch>".repeat(20_000)
    );
    add(
        "epub:switch imbriqués",
        with_file(sample.clone(), "OEBPS/Text/ch1.xhtml", xhtml(&deep_switch)),
    );
    let deep_svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\">{}{}</svg>",
        "<g>".repeat(50_000),
        "</g>".repeat(50_000)
    );
    add(
        "SVG profondément imbriqué",
        with_file(sample.clone(), "OEBPS/Text/ch1.xhtml", xhtml(&deep_svg)),
    );
    add(
        "fichier SVG imbriqué",
        with_file(
            sample.clone(),
            "OEBPS/Images/draw.svg",
            deep_svg.clone().into_bytes(),
        ),
    );
    add(
        "fichier SVG non SVG",
        with_file(sample.clone(), "OEBPS/Images/draw.svg", b"<html/>".to_vec()),
    );
    add(
        "fichier SVG corrompu",
        with_file(sample.clone(), "OEBPS/Images/draw.svg", b"<svg><g".to_vec()),
    );

    add(
        "entités bidon",
        with_file(sample.clone(), "OEBPS/Text/ch1.xhtml", xhtml(
            "<p>&#xFFFFFFFFFF; &#99999999999999999999; &#0; &#xD800; &#55296; &#x; &#; &; &&&; &nbsp &bogus; &aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa; &#x1F600; &amp &é; &#-1;</p><p title=\"&#0;&bogus;&\">x</p>",
        )),
    );
    let laughs = "<?xml version=\"1.0\"?><!DOCTYPE html [<!ENTITY a \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;\"><!ENTITY c \"&b;&b;&b;&b;&b;&b;&b;&b;\">]><html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p>";
    let laughs = format!("{laughs}{}</p></body></html>", "&c;".repeat(20_000));
    add(
        "entités récursives (billion laughs)",
        with_file(
            sample.clone(),
            "OEBPS/Text/ch1.xhtml",
            laughs.clone().into_bytes(),
        ),
    );
    add(
        "OPF billion laughs",
        with_file(sample.clone(), "OEBPS/content.opf", laughs.into_bytes()),
    );
    // Stays under roxmltree's own limits (depth 10, 255 references per top-level reference)
    let a = "a".repeat(4000);
    let sneaky = format!(
        "<?xml version=\"1.0\"?><!DOCTYPE html [<!ENTITY a \"{a}\"><!ENTITY b \"{}\">]><html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p>{}</p></body></html>",
        "&a;".repeat(250),
        "&b;".repeat(5000)
    );
    add(
        "entités en expansion (5 Go)",
        with_file(
            sample.clone(),
            "OEBPS/Text/ch1.xhtml",
            sneaky.clone().into_bytes(),
        ),
    );
    add(
        "NCX entités en expansion",
        with_file(
            sample.clone(),
            "OEBPS/toc.ncx",
            sneaky.replace("<html", "<ncx").into_bytes(),
        ),
    );
    add(
        "DOCTYPE non fermé",
        with_file(
            sample.clone(),
            "OEBPS/Text/ch1.xhtml",
            b"<!DOCTYPE html [ <!ENTITY a \"]>\" <html><body>x".to_vec(),
        ),
    );

    add("CSS cassé", with_file(sample.clone(), "OEBPS/Styles/style.css", b"body { background: url( ; @import \"; url('') url(\"\") url(%) url(http://x) url(data:image/png;base64,AAA) @import url(base.css".to_vec()));
    add(
        "CSS @import circulaire",
        with_file(
            with_file(
                sample.clone(),
                "OEBPS/Styles/style.css",
                b"@import \"base.css\"; @import \"style.css\";".to_vec(),
            ),
            "OEBPS/Styles/base.css",
            b"@import 'style.css'; @import url(base.css);".to_vec(),
        ),
    );
    let mut chain = sample.clone();
    for i in 0..3000 {
        chain.push((
            format!("OEBPS/Styles/c{i}.css"),
            format!("@import \"c{}.css\"; p {{ margin: {i}px }}", i + 1).into_bytes(),
        ));
    }
    let chain = with_file(
        chain,
        "OEBPS/Styles/style.css",
        b"@import \"c0.css\";".to_vec(),
    );
    add("chaîne de 3000 @import", chain);
    add(
        "CSS non UTF-8",
        with_file(
            sample.clone(),
            "OEBPS/Styles/style.css",
            b"p { content: \"\xff\xfe\x80\" } url(\xe9.png)".to_vec(),
        ),
    );

    let huge_png = png_with_dims(100_000, 100_000);
    add(
        "PNG aux dimensions gigantesques",
        with_file(sample.clone(), "OEBPS/Images/pic.png", huge_png.clone()),
    );
    add(
        "couverture aux dimensions gigantesques",
        with_file(sample.clone(), "OEBPS/Images/cover.jpg", huge_png),
    );
    let mut huge_jpeg = jpeg(8, 8);
    if let Some(sof) = huge_jpeg.windows(2).position(|w| w == [0xFF, 0xC0]) {
        huge_jpeg[sof + 5..sof + 9].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
    }
    add(
        "JPEG 65535×65535",
        with_file(sample.clone(), "OEBPS/Images/cover.jpg", huge_jpeg),
    );
    let zero_png = png_with_dims(0, 7);
    add(
        "PNG de dimension nulle",
        with_file(sample.clone(), "OEBPS/Images/pic.png", zero_png),
    );
    add(
        "JPEG tronqué",
        with_file(
            sample.clone(),
            "OEBPS/Images/cover.jpg",
            jpeg(64, 64)[..40].to_vec(),
        ),
    );
    add(
        "JPEG en-tête seul",
        with_file(
            sample.clone(),
            "OEBPS/Images/cover.jpg",
            vec![0xFF, 0xD8, 0xFF],
        ),
    );
    add(
        "JPEG segments bidon",
        with_file(
            sample.clone(),
            "OEBPS/Images/cover.jpg",
            [
                &[0xFF, 0xD8, 0xFF, 0xE0, 0xFF, 0xFF][..],
                b"JFIF\0",
                &[0xFF; 40],
                &[0xFF, 0xE1, 0, 0, 0xFF, 0x01, 0xFF, 0xD0, 0xFF],
            ]
            .concat(),
        ),
    );
    add(
        "PNG tronqué",
        with_file(
            sample.clone(),
            "OEBPS/Images/pic.png",
            png(64, 64)[..50].to_vec(),
        ),
    );
    add(
        "GIF tronqué",
        with_file(sample.clone(), "OEBPS/Images/pic.png", b"GIF89a".to_vec()),
    );
    add(
        "image vide",
        with_file(sample.clone(), "OEBPS/Images/pic.png", Vec::new()),
    );
    add(
        "police tronquée",
        with_file(sample.clone(), "OEBPS/Fonts/f.ttf", b"OTTO".to_vec()),
    );

    let mut all_empty = sample.clone();
    for (name, data) in &mut all_empty {
        if name != "mimetype" && name != "META-INF/container.xml" {
            data.clear();
        }
    }
    add("toutes les entrées vides", all_empty);
    add(
        "XHTML Latin-1",
        with_file(
            sample.clone(),
            "OEBPS/Text/ch1.xhtml",
            b"<html><body><p>caf\xe9 \x80\x81\x8d\x9d\xff</p></body></html>".to_vec(),
        ),
    );
    add(
        "XHTML UTF-16 longueur impaire",
        with_file(
            sample.clone(),
            "OEBPS/Text/ch1.xhtml",
            b"\xff\xfe<\0h\0t\0m\0l\0>\0\x00\xd8x".to_vec(),
        ),
    );
    add(
        "XHTML UTF-16 BE seul BOM",
        with_file(sample.clone(), "OEBPS/Text/ch1.xhtml", b"\xfe\xff".to_vec()),
    );
    add("XHTML UTF-8 invalide", with_file(sample.clone(), "OEBPS/Text/ch1.xhtml", b"<?xml version=\"1.0\"?><html><body><p>\xc3\x28 \xe2\x82 \xf0\x9f\x92</p></body></html>".to_vec()));
    add(
        "XHTML caractères de contrôle",
        with_file(
            sample.clone(),
            "OEBPS/Text/ch1.xhtml",
            xhtml("<p>\u{1}\u{2}\u{1b}\u{7f}\u{fffe}x</p>"),
        ),
    );
    add("OPF Latin-1", with_file(sample.clone(), "OEBPS/content.opf", b"<package xmlns=\"http://www.idpf.org/2007/opf\"><metadata><title>\xe9\xff</title></metadata><manifest><item id=\"a\" href=\"Text/ch1.xhtml\" media-type=\"text/html\"/></manifest><spine><itemref idref=\"a\"/></spine></package>".to_vec()));

    let long_text = "é&<>".repeat(40_000);
    add(
        "texte géant sans balise",
        with_file(sample.clone(), "OEBPS/Text/ch1.xhtml", xhtml(&long_text)),
    );
    let long_attr = format!(
        "<p class=\"{}\" id=\"{}\">x</p>",
        "a".repeat(100_000),
        "&amp;".repeat(10_000)
    );
    add(
        "attributs géants",
        with_file(sample.clone(), "OEBPS/Text/ch1.xhtml", xhtml(&long_attr)),
    );
    let many_ids: String = (0..20_000)
        .map(|i| format!("<span id=\"x{}\">a</span>", i % 50))
        .collect();
    add(
        "ids dupliqués en masse",
        with_file(sample.clone(), "OEBPS/Text/ch1.xhtml", xhtml(&many_ids)),
    );
    let tables = format!(
        "<table id=\"t\">{}</table>",
        "<tr><td id=\"c\"><table><tr><td>x</td></tr></table></td></tr>".repeat(2000)
    );
    add(
        "tableaux imbriqués",
        with_file(sample.clone(), "OEBPS/Text/ch1.xhtml", xhtml(&tables)),
    );
    let links: String = (0..5000).map(|i| format!("<a href=\"ch2.xhtml#n{i}\" name=\"k{i}\">l</a><a href=\"%{i}\">m</a><a href=\"#\">n</a>")).collect();
    add(
        "liens en masse",
        with_file(sample.clone(), "OEBPS/Text/ch1.xhtml", xhtml(&links)),
    );

    // Table of contents
    let deep_ncx = format!(
        "<ncx><navMap>{}{}</navMap></ncx>",
        "<navPoint><navLabel><text>x</text></navLabel><content src=\"Text/ch1.xhtml#s1\"/>"
            .repeat(5000),
        "</navPoint>".repeat(5000)
    );
    add(
        "NCX imbriqué 5000 niveaux",
        with_file(sample.clone(), "OEBPS/toc.ncx", deep_ncx.into_bytes()),
    );
    let wide_ncx: String = (0..20_000)
        .map(|i| format!("<navPoint><navLabel><text>{i}</text></navLabel><content src=\"Text/ch{}.xhtml#x{i}\"/></navPoint>", 1 + i % 2))
        .collect();
    add(
        "NCX de 20000 entrées",
        with_file(
            sample.clone(),
            "OEBPS/toc.ncx",
            format!("<ncx><navMap>{wide_ncx}</navMap></ncx>").into_bytes(),
        ),
    );
    add(
        "NCX corrompu",
        with_file(
            sample.clone(),
            "OEBPS/toc.ncx",
            b"<ncx><navMap><navPoint>".to_vec(),
        ),
    );
    let deep_nav = format!(
        "<html><body><nav>{}{}</nav></body></html>",
        "<ol><li><a href=\"Text/ch1.xhtml\">x</a>".repeat(5000),
        "</li></ol>".repeat(5000)
    );
    add(
        "nav imbriqué 5000 niveaux",
        with_file(
            without_file(sample.clone(), "OEBPS/toc.ncx"),
            "OEBPS/nav.xhtml",
            deep_nav.into_bytes(),
        ),
    );
    add(
        "encryption.xml corrompu",
        with_file(
            sample.clone(),
            "META-INF/encryption.xml",
            b"<encryption><CipherReference URI=\"".to_vec(),
        ),
    );
    add("encryption.xml police", with_file(sample.clone(), "META-INF/encryption.xml", b"<encryption><CipherReference URI=\"OEBPS/Fonts/f.ttf\"/><CipherReference URI=\"::\"/></encryption>".to_vec()));
    let guide_kind = format!(
        "<reference type=\"{}\" title=\"{}\" href=\"Text/ch1.xhtml\"/>",
        "k".repeat(1000),
        "t".repeat(5000)
    );
    let opf_long_guide = String::from_utf8(opf(
        r#"<item id="ch1" href="Text/ch1.xhtml" media-type="application/xhtml+xml"/>"#,
        r#"<itemref idref="ch1"/>"#,
    ))
    .unwrap()
    .replace("<guide>", &format!("<guide>{guide_kind}"));
    add(
        "guide aux clés géantes",
        with_file(
            sample.clone(),
            "OEBPS/content.opf",
            opf_long_guide.into_bytes(),
        ),
    );
    cases
}

#[test]
fn test_malformed_epubs_never_panic() {
    let temp = TempDir::new().unwrap();
    let failures: Vec<String> = malformed_cases()
        .into_iter()
        .filter_map(|(label, epub)| convert_bytes(temp.path(), &label, &epub).err())
        .collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn test_valid_sample_converts() {
    let temp = TempDir::new().unwrap();
    let input = temp.path().join("in.epub");
    let output = temp.path().join("out.azw3");
    std::fs::write(&input, zip_files(&sample_files())).unwrap();
    let summary = convert_epub_to_azw3(&input, &output).unwrap();
    assert!(summary.toc_entries >= 3);
    assert!(summary.resources >= 3);
}

/// Mutates a byte buffer: bit flips, overwritten runs, truncation or inserted markup.
fn mutate(rng: &mut Rng, data: &mut Vec<u8>) {
    const SNIPPETS: &[&[u8]] = &[
        b"<",
        b">",
        b"&",
        b"\"",
        b"<div>",
        b"</p>",
        b"&#x0;",
        b"&nbsp",
        b"]]>",
        b"<!--",
        b"\xff",
        b"\xc3",
        b"url(",
        b"@import '",
        b"%",
        b"#",
        b"../",
        b"<!DOCTYPE x [",
    ];
    match rng.below(5) {
        0 => {
            for _ in 0..=rng.below(8) {
                if !data.is_empty() {
                    let i = rng.below(data.len());
                    data[i] ^= 1 << rng.below(8);
                }
            }
        }
        1 => {
            let i = rng.below(data.len() + 1);
            let n = rng.below(16).min(data.len() - i);
            let byte = rng.next() as u8;
            data[i..i + n].fill(byte);
        }
        2 => {
            let len = rng.below(data.len() + 1);
            data.truncate(len);
        }
        3 => {
            let i = rng.below(data.len() + 1);
            let s = SNIPPETS[rng.below(SNIPPETS.len())];
            data.splice(i..i, s.iter().copied());
        }
        _ => {
            if !data.is_empty() {
                let a = rng.below(data.len());
                let b = rng.below(data.len());
                let (lo, hi) = (a.min(b), a.max(b));
                data.drain(lo..hi);
            }
        }
    }
}

#[test]
fn test_mutated_epubs_never_panic() {
    let temp = TempDir::new().unwrap();
    let sample = sample_files();
    let valid_zip = zip_files(&sample);
    let mut rng = Rng(0x5EED_CAFE_F00D_BEEF);
    let mut failures = Vec::new();

    // Content-level mutations (re-zipped, so the parsers actually see the damaged files)
    for i in 0..240 {
        let mut files = sample.clone();
        for _ in 0..=rng.below(3) {
            let k = rng.below(files.len());
            mutate(&mut rng, &mut files[k].1);
        }
        if let Err(e) = convert_bytes(
            temp.path(),
            &format!("mutation contenu #{i}"),
            &zip_files(&files),
        ) {
            failures.push(e);
        }
    }
    // Container-level mutations (raw zip bytes)
    for i in 0..120 {
        let mut data = valid_zip.clone();
        mutate(&mut rng, &mut data);
        if let Err(e) = convert_bytes(temp.path(), &format!("mutation zip #{i}"), &data) {
            failures.push(e);
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn test_mutated_azw3_reader_never_panics() {
    let temp = TempDir::new().unwrap();
    let input = temp.path().join("in.epub");
    let output = temp.path().join("out.azw3");
    std::fs::write(&input, zip_files(&sample_files())).unwrap();
    convert_epub_to_azw3(&input, &output).unwrap();
    let valid = std::fs::read(&output).unwrap();
    read_back(&valid).unwrap();

    let mut rng = Rng(0xA23B_00C0_FFEE);
    let mut failures = Vec::new();
    for i in 0..300 {
        let mut data = valid.clone();
        for _ in 0..=rng.below(4) {
            mutate(&mut rng, &mut data);
        }
        // Also target the headers, where offsets and counts live
        if rng.below(2) == 0 && data.len() > 600 {
            for _ in 0..4 {
                let p = rng.below(600);
                data[p] = rng.next() as u8;
            }
        }
        if let Err(e) = read_back(&data) {
            failures.push(format!("azw3 #{i}: {e}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
