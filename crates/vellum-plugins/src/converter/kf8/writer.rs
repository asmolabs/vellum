//! KF8 container: `PalmDB` header, record 0 (`PalmDOC` + MOBI 8 header + EXTH), compressed text
//! records with trailing entries, indices, resources, FDST, FLIS, FCIS and EOF records.

use super::epub::Metadata;
use super::index::{self, chunk_index, guide_index, ncx_index};
use super::markup::Kf8Content;
use super::palmdoc::compress_palmdoc;
use super::tbs::compute_tbs;
use super::utils::{encode_trailing_data, push_u16, push_u32, to_ref, NULL_INDEX, RECORD_SIZE};
use unicode_normalization::UnicodeNormalization;
use vellum_domain::{VellumError, VellumResult};

const FLIS: &[u8] = b"FLIS\0\0\0\x08\0\x41\0\0\0\0\0\0\xff\xff\xff\xff\0\x01\0\x03\0\0\0\x03\0\0\0\x01\xff\xff\xff\xff";
const EOF_RECORD: &[u8] = b"\xe9\x8e\r\n";
/// Revision string written by kindlegen 2.9 (EXTH 535).
const KINDLEGEN_REVISION: &[u8] = b"0730-890adc2";

#[derive(Debug, Clone, Default)]
pub struct BookInfo {
    pub metadata: Metadata,
    pub page_progression_direction: Option<String>,
    /// CDE content key (EXTH 113), a UUID.
    pub asin: String,
}

#[derive(Debug, Clone, Default)]
pub struct WriteSummary {
    pub text_length: usize,
    pub text_records: usize,
    pub resources: usize,
    pub toc_entries: usize,
    pub chunks: usize,
}

fn fcis(text_length: usize) -> Vec<u8> {
    let mut r = b"FCIS\x00\x00\x00\x14\x00\x00\x00\x10\x00\x00\x00\x02\x00\x00\x00\x00".to_vec();
    push_u32(&mut r, text_length as u32);
    r.extend_from_slice(b"\x00\x00\x00\x00\x00\x00\x00\x28\x00\x00\x00\x00\x00\x00\x00");
    r.extend_from_slice(b"\x28\x00\x00\x00\x08\x00\x01\x00\x01\x00\x00\x00\x00");
    r
}

/// One text record (≤ 4096 bytes of text) plus the bytes completing a UTF-8 character cut at
/// the record boundary (the "multibyte" trailing entry).
fn text_record(text: &[u8], start: usize) -> (&[u8], &[u8]) {
    let end = (start + RECORD_SIZE).min(text.len());
    let data = &text[start..end];
    if end == text.len() {
        return (data, &[]);
    }
    // Start of the last character of the record
    let mut k = end - 1;
    while k > start && (text[k] & 0xC0) == 0x80 {
        k -= 1;
    }
    let lead = text[k];
    let char_len = match lead {
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => 1,
    };
    let char_end = (k + char_len).min(text.len());
    if char_end > end {
        (data, &text[end..char_end])
    } else {
        (data, &[])
    }
}

/// MOBI language code (Windows LCID main language; neutral sub-language).
pub fn mobi_language_code(lang: &str) -> u32 {
    const CODES: &[(&str, u32)] = &[
        ("af", 54),
        ("ar", 1),
        ("as", 77),
        ("az", 44),
        ("be", 35),
        ("bg", 2),
        ("bn", 69),
        ("ca", 3),
        ("cs", 5),
        ("da", 6),
        ("de", 7),
        ("el", 8),
        ("en", 9),
        ("es", 10),
        ("et", 37),
        ("eu", 45),
        ("fa", 41),
        ("fi", 11),
        ("fo", 56),
        ("fr", 12),
        ("gu", 71),
        ("he", 13),
        ("hi", 57),
        ("hr", 26),
        ("hu", 14),
        ("hy", 43),
        ("id", 33),
        ("is", 15),
        ("it", 16),
        ("ja", 17),
        ("ka", 55),
        ("kk", 63),
        ("kn", 75),
        ("ko", 18),
        ("lt", 39),
        ("lv", 38),
        ("mk", 47),
        ("ml", 76),
        ("mr", 78),
        ("ms", 62),
        ("mt", 58),
        ("ne", 97),
        ("nl", 19),
        ("no", 20),
        ("nb", 20),
        ("nn", 20),
        ("or", 72),
        ("pa", 70),
        ("pl", 21),
        ("pt", 22),
        ("rm", 23),
        ("ro", 24),
        ("ru", 25),
        ("sa", 79),
        ("se", 59),
        ("sk", 27),
        ("sl", 36),
        ("sq", 28),
        ("sr", 26),
        ("st", 48),
        ("sv", 29),
        ("sw", 65),
        ("ta", 73),
        ("te", 74),
        ("th", 30),
        ("tn", 50),
        ("tr", 31),
        ("ts", 49),
        ("tt", 68),
        ("uk", 34),
        ("ur", 32),
        ("uz", 67),
        ("vi", 42),
        ("xh", 52),
        ("zh", 4),
        ("zu", 53),
    ];
    let iso = iso639_1(lang);
    CODES.iter().find(|(c, _)| *c == iso).map_or(0, |(_, v)| *v)
}

/// ISO 639-1 code from a BCP 47 / ISO 639-2 language tag (`fr-FR`, `fra`, `fre` → `fr`).
pub fn iso639_1(lang: &str) -> String {
    const THREE: &[(&str, &str)] = &[
        ("fra", "fr"),
        ("fre", "fr"),
        ("eng", "en"),
        ("deu", "de"),
        ("ger", "de"),
        ("spa", "es"),
        ("ita", "it"),
        ("nld", "nl"),
        ("dut", "nl"),
        ("por", "pt"),
        ("rus", "ru"),
        ("jpn", "ja"),
        ("zho", "zh"),
        ("chi", "zh"),
        ("pol", "pl"),
        ("swe", "sv"),
        ("dan", "da"),
        ("nor", "no"),
        ("fin", "fi"),
        ("ces", "cs"),
        ("cze", "cs"),
        ("ell", "el"),
        ("gre", "el"),
        ("tur", "tr"),
        ("ara", "ar"),
        ("heb", "he"),
        ("hun", "hu"),
        ("ron", "ro"),
        ("rum", "ro"),
        ("cat", "ca"),
        ("ukr", "uk"),
        ("kor", "ko"),
        ("bul", "bg"),
        ("hrv", "hr"),
        ("srp", "sr"),
        ("slk", "sk"),
        ("slo", "sk"),
        ("slv", "sl"),
        ("eus", "eu"),
        ("baq", "eu"),
        ("glg", "gl"),
        ("vie", "vi"),
    ];
    let primary = lang
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    THREE
        .iter()
        .find(|(t, _)| *t == primary)
        .map_or(primary.clone(), |(_, two)| (*two).to_string())
}

/// ASCII-only, underscore-separated name for the 32-byte `PalmDB` header.
fn palmdb_name(title: &str) -> [u8; 32] {
    let ascii: String = title
        .nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.,;!()[]'".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut name = [0u8; 32];
    for (i, b) in ascii.bytes().take(31).enumerate() {
        name[i] = b;
    }
    if name[0] == 0 {
        name[..7].copy_from_slice(b"Unknown");
    }
    name
}

fn utf8_text(s: &str) -> Vec<u8> {
    let t = s.trim();
    if t.is_empty() {
        b"Unknown".to_vec()
    } else {
        t.nfc().collect::<String>().into_bytes()
    }
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

struct Exth(Vec<(u32, Vec<u8>)>);

impl Exth {
    fn add(&mut self, code: u32, data: impl Into<Vec<u8>>) {
        self.0.push((code, data.into()));
    }
    fn add_u32(&mut self, code: u32, v: u32) {
        self.0.push((code, v.to_be_bytes().to_vec()));
    }
    fn serialize(&self) -> Vec<u8> {
        let mut body = Vec::new();
        for (code, data) in &self.0 {
            push_u32(&mut body, *code);
            push_u32(&mut body, u32::try_from(data.len() + 8).unwrap_or(u32::MAX));
            body.extend_from_slice(data);
        }
        let mut out = b"EXTH".to_vec();
        push_u32(&mut out, u32::try_from(body.len() + 12).unwrap_or(u32::MAX));
        push_u32(&mut out, self.0.len() as u32);
        let pad = 4 - body.len() % 4; // always at least one byte
        out.extend(body);
        out.resize(out.len() + pad, 0);
        out
    }
}

struct Layout {
    text_length: usize,
    last_text_record: usize,
    first_non_text: usize,
    chunk_index: u32,
    skel_index: u32,
    guide_index: u32,
    ncx_index: u32,
    first_resource: u32,
    num_resources: usize,
    fdst_record: usize,
    fdst_count: usize,
    flis_record: usize,
    fcis_record: usize,
    extra_data_flags: u32,
}

fn build_exth(info: &BookInfo, content: &Kf8Content, layout: &Layout) -> Vec<u8> {
    let md = &info.metadata;
    let mut e = Exth(Vec::new());
    for c in &md.creators {
        e.add(100, utf8_text(&collapse(c)));
    }
    if let Some(p) = &md.publisher {
        e.add(101, utf8_text(&collapse(p)));
    }
    if let Some(d) = &md.description {
        e.add(103, utf8_text(d));
    }
    if let Some(isbn) = &md.isbn {
        e.add(104, utf8_text(&collapse(isbn)));
    }
    for s in &md.subjects {
        e.add(105, utf8_text(&collapse(s)));
    }
    if let Some(r) = &md.rights {
        e.add(109, utf8_text(&collapse(r)));
    }
    e.add(503, utf8_text(&collapse(&md.title)));
    if let Some(l) = &md.language {
        e.add(524, utf8_text(&iso639_1(l)));
    }
    e.add(113, info.asin.as_bytes());
    e.add(112, format!("vellum:{}", info.asin));
    e.add(501, b"EBOK".to_vec());
    let date = md.date.clone().unwrap_or_else(|| {
        chrono::Utc::now()
            .format("%Y-%m-%dT%H:%M:%S+00:00")
            .to_string()
    });
    e.add(106, date.into_bytes());
    // Pretend to be kindlegen 2.9 (what Kindle firmwares expect from KF8 producers)
    e.add_u32(204, 201);
    e.add_u32(205, 2);
    e.add_u32(206, 9);
    e.add_u32(207, 0);
    e.add(535, KINDLEGEN_REVISION);
    if let Some(c) = content.cover_offset {
        e.add_u32(201, c as u32);
        e.add_u32(203, 0);
    }
    if let Some(t) = content.thumbnail_offset {
        e.add_u32(202, t as u32);
        e.add(129, format!("kindle:embed:{}", to_ref(t)));
    }
    if let Some(s) = content.start_offset {
        e.add_u32(116, s as u32);
    }
    e.add_u32(125, layout.num_resources as u32);
    if !content.resources.is_empty() {
        e.add_u32(131, 0);
    }
    let ppd = info.page_progression_direction.as_deref();
    if ppd == Some("rtl") {
        e.add(525, b"horizontal-rl".to_vec());
    }
    if let Some(p) = ppd.filter(|p| matches!(*p, "rtl" | "ltr" | "default")) {
        e.add(527, p.as_bytes());
    }
    e.add(528, b"true".to_vec());
    e.serialize()
}

fn record0(info: &BookInfo, content: &Kf8Content, layout: &Layout) -> Vec<u8> {
    let full_title = utf8_text(&collapse(&info.metadata.title));
    let exth = build_exth(info, content, layout);
    let mut r = Vec::with_capacity(400 + exth.len() + full_title.len() + 8192);
    // PalmDOC header
    push_u16(&mut r, 2); // PalmDOC compression
    push_u16(&mut r, 0);
    push_u32(&mut r, layout.text_length as u32);
    push_u16(&mut r, layout.last_text_record as u16);
    push_u16(&mut r, RECORD_SIZE as u16);
    push_u16(&mut r, 0); // no encryption
    push_u16(&mut r, 0);
    // MOBI header (264 bytes from "MOBI")
    r.extend_from_slice(b"MOBI");
    push_u32(&mut r, 264);
    push_u32(&mut r, 2); // book
    push_u32(&mut r, 65001); // UTF-8
    push_u32(&mut r, rand_u32());
    push_u32(&mut r, 8); // file version
    push_u32(&mut r, NULL_INDEX); // meta orth
    push_u32(&mut r, NULL_INDEX); // meta infl
    for _ in 0..8 {
        push_u32(&mut r, NULL_INDEX); // extra indices
    }
    push_u32(&mut r, layout.first_non_text as u32);
    let title_offset_pos = r.len();
    push_u32(&mut r, 0); // title offset (patched below)
    push_u32(&mut r, full_title.len() as u32);
    push_u32(
        &mut r,
        mobi_language_code(info.metadata.language.as_deref().unwrap_or("")),
    );
    push_u32(&mut r, 0); // input language
    push_u32(&mut r, 0); // output language
    push_u32(&mut r, 8); // min version
    push_u32(&mut r, layout.first_resource);
    r.extend_from_slice(&[0; 16]); // HUFF/CDIC
    let mut exth_flags = 0b101_0000;
    if content.has_fonts {
        exth_flags |= 0b1_0000_0000_0000;
    }
    push_u32(&mut r, exth_flags);
    r.extend_from_slice(&[0; 32]);
    push_u32(&mut r, NULL_INDEX); // unknown index
    push_u32(&mut r, NULL_INDEX); // DRM offset
    push_u32(&mut r, 0); // DRM count
    push_u32(&mut r, 0); // DRM size
    push_u32(&mut r, 0); // DRM flags
    r.extend_from_slice(&[0; 8]);
    push_u32(&mut r, layout.fdst_record as u32);
    push_u32(&mut r, layout.fdst_count as u32);
    push_u32(&mut r, layout.fcis_record as u32);
    push_u32(&mut r, 1);
    push_u32(&mut r, layout.flis_record as u32);
    push_u32(&mut r, 1);
    r.extend_from_slice(&[0; 8]);
    push_u32(&mut r, NULL_INDEX); // SRCS
    push_u32(&mut r, 0);
    r.extend_from_slice(&[0xFF; 8]);
    push_u32(&mut r, layout.extra_data_flags);
    push_u32(&mut r, layout.ncx_index);
    push_u32(&mut r, layout.chunk_index);
    push_u32(&mut r, layout.skel_index);
    push_u32(&mut r, NULL_INDEX); // DATP
    push_u32(&mut r, layout.guide_index);
    r.extend_from_slice(&[0xFF; 4]);
    r.extend_from_slice(&[0; 4]);
    r.extend_from_slice(&[0xFF; 4]);
    r.extend_from_slice(&[0; 4]);
    debug_assert_eq!(r.len(), 16 + 264);
    r.extend(exth);
    let title_offset = r.len() as u32;
    r[title_offset_pos..title_offset_pos + 4].copy_from_slice(&title_offset.to_be_bytes());
    r.extend(full_title);
    // Room for Amazon's services to add data
    r.resize(r.len() + 8192, 0);
    r
}

fn rand_u32() -> u32 {
    let u = uuid::Uuid::new_v4();
    let b = u.as_bytes();
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// Serializes the whole AZW3 file. Fails when the book exceeds what the format can address
/// (`PalmDB` record count on 16 bits, offsets and text length on 32 bits).
pub fn assemble(info: &BookInfo, content: &Kf8Content) -> VellumResult<(Vec<u8>, WriteSummary)> {
    let text: Vec<u8> = content.flows.concat();
    let text_length = text.len();
    let too_big = || {
        VellumError::InvalidArgument(
            "Livre trop volumineux pour le format AZW3 (limites du conteneur PalmDB dépassées)"
                .to_string(),
        )
    };
    if u32::try_from(text_length).is_err() {
        return Err(too_big());
    }

    // Text records
    let mut records: Vec<Vec<u8>> = vec![Vec::new()];
    let mut uncompressed_lengths = Vec::new();
    let mut records_size = 0;
    let mut pos = 0;
    while pos < text_length {
        let (data, overlap) = text_record(&text, pos);
        uncompressed_lengths.push(data.len());
        let mut rec = compress_palmdoc(data);
        rec.extend_from_slice(overlap);
        rec.push(overlap.len() as u8);
        records_size += rec.len();
        records.push(rec);
        pos += data.len();
    }
    let last_text_record = records.len() - 1;
    let mut first_non_text = records.len();

    // Trailing byte sequences (only when there is an NCX, like kindlegen)
    let mut extra_data_flags = 0b1;
    if !content.ncx.is_empty() {
        let tbs = compute_tbs(&content.ncx, &uncompressed_lengths);
        for (i, t) in tbs.iter().enumerate() {
            records[i + 1].extend(encode_trailing_data(t));
        }
        extra_data_flags |= 0b10;
    }
    if records_size % 4 != 0 {
        records.push(vec![0; records_size % 4]);
        first_non_text += 1;
    }

    // Indices
    let chunk_index = records.len() as u32;
    records.extend(chunk_index_records(content));
    let skel_index = records.len() as u32;
    records.extend(index::skel_index(&content.skel_table));
    let mut guide_idx = NULL_INDEX;
    if !content.guide.is_empty() {
        guide_idx = records.len() as u32;
        records.extend(guide_index(&content.guide));
    }
    let mut ncx_idx = NULL_INDEX;
    if !content.ncx.is_empty() {
        ncx_idx = records.len() as u32;
        records.extend(ncx_index(&content.ncx));
    }

    // Resources
    let mut first_resource = NULL_INDEX;
    if !content.resources.is_empty() {
        first_resource = records.len() as u32;
        records.extend(content.resources.iter().cloned());
    }

    // FDST
    let fdst_record = records.len();
    let mut fdst = b"FDST".to_vec();
    push_u32(&mut fdst, 12);
    push_u32(&mut fdst, content.flows.len() as u32);
    let mut start = 0usize;
    for f in &content.flows {
        push_u32(&mut fdst, start as u32);
        start += f.len();
        push_u32(&mut fdst, start as u32);
    }
    records.push(fdst);
    let flis_record = records.len();
    records.push(FLIS.to_vec());
    let fcis_record = records.len();
    records.push(fcis(text_length));
    records.push(EOF_RECORD.to_vec());

    let layout = Layout {
        text_length,
        last_text_record,
        first_non_text,
        chunk_index,
        skel_index,
        guide_index: guide_idx,
        ncx_index: ncx_idx,
        first_resource,
        num_resources: content.resources.len(),
        fdst_record,
        fdst_count: content.flows.len(),
        flis_record,
        fcis_record,
        extra_data_flags,
    };
    records[0] = record0(info, content, &layout);

    // PalmDB header
    let n = records.len();
    let total_size = records.iter().map(Vec::len).sum::<usize>() + 80 + n * 8;
    if n > usize::from(u16::MAX) || u32::try_from(total_size).is_err() {
        return Err(too_big());
    }
    let mut out = Vec::with_capacity(total_size);
    out.extend_from_slice(&palmdb_name(&info.metadata.title));
    let now = chrono::Utc::now().timestamp() as u32;
    push_u16(&mut out, 0); // attributes
    push_u16(&mut out, 0); // version
    push_u32(&mut out, now);
    push_u32(&mut out, now);
    out.extend_from_slice(&[0; 16]); // backup date, modification number, app info, sort info
    out.extend_from_slice(b"BOOKMOBI");
    push_u32(&mut out, (2 * n - 1) as u32); // last record UID + 1
    push_u32(&mut out, 0);
    push_u16(&mut out, n as u16);
    let mut offset = out.len() + 8 * n + 2;
    for (i, rec) in records.iter().enumerate() {
        push_u32(&mut out, offset as u32);
        let uid = (2 * i) as u32;
        out.push(0);
        out.extend_from_slice(&uid.to_be_bytes()[1..]);
        offset += rec.len();
    }
    out.extend_from_slice(&[0, 0]);
    for rec in &records {
        out.extend_from_slice(rec);
    }

    let summary = WriteSummary {
        text_length,
        text_records: last_text_record,
        resources: content.resources.len(),
        toc_entries: content.ncx.len(),
        chunks: content.chunk_table.len(),
    };
    Ok((out, summary))
}

fn chunk_index_records(content: &Kf8Content) -> Vec<Vec<u8>> {
    chunk_index(&content.chunk_table)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_text_record_overlap() {
        let mut text = vec![b'a'; RECORD_SIZE - 1];
        text.extend_from_slice("é".as_bytes());
        text.extend_from_slice(b"zz");
        let (data, overlap) = text_record(&text, 0);
        assert_eq!(data.len(), RECORD_SIZE);
        assert_eq!(overlap, &"é".as_bytes()[1..]);
        let (data2, overlap2) = text_record(&text, RECORD_SIZE);
        assert_eq!(data2, &[0xA9, b'z', b'z']);
        assert!(overlap2.is_empty());
    }

    #[test]
    fn test_language_and_name() {
        assert_eq!(mobi_language_code("fr-FR"), 12);
        assert_eq!(mobi_language_code("fra"), 12);
        assert_eq!(mobi_language_code("en"), 9);
        assert_eq!(mobi_language_code("xx"), 0);
        assert_eq!(&palmdb_name("Élève à l'école")[..15], b"Eleve_a_l'ecole");
    }
}
