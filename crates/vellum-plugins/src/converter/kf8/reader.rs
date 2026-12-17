//! Read-side counterpart of the writer: `PalmDB` records, MOBI header, EXTH, text records
//! (trailing entries stripped), INDX indices and KF8 skeleton/fragment reassembly.
//! All accesses are bounds-checked: input files are untrusted.

use super::utils::{decint, read_u16, read_u32, strip_trailing_entries, NULL_INDEX};
use crate::converter::mobi_to_epub::decompress_palmdoc;
use std::collections::HashMap;

/// Upper bound on the decompressed text (protects against bogus headers).
const MAX_TEXT_BYTES: usize = 256 * 1024 * 1024;

pub struct PalmDb<'a> {
    data: &'a [u8],
    offsets: Vec<usize>,
}

impl<'a> PalmDb<'a> {
    pub fn parse(data: &'a [u8]) -> Option<Self> {
        let n = usize::from(read_u16(data, 76)?);
        let mut offsets = Vec::with_capacity(n);
        for i in 0..n {
            let off = read_u32(data, 78 + i * 8)? as usize;
            if off > data.len() {
                return None;
            }
            offsets.push(off);
        }
        Some(Self { data, offsets })
    }

    pub fn len(&self) -> usize {
        self.offsets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.offsets.is_empty()
    }

    pub fn record(&self, i: usize) -> Option<&'a [u8]> {
        let start = *self.offsets.get(i)?;
        let end = self.offsets.get(i + 1).copied().unwrap_or(self.data.len());
        (start <= end).then(|| &self.data[start..end])
    }
}

#[derive(Debug, Clone, Default)]
pub struct MobiHeader {
    pub compression: u16,
    pub text_length: usize,
    pub text_records: usize,
    pub encryption: u16,
    pub header_length: usize,
    pub book_type: u32,
    pub encoding: u32,
    pub version: u32,
    pub first_non_text: u32,
    pub language_code: u32,
    pub first_resource: u32,
    pub exth_flags: u32,
    pub fdst_record: u32,
    pub fdst_count: u32,
    pub extra_data_flags: u32,
    pub ncx_index: u32,
    pub chunk_index: u32,
    pub skel_index: u32,
    pub guide_index: u32,
    pub title: String,
    pub exth: Vec<(u32, Vec<u8>)>,
}

impl MobiHeader {
    pub fn parse(rec0: &[u8]) -> Option<Self> {
        let mut h = Self {
            compression: read_u16(rec0, 0)?,
            text_length: read_u32(rec0, 4)? as usize,
            text_records: usize::from(read_u16(rec0, 8)?),
            encryption: read_u16(rec0, 12)?,
            ..Self::default()
        };
        if rec0.get(16..20) != Some(b"MOBI") {
            return Some(h);
        }
        h.header_length = read_u32(rec0, 20)? as usize;
        let field_end = h.header_length.saturating_add(16);
        let get = |pos: usize| -> u32 {
            if pos.saturating_add(4) <= field_end {
                read_u32(rec0, pos).unwrap_or(NULL_INDEX)
            } else {
                NULL_INDEX
            }
        };
        h.book_type = get(24);
        h.encoding = get(28);
        h.version = get(36);
        h.first_non_text = get(80);
        h.language_code = get(92);
        h.first_resource = get(108);
        h.exth_flags = get(128);
        if h.version >= 8 {
            h.fdst_record = get(192);
            h.fdst_count = get(196);
            h.ncx_index = get(244);
            h.chunk_index = get(248);
            h.skel_index = get(252);
            h.guide_index = get(260);
        } else {
            h.fdst_record = NULL_INDEX;
            h.ncx_index = get(244);
            h.chunk_index = NULL_INDEX;
            h.skel_index = NULL_INDEX;
            h.guide_index = NULL_INDEX;
        }
        h.extra_data_flags = if field_end >= 0xF4 { get(0xF0) } else { 0 };
        if h.extra_data_flags == NULL_INDEX {
            h.extra_data_flags = 0;
        }
        let title_off = get(84) as usize;
        let title_len = get(88) as usize;
        if let Some(t) = rec0.get(title_off..title_off.saturating_add(title_len)) {
            h.title = String::from_utf8_lossy(t).into_owned();
        }
        if h.exth_flags & 0x40 != 0 && h.exth_flags != NULL_INDEX {
            let pos = field_end;
            if rec0.get(pos..pos.saturating_add(4)) == Some(b"EXTH") {
                let count = read_u32(rec0, pos.saturating_add(8)).unwrap_or(0) as usize;
                let mut p = pos.saturating_add(12);
                for _ in 0..count {
                    let (Some(code), Some(len)) =
                        (read_u32(rec0, p), read_u32(rec0, p.saturating_add(4)))
                    else {
                        break;
                    };
                    let len = len as usize;
                    let Some(data) = (len >= 8)
                        .then(|| rec0.get(p.checked_add(8)?..p.checked_add(len)?))
                        .flatten()
                    else {
                        break;
                    };
                    h.exth.push((code, data.to_vec()));
                    p += len;
                }
            }
        }
        Some(h)
    }

    pub fn exth_values(&self, code: u32) -> impl Iterator<Item = &[u8]> {
        self.exth
            .iter()
            .filter(move |(c, _)| *c == code)
            .map(|(_, d)| d.as_slice())
    }

    pub fn exth_string(&self, code: u32) -> Option<String> {
        self.exth_values(code)
            .next()
            .map(|d| String::from_utf8_lossy(d).into_owned())
    }

    pub fn exth_u32(&self, code: u32) -> Option<u32> {
        self.exth_values(code)
            .next()
            .and_then(|d| (d.len() == 4).then(|| u32::from_be_bytes([d[0], d[1], d[2], d[3]])))
    }
}

/// Decompressed text of all text records (trailing entries removed).
pub fn read_text(db: &PalmDb<'_>, h: &MobiHeader) -> Vec<u8> {
    let mut text = Vec::new();
    let last = h.text_records.min(db.len().saturating_sub(1));
    for i in 1..=last {
        let Some(raw) = db.record(i) else { break };
        let payload = strip_trailing_entries(raw, h.extra_data_flags);
        match h.compression {
            2 => text.extend(decompress_palmdoc(payload)),
            1 => text.extend_from_slice(payload),
            _ => break,
        }
        if text.len() > MAX_TEXT_BYTES {
            break;
        }
    }
    text
}

/// `(start, end)` of each flow, from the FDST record.
pub fn read_fdst(db: &PalmDb<'_>, h: &MobiHeader) -> Vec<(usize, usize)> {
    let Some(rec) = db
        .record(h.fdst_record as usize)
        .filter(|r| r.starts_with(b"FDST"))
    else {
        return Vec::new();
    };
    let count = read_u32(rec, 8).unwrap_or(0) as usize;
    (0..count)
        .map_while(|i| {
            let at = i.checked_mul(8)?;
            Some((
                read_u32(rec, at.checked_add(12)?)? as usize,
                read_u32(rec, at.checked_add(16)?)? as usize,
            ))
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct IndexRecordEntry {
    pub key: String,
    pub tags: HashMap<u8, Vec<u64>>,
}

pub struct IndexData {
    pub entries: Vec<IndexRecordEntry>,
    pub cncx: HashMap<u64, String>,
}

/// Parses an INDX index (header record at `first`, its index records and CNCX records).
pub fn read_index(db: &PalmDb<'_>, first: u32) -> Option<IndexData> {
    if first == NULL_INDEX {
        return None;
    }
    let first = first as usize;
    let header = db.record(first).filter(|r| r.starts_with(b"INDX"))?;
    let num_records = read_u32(header, 24)? as usize;
    let num_cncx = read_u32(header, 52)? as usize;
    let tagx_off = read_u32(header, 180)? as usize;
    if header.get(tagx_off..tagx_off.checked_add(4)?) != Some(b"TAGX") {
        return None;
    }
    let tagx_len = read_u32(header, tagx_off.checked_add(4)?)? as usize;
    let control_bytes = read_u32(header, tagx_off.checked_add(8)?)? as usize;
    let tagx_end = tagx_off.checked_add(tagx_len)?;
    let mut tags = Vec::new();
    let mut p = tagx_off.checked_add(12)?;
    while p.checked_add(4)? <= tagx_end {
        let t = header.get(p..p + 4)?;
        tags.push((t[0], t[1], t[2], t[3]));
        p += 4;
    }

    let mut entries = Vec::new();
    for r in 1..=num_records {
        let rec = db
            .record(first.checked_add(r)?)
            .filter(|r| r.starts_with(b"INDX"))?;
        let idxt = read_u32(rec, 20)? as usize;
        let count = read_u32(rec, 24)? as usize;
        if rec.get(idxt..idxt.checked_add(4)?) != Some(b"IDXT") {
            return None;
        }
        let offsets: Vec<usize> = (0..count)
            .map(|i| read_u16(rec, idxt.checked_add(4)?.checked_add(i.checked_mul(2)?)?))
            .map(|o| o.map(usize::from))
            .collect::<Option<_>>()?;
        for (i, &start) in offsets.iter().enumerate() {
            let end = offsets.get(i + 1).copied().unwrap_or(idxt);
            let entry = rec.get(start..end)?;
            entries.push(parse_entry(entry, &tags, control_bytes)?);
        }
    }

    let mut cncx = HashMap::new();
    for k in 0..num_cncx {
        let Some(rec) = first
            .checked_add(num_records)
            .and_then(|i| i.checked_add(1 + k))
            .and_then(|i| db.record(i))
        else {
            break;
        };
        let base = k as u64 * 0x10000;
        let mut pos = 0;
        while pos < rec.len() {
            let (len, consumed) = decint(&rec[pos..]);
            let start = pos + consumed;
            let Some(bytes) = usize::try_from(len)
                .ok()
                .filter(|&l| l > 0)
                .and_then(|l| rec.get(start..start.checked_add(l)?))
            else {
                break;
            };
            cncx.insert(
                base + pos as u64,
                String::from_utf8_lossy(bytes).into_owned(),
            );
            pos = start + bytes.len();
        }
    }
    Some(IndexData { entries, cncx })
}

fn parse_entry(
    entry: &[u8],
    tags: &[(u8, u8, u8, u8)],
    control_count: usize,
) -> Option<IndexRecordEntry> {
    let key_len = usize::from(*entry.first()?);
    let key = String::from_utf8_lossy(entry.get(1..1 + key_len)?).into_owned();
    let mut pos = 1 + key_len;
    let controls = entry.get(pos..pos.checked_add(control_count)?)?;
    pos += control_count;
    // (tag, value count, value byte count, values per entry)
    let mut pending: Vec<(u8, Option<usize>, Option<usize>, u8)> = Vec::new();
    let mut cb_index = 0;
    for &(tag, vpe, mask, end) in tags {
        if end == 1 {
            cb_index += 1;
            continue;
        }
        let Some(&cb) = controls.get(cb_index) else {
            break;
        };
        let value = cb & mask;
        if value == 0 {
            continue;
        }
        if value == mask {
            if mask.count_ones() > 1 {
                let (nbytes, consumed) = decint(entry.get(pos..)?);
                pos += consumed;
                pending.push((tag, None, Some(nbytes as usize), vpe));
            } else {
                pending.push((tag, Some(1), None, vpe));
            }
        } else {
            pending.push((
                tag,
                Some(usize::from(value >> mask.trailing_zeros())),
                None,
                vpe,
            ));
        }
    }
    let mut out = HashMap::new();
    for (tag, count, nbytes, vpe) in pending {
        let mut values = Vec::new();
        if let Some(c) = count {
            for _ in 0..c * usize::from(vpe) {
                let (v, consumed) = decint(entry.get(pos..)?);
                if consumed == 0 {
                    return None; // truncated entry
                }
                pos += consumed;
                values.push(v);
            }
        } else if let Some(n) = nbytes {
            let stop = pos.saturating_add(n);
            while pos < stop {
                let (v, consumed) = decint(entry.get(pos..)?);
                if consumed == 0 {
                    return None; // truncated entry: no progress possible
                }
                pos += consumed;
                values.push(v);
            }
        }
        out.insert(tag, values);
    }
    Some(IndexRecordEntry { key, tags: out })
}

/// Reassembles the KF8 HTML files (skeleton + fragments) of the text flow.
pub fn kf8_parts(db: &PalmDb<'_>, h: &MobiHeader, text: &[u8]) -> Option<Vec<Vec<u8>>> {
    let skel = read_index(db, h.skel_index)?;
    let frags = read_index(db, h.chunk_index)?;
    let mut frag_iter = frags.entries.iter();
    let mut parts = Vec::new();
    // Overlapping skeleton ranges could otherwise multiply the text size
    let mut total = 0usize;
    for s in &skel.entries {
        let count = usize::try_from(*s.tags.get(&1)?.first()?).ok()?;
        let geom = s.tags.get(&6)?;
        let skel_pos = usize::try_from(*geom.first()?).ok()?;
        let skel_len = usize::try_from(*geom.get(1)?).ok()?;
        let mut base = skel_pos.checked_add(skel_len)?;
        let mut skeleton = text.get(skel_pos..base)?.to_vec();
        for _ in 0..count {
            let f = frag_iter.next()?;
            let insert = f.key.parse::<usize>().ok()?.checked_sub(skel_pos)?;
            let len = usize::try_from(*f.tags.get(&6)?.get(1)?).ok()?;
            let end = base.checked_add(len)?;
            let frag = text.get(base..end)?;
            let at = insert.min(skeleton.len());
            skeleton.splice(at..at, frag.iter().copied());
            base = end;
        }
        total = total.saturating_add(skeleton.len());
        if total > MAX_TEXT_BYTES {
            return None;
        }
        parts.push(skeleton);
    }
    Some(parts)
}
