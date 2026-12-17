//! KF8 index records (`INDX` + `TAGX` + `IDXT`) and their string tables (`CNCX`):
//! skeleton (SKEL), fragments/chunks (sect), NCX (table of contents) and guide (OTH).

use super::utils::{align_block, encint, push_u16, push_u32};
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;

const HEADER_LENGTH: usize = 192;
/// Index records stay below the `PalmDB` 64 KiB limit (kindlegen uses the same margin).
const RECORD_LIMIT: usize = 0x10000 - HEADER_LENGTH - 1048;
const CNCX_RECORD_LIMIT: usize = 0x10000 - 1024;
const CNCX_MAX_STRING_CHARS: usize = 500;

/// `(tag number, values per entry, bitmask, end flag)`; an end flag of 1 closes a control byte.
#[derive(Debug, Clone, Copy)]
pub struct TagMeta {
    pub number: u8,
    pub values_per_entry: u8,
    pub bitmask: u8,
    pub end_flag: u8,
}

const fn tag(number: u8, values_per_entry: u8, bitmask: u8) -> TagMeta {
    TagMeta {
        number,
        values_per_entry,
        bitmask,
        end_flag: 0,
    }
}

const END: TagMeta = TagMeta {
    number: 0,
    values_per_entry: 0,
    bitmask: 0,
    end_flag: 1,
};

/// An index entry: its key and, for each non-end tag of the table (same order), its values.
pub struct IndexEntry {
    pub key: Vec<u8>,
    pub values: Vec<Vec<u64>>,
}

/// String table referenced by index entries (offsets jump by 0x10000 per record).
pub struct Cncx {
    pub records: Vec<Vec<u8>>,
    offsets: HashMap<String, u64>,
}

/// Non-empty, NFC-normalized UTF-8 (`Unknown` for empty strings), like Calibre's `utf8_text`.
pub fn utf8_text(s: &str) -> String {
    let t = s.trim();
    if t.is_empty() {
        "Unknown".to_string()
    } else {
        t.nfc().collect()
    }
}

impl Cncx {
    pub fn new<'a>(strings: impl IntoIterator<Item = &'a str>) -> Self {
        let mut records = Vec::new();
        let mut offsets = HashMap::new();
        let mut buf: Vec<u8> = Vec::new();
        let mut offset = 0u64;
        for s in strings {
            if offsets.contains_key(s) {
                continue;
            }
            let truncated: String = s.chars().take(CNCX_MAX_STRING_CHARS).collect();
            let utf8 = utf8_text(&truncated).into_bytes();
            let mut raw = encint(utf8.len() as u64, true);
            raw.extend_from_slice(&utf8);
            if buf.len() + raw.len() > CNCX_RECORD_LIMIT {
                let mut rec = std::mem::take(&mut buf);
                align_block(&mut rec);
                records.push(rec);
                offset = records.len() as u64 * 0x10000;
            }
            buf.extend_from_slice(&raw);
            offsets.insert(s.to_string(), offset);
            offset += raw.len() as u64;
        }
        if !buf.is_empty() {
            align_block(&mut buf);
            records.push(buf);
        }
        Self { records, offsets }
    }

    pub fn offset(&self, s: &str) -> u64 {
        self.offsets.get(s).copied().unwrap_or(0)
    }
}

fn control_bytes(tags: &[TagMeta], entry: &IndexEntry) -> Vec<u8> {
    let mut out = Vec::new();
    let mut ans = 0u8;
    let mut vi = 0;
    for t in tags {
        if t.end_flag == 1 {
            out.push(ans);
            ans = 0;
            continue;
        }
        let nvals = entry.values.get(vi).map_or(0, Vec::len);
        vi += 1;
        let nentries = nvals / usize::from(t.values_per_entry.max(1));
        let shift = t.bitmask.trailing_zeros();
        ans |= t.bitmask & ((nentries as u8) << shift);
    }
    out
}

fn tagx(tags: &[TagMeta], control_byte_count: u32) -> Vec<u8> {
    let mut body = Vec::new();
    for t in tags {
        body.extend_from_slice(&[t.number, t.values_per_entry, t.bitmask, t.end_flag]);
    }
    let mut out = b"TAGX".to_vec();
    push_u32(&mut out, 12 + body.len() as u32);
    push_u32(&mut out, control_byte_count);
    out.extend(body);
    out
}

/// Builds the index header record, the index records and the CNCX records.
pub fn build_index(
    tags: &[TagMeta],
    control_byte_count: u32,
    entries: &[IndexEntry],
    cncx: Option<&Cncx>,
) -> Vec<Vec<u8>> {
    struct Block {
        entries: Vec<u8>,
        idxt: Vec<u8>,
        count: u16,
        last_key: Vec<u8>,
    }
    let mut blocks = vec![Block {
        entries: Vec::new(),
        idxt: Vec::new(),
        count: 0,
        last_key: Vec::new(),
    }];
    for entry in entries {
        // The key length is stored on one byte (guide keys come from the OPF `type` attribute)
        let key = &entry.key[..entry.key.len().min(usize::from(u8::MAX))];
        let mut raw = Vec::with_capacity(key.len() + 16);
        raw.push(key.len() as u8);
        raw.extend_from_slice(key);
        raw.extend(control_bytes(tags, entry));
        for values in &entry.values {
            for v in values {
                raw.extend(encint(*v, true));
            }
        }
        let needs_new = {
            let b = blocks.last().map_or(0, |b| b.entries.len() + b.idxt.len());
            b + raw.len() + 2 > RECORD_LIMIT
        };
        if needs_new {
            blocks.push(Block {
                entries: Vec::new(),
                idxt: Vec::new(),
                count: 0,
                last_key: Vec::new(),
            });
        }
        if let Some(b) = blocks.last_mut() {
            push_u16(&mut b.idxt, (HEADER_LENGTH + b.entries.len()) as u16);
            b.entries.extend(raw);
            b.count += 1;
            b.last_key = key.to_vec();
        }
    }

    let mut index_records = Vec::new();
    for b in &blocks {
        let mut entries_block = b.entries.clone();
        align_block(&mut entries_block);
        let mut idxt = b"IDXT".to_vec();
        idxt.extend_from_slice(&b.idxt);
        align_block(&mut idxt);
        let mut rec = b"INDX".to_vec();
        push_u32(&mut rec, HEADER_LENGTH as u32);
        rec.extend_from_slice(&[0; 4]);
        push_u32(&mut rec, 1); // index record (0 = header)
        rec.extend_from_slice(&[0; 4]);
        push_u32(&mut rec, (HEADER_LENGTH + entries_block.len()) as u32);
        push_u32(&mut rec, u32::from(b.count));
        rec.extend_from_slice(&[0xFF; 8]);
        rec.extend_from_slice(&[0; 156]);
        debug_assert_eq!(rec.len(), HEADER_LENGTH);
        rec.extend(entries_block);
        rec.extend(idxt);
        index_records.push(rec);
    }

    // Header record: TAGX, geometry (last key + count of each index record), IDXT to geometry
    let tagx_raw = tagx(tags, control_byte_count);
    let mut geometry = Vec::new();
    let mut idxt = b"IDXT".to_vec();
    let mut pos = HEADER_LENGTH + tagx_raw.len();
    for b in &blocks {
        let start = geometry.len();
        push_u16(&mut idxt, pos as u16);
        geometry.push(b.last_key.len() as u8);
        geometry.extend_from_slice(&b.last_key);
        push_u16(&mut geometry, b.count);
        pos += geometry.len() - start;
    }
    let mut tagx_block = tagx_raw;
    align_block(&mut tagx_block);
    align_block(&mut geometry);
    align_block(&mut idxt);

    let num_entries: u32 = blocks.iter().map(|b| u32::from(b.count)).sum();
    let num_cncx = cncx.map_or(0, |c| c.records.len());
    let mut header = b"INDX".to_vec();
    push_u32(&mut header, HEADER_LENGTH as u32);
    header.extend_from_slice(&[0; 8]);
    push_u32(&mut header, 2); // index type
    let idxt_offset = HEADER_LENGTH + tagx_block.len() + geometry.len();
    push_u32(&mut header, idxt_offset as u32);
    push_u32(&mut header, index_records.len() as u32);
    push_u32(&mut header, 65001); // UTF-8
    push_u32(&mut header, 0xFFFF_FFFF);
    push_u32(&mut header, num_entries);
    push_u32(&mut header, 0); // ORDT offset
    push_u32(&mut header, 0); // LIGT offset
    push_u32(&mut header, 0); // ORDT/LIGT entries
    push_u32(&mut header, num_cncx as u32);
    header.extend_from_slice(&[0; 124]);
    push_u32(&mut header, HEADER_LENGTH as u32); // TAGX offset
    header.extend_from_slice(&[0; 8]);
    debug_assert_eq!(header.len(), HEADER_LENGTH);
    header.extend(tagx_block);
    header.extend(geometry);
    header.extend(idxt);
    align_block(&mut header);

    let mut records = vec![header];
    records.extend(index_records);
    if let Some(c) = cncx {
        records.extend(c.records.iter().cloned());
    }
    records
}

// ---------------------------------------------------------------------------
// Specific indices
// ---------------------------------------------------------------------------

pub struct SkelEntry {
    pub file_number: usize,
    pub chunk_count: usize,
    pub start_pos: usize,
    pub length: usize,
}

pub fn skel_index(skels: &[SkelEntry]) -> Vec<Vec<u8>> {
    const TAGS: [TagMeta; 3] = [tag(1, 1, 3), tag(6, 2, 12), END];
    let entries: Vec<IndexEntry> = skels
        .iter()
        .map(|s| IndexEntry {
            key: format!("SKEL{:010}", s.file_number).into_bytes(),
            // Values are written twice, as kindlegen does
            values: vec![
                vec![s.chunk_count as u64, s.chunk_count as u64],
                vec![
                    s.start_pos as u64,
                    s.length as u64,
                    s.start_pos as u64,
                    s.length as u64,
                ],
            ],
        })
        .collect();
    build_index(&TAGS, 1, &entries, None)
}

pub struct ChunkEntry {
    pub insert_pos: usize,
    pub selector: String,
    pub file_number: usize,
    pub sequence_number: usize,
    pub start_pos: usize,
    pub length: usize,
}

pub fn chunk_index(chunks: &[ChunkEntry]) -> Vec<Vec<u8>> {
    const TAGS: [TagMeta; 5] = [tag(2, 1, 1), tag(3, 1, 2), tag(4, 1, 4), tag(6, 2, 8), END];
    let cncx = Cncx::new(chunks.iter().map(|c| c.selector.as_str()));
    let entries: Vec<IndexEntry> = chunks
        .iter()
        .map(|c| IndexEntry {
            key: format!("{:010}", c.insert_pos).into_bytes(),
            values: vec![
                vec![cncx.offset(&c.selector)],
                vec![c.file_number as u64],
                vec![c.sequence_number as u64],
                vec![c.start_pos as u64, c.length as u64],
            ],
        })
        .collect();
    build_index(&TAGS, 1, &entries, Some(&cncx))
}

pub struct GuideEntry {
    pub kind: String,
    pub title: String,
    pub pos_fid: (usize, usize),
}

pub fn guide_index(refs: &[GuideEntry]) -> Vec<Vec<u8>> {
    const TAGS: [TagMeta; 3] = [tag(1, 1, 1), tag(6, 2, 2), END];
    let cncx = Cncx::new(refs.iter().map(|r| r.title.as_str()));
    let entries: Vec<IndexEntry> = refs
        .iter()
        .map(|r| IndexEntry {
            key: r.kind.as_bytes().to_vec(),
            values: vec![
                vec![cncx.offset(&r.title)],
                vec![r.pos_fid.0 as u64, r.pos_fid.1 as u64],
            ],
        })
        .collect();
    build_index(&TAGS, 1, &entries, Some(&cncx))
}

#[derive(Debug, Clone)]
pub struct NcxEntry {
    pub index: usize,
    pub label: String,
    pub depth: usize,
    pub offset: usize,
    pub length: usize,
    pub parent: Option<usize>,
    pub first_child: Option<usize>,
    pub last_child: Option<usize>,
    pub pos_fid: (usize, usize),
}

pub fn ncx_index(entries: &[NcxEntry]) -> Vec<Vec<u8>> {
    const TAGS: [TagMeta; 9] = [
        tag(1, 1, 1),   // offset
        tag(2, 1, 2),   // length
        tag(3, 1, 4),   // label (CNCX)
        tag(4, 1, 8),   // depth
        tag(21, 1, 16), // parent
        tag(22, 1, 32), // first child
        tag(23, 1, 64), // last child
        tag(6, 2, 128), // pos:fid
        END,
    ];
    let cncx = Cncx::new(entries.iter().map(|e| e.label.as_str()));
    let largest = entries.iter().map(|e| e.index).max().unwrap_or(0);
    let width = format!("{largest:X}").len().max(2);
    let opt = |v: Option<usize>| v.map(|x| vec![x as u64]).unwrap_or_default();
    let idx: Vec<IndexEntry> = entries
        .iter()
        .map(|e| IndexEntry {
            key: format!("{:0width$X}", e.index).into_bytes(),
            values: vec![
                vec![e.offset as u64],
                vec![e.length as u64],
                vec![cncx.offset(&e.label)],
                vec![e.depth as u64],
                opt(e.parent),
                opt(e.first_child),
                opt(e.last_child),
                vec![e.pos_fid.0 as u64, e.pos_fid.1 as u64],
            ],
        })
        .collect();
    build_index(&TAGS, 1, &idx, Some(&cncx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_skel_control_byte_and_layout() {
        let recs = skel_index(&[SkelEntry {
            file_number: 0,
            chunk_count: 2,
            start_pos: 0,
            length: 300,
        }]);
        assert_eq!(recs.len(), 2);
        assert_eq!(&recs[0][..4], b"INDX");
        assert_eq!(&recs[0][192..196], b"TAGX");
        assert_eq!(recs[0].len() % 4, 0);
        // entry: key length, key, control byte 0b1010
        let rec = &recs[1];
        let entry = &rec[192..];
        assert_eq!(entry[0], 14);
        assert_eq!(&entry[1..15], b"SKEL0000000000");
        assert_eq!(entry[15], 0b1010);
    }

    #[test]
    fn test_cncx_offsets() {
        let c = Cncx::new(["a", "bc", "a"]);
        assert_eq!(c.offset("a"), 0);
        assert_eq!(c.offset("bc"), 2);
        assert_eq!(c.records.len(), 1);
        assert_eq!(&c.records[0][..5], &[0x81, b'a', 0x82, b'b', b'c']);
    }
}
