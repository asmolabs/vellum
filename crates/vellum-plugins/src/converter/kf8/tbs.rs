//! Trailing Byte Sequences: for every text record, which NCX entries start, end, span or are
//! contained in it (used by the Kindle for chapter navigation). Same algorithm as kindlegen/Calibre:
//! entries are grouped into hierarchical "strands", encoded as flagged variable-width integers.

use super::index::NcxEntry;
use super::utils::encint;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Spans,
    Ends,
    Starts,
    Completes,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    index: usize,
    start: usize,
    length: usize,
    depth: usize,
    parent: Option<usize>,
    action: Action,
}

/// Entries of one depth inside a strand, in insertion order of the depths.
type Strand = Vec<(usize, Vec<Entry>)>;

fn populate_strand(parent: Entry, entries: &mut Vec<Entry>) -> Vec<Entry> {
    let mut ans = vec![parent];
    if let Some(pos) = entries.iter().position(|c| c.parent == Some(parent.index)) {
        let child = entries.remove(pos);
        ans.extend(populate_strand(child, entries));
        return ans;
    }
    let mut current = parent.index;
    let mut siblings = Vec::new();
    for entry in entries.clone() {
        if entry.depth == parent.depth
            && entry.parent == parent.parent
            && entry.index == current + 1
        {
            current += 1;
            if let Some(pos) = entries.iter().position(|e| e.index == entry.index) {
                entries.remove(pos);
            }
            if entries.iter().any(|c| c.parent == Some(entry.index)) {
                siblings.extend(populate_strand(entry, entries));
                break;
            }
            siblings.push(entry);
        }
    }
    ans.extend(siblings);
    ans
}

fn separate_strands(mut entries: Vec<Entry>) -> Vec<Strand> {
    let mut out = Vec::new();
    while !entries.is_empty() {
        let top = entries.remove(0);
        let strand = populate_strand(top, &mut entries);
        let mut layers: Strand = Vec::new();
        for e in strand {
            if let Some((_, list)) = layers.iter_mut().find(|(d, _)| *d == e.depth) {
                list.push(e);
            } else {
                layers.push((e.depth, vec![e]));
            }
        }
        out.push(layers);
    }
    out
}

fn collect_indexing_data(entries: &[Entry], record_lengths: &[usize]) -> Vec<Vec<Strand>> {
    let mut sorted = entries.to_vec();
    sorted.sort_by_key(|e| e.start);
    let mut data = Vec::with_capacity(record_lengths.len());
    let mut record_start = 0usize;
    for &rec_len in record_lengths {
        let next_start = record_start + rec_len;
        let mut local = Vec::new();
        for e in &sorted {
            if e.start >= next_start {
                break;
            }
            if e.start + e.length <= record_start {
                continue;
            }
            let end_offset = e.start + e.length - record_start;
            let action = match (e.start < record_start, end_offset > rec_len) {
                (true, true) => Action::Spans,
                (true, false) => Action::Ends,
                (false, true) => Action::Starts,
                (false, false) => Action::Completes,
            };
            local.push(Entry { action, ..*e });
        }
        data.push(separate_strands(local));
        record_start = next_start;
    }
    data
}

#[derive(Debug, Default, Clone)]
struct Extra {
    spans: Option<u64>,    // 0b0001
    tbs_type: Option<u64>, // 0b0010
    count: Option<u8>,     // 0b0100
    next_strand: bool,     // 0b1000
}

struct NegativeStrandIndex;

fn encode_strands(
    strands: &[Strand],
    tbs_type: u64,
) -> Result<Vec<(u64, Extra)>, NegativeStrandIndex> {
    let first_index = strands
        .first()
        .and_then(|s| s.first())
        .and_then(|(_, l)| l.first())
        .map(|e| e.index);
    let mut ans: Vec<(u64, Extra)> = Vec::new();
    let mut last_index = 0usize;
    for strand in strands {
        let mut seqs: Vec<(u64, Extra)> = Vec::new();
        for (_, entries) in strand {
            let (Some(first), Some(last)) = (entries.first(), entries.last()) else {
                continue;
            };
            let mut extra = Extra::default();
            if last.action == Action::Spans {
                extra.spans = Some(0);
            }
            if Some(first.index) == first_index && ans.is_empty() && seqs.is_empty() {
                extra.tbs_type = Some(tbs_type);
            }
            if entries.len() > 1 {
                extra.count = Some(entries.len() as u8);
            }
            let mut index = first.index as i64 - first.parent.unwrap_or(0) as i64;
            if !ans.is_empty() && seqs.is_empty() {
                index = last_index as i64 - first.index as i64;
                if index < 0 {
                    if tbs_type == 5 {
                        index = -index;
                    } else {
                        return Err(NegativeStrandIndex);
                    }
                } else {
                    extra.next_strand = true;
                }
            }
            last_index = last.index;
            seqs.push((index.max(0) as u64, extra));
        }
        // Only the last of consecutive "spans" sequences keeps the flag
        for i in 0..seqs.len().saturating_sub(1) {
            if seqs[i].1.spans.is_some() && seqs[i + 1].1.spans.is_some() {
                seqs[i].1.spans = None;
            }
        }
        ans.extend(seqs);
    }
    Ok(ans)
}

fn sequences_to_bytes(seqs: &[(u64, Extra)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut flag_size = 3;
    for (val, extra) in seqs {
        let mut flags = 0u64;
        if extra.spans.is_some() {
            flags |= 0b0001;
        }
        if extra.tbs_type.is_some() {
            flags |= 0b0010;
        }
        if extra.count.is_some() {
            flags |= 0b0100;
        }
        if extra.next_strand {
            flags |= 0b1000;
        }
        let mask = (1u64 << flag_size) - 1;
        out.extend(encint((val << flag_size) | (flags & mask), true));
        if let Some(t) = extra.tbs_type {
            out.extend(encint(t, true));
        }
        if let Some(c) = extra.count {
            out.push(c);
        }
        if let Some(s) = extra.spans {
            out.extend(encint(s, true));
        }
        flag_size = 4;
    }
    out
}

/// TBS bytes (before trailing-entry size encoding) for each text record.
pub fn compute_tbs(ncx: &[NcxEntry], record_lengths: &[usize]) -> Vec<Vec<u8>> {
    let entries: Vec<Entry> = ncx
        .iter()
        .map(|e| Entry {
            index: e.index,
            start: e.offset,
            length: e.length,
            depth: e.depth,
            parent: e.parent,
            action: Action::Completes,
        })
        .collect();
    let data = collect_indexing_data(&entries, record_lengths);
    let run = |tbs_type: u64| -> Result<Vec<Vec<u8>>, NegativeStrandIndex> {
        data.iter()
            .map(|strands| encode_strands(strands, tbs_type).map(|s| sequences_to_bytes(&s)))
            .collect()
    };
    run(8)
        .or_else(|_| run(5))
        .unwrap_or_else(|_| vec![Vec::new(); record_lengths.len()])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(
        index: usize,
        offset: usize,
        length: usize,
        depth: usize,
        parent: Option<usize>,
    ) -> NcxEntry {
        NcxEntry {
            index,
            label: String::new(),
            depth,
            offset,
            length,
            parent,
            first_child: None,
            last_child: None,
            pos_fid: (0, 0),
        }
    }

    #[test]
    fn test_tbs_flat_toc() {
        // Two chapters: 0..5000, 5000..9000 over records of 4096 bytes
        let ncx = vec![e(0, 0, 5000, 0, None), e(1, 5000, 4000, 0, None)];
        let tbs = compute_tbs(&ncx, &[4096, 4096, 808]);
        // Record 0: entry 0 starts (index 0, type flag) → fvwi(0<<3 | 0b010) = 0x82, then type 8
        assert_eq!(tbs[0], vec![0x82, 0x88]);
        assert_eq!(tbs.len(), 3);
        assert!(!tbs[1].is_empty());
    }
}
