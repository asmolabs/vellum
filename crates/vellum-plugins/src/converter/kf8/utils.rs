//! Low-level MOBI/KF8 encodings: variable-width integers, base 32 references, trailing entries.

/// Uncompressed size of a text record.
pub const RECORD_SIZE: usize = 4096;
/// "No record" marker used throughout the MOBI headers.
pub const NULL_INDEX: u32 = 0xFFFF_FFFF;

/// Variable-width integer, 7 bits per byte, big-endian.
/// The high bit marks the byte where reading stops: the last one for forward encoding, the first
/// one for backward encoding (read from the end).
pub fn encint(mut value: u64, forward: bool) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(5);
    loop {
        bytes.push((value & 0x7F) as u8);
        value >>= 7;
        if value == 0 {
            break;
        }
    }
    // `bytes` is little-endian here: forward marks the last byte read, backward the first one
    if forward {
        bytes[0] |= 0x80;
    } else if let Some(b) = bytes.last_mut() {
        *b |= 0x80;
    }
    bytes.reverse();
    bytes
}

/// Reads a forward variable-width integer, returning `(value, consumed)`.
pub fn decint(raw: &[u8]) -> (u64, usize) {
    let mut value = 0u64;
    for (i, b) in raw.iter().enumerate() {
        value = (value << 7) | u64::from(b & 0x7F);
        if b & 0x80 != 0 {
            return (value, i + 1);
        }
    }
    (value, raw.len())
}

/// Reads a backward variable-width integer from the end of `raw`, returning `(value, consumed)`.
pub fn decint_backward(raw: &[u8]) -> (u64, usize) {
    let mut consumed = 0;
    for (i, b) in raw.iter().rev().enumerate() {
        consumed = i + 1;
        if b & 0x80 != 0 {
            break;
        }
    }
    let mut value = 0u64;
    for b in &raw[raw.len() - consumed..] {
        value = (value << 7) | u64::from(b & 0x7F);
    }
    (value, consumed)
}

/// `<data><size>` where size is a backward vwi covering the whole entry (trailing entries of text records).
pub fn encode_trailing_data(raw: &[u8]) -> Vec<u8> {
    let mut lsize = 1;
    loop {
        let encoded = encint((raw.len() + lsize) as u64, false);
        if encoded.len() == lsize {
            let mut out = raw.to_vec();
            out.extend_from_slice(&encoded);
            return out;
        }
        lsize += 1;
    }
}

/// Removes the trailing entries described by the MOBI `extra data flags` from a text record.
pub fn strip_trailing_entries(record: &[u8], extra_data_flags: u32) -> &[u8] {
    let mut rec = record;
    let mut flags = extra_data_flags >> 1;
    while flags != 0 {
        if flags & 1 != 0 && !rec.is_empty() {
            let (size, _) = decint_backward(rec);
            let size = (size as usize).min(rec.len());
            rec = &rec[..rec.len() - size];
        }
        flags >>= 1;
    }
    if extra_data_flags & 1 != 0 {
        if let Some(&last) = rec.last() {
            let size = ((last & 0b11) as usize + 1).min(rec.len());
            rec = &rec[..rec.len() - size];
        }
    }
    rec
}

/// Integer in base 32 (`0-9A-V`), left-padded with zeroes to `min_digits`.
pub fn to_base32(mut num: u64, min_digits: usize) -> String {
    const DIGITS: &[u8; 32] = b"0123456789ABCDEFGHIJKLMNOPQRSTUV";
    let mut digits = Vec::new();
    while num > 0 {
        digits.push(DIGITS[(num % 32) as usize]);
        num /= 32;
    }
    if digits.is_empty() && min_digits == 0 {
        digits.push(b'0');
    }
    while digits.len() < min_digits {
        digits.push(b'0');
    }
    digits.reverse();
    String::from_utf8_lossy(&digits).into_owned()
}

/// Record references in KF8 links (`kindle:embed:XXXX`, `kindle:flow:XXXX`).
pub fn to_ref(num: usize) -> String {
    to_base32(num as u64, 4)
}

/// Pads `raw` with zero bytes up to a multiple of 4.
pub fn align_block(raw: &mut Vec<u8>) {
    let extra = raw.len() % 4;
    if extra != 0 {
        raw.resize(raw.len() + 4 - extra, 0);
    }
}

pub fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_be_bytes());
}

pub fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_be_bytes());
}

pub fn read_u16(buf: &[u8], pos: usize) -> Option<u16> {
    buf.get(pos..pos.checked_add(2)?)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
}

pub fn read_u32(buf: &[u8], pos: usize) -> Option<u32> {
    buf.get(pos..pos.checked_add(4)?)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// Length of the longest prefix of `raw` (at most `max`) that does not cut a UTF-8 sequence.
pub fn utf8_floor(raw: &[u8], max: usize) -> usize {
    if raw.len() <= max {
        return raw.len();
    }
    let mut end = max;
    while end > 0 && (raw[end] & 0xC0) == 0x80 {
        end -= 1;
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encint_roundtrip() {
        assert_eq!(encint(0x11111, true), vec![0x04, 0x22, 0x91]);
        assert_eq!(encint(0x11111, false), vec![0x84, 0x22, 0x11]);
        for v in [0u64, 1, 127, 128, 300, 0x11111, 1 << 30] {
            let f = encint(v, true);
            assert_eq!(decint(&f), (v, f.len()));
            let b = encint(v, false);
            assert_eq!(decint_backward(&b), (v, b.len()));
        }
    }

    #[test]
    fn test_base32() {
        assert_eq!(to_base32(0, 4), "0000");
        assert_eq!(to_base32(1, 4), "0001");
        assert_eq!(to_base32(32, 0), "10");
        assert_eq!(to_base32(1_000_000, 0), "UGI0");
        assert_eq!(to_ref(31), "000V");
    }

    #[test]
    fn test_trailing_entries_are_stripped() {
        let mut rec = b"payload".to_vec();
        rec.extend_from_slice(&[0xC3]); // overlap byte
        rec.push(1); // multibyte entry: 1 overlap byte
        rec.extend(encode_trailing_data(&[1, 2, 3]));
        assert_eq!(strip_trailing_entries(&rec, 0b11), b"payload");
        assert_eq!(strip_trailing_entries(b"abc\0", 0b1), b"abc");
        assert_eq!(strip_trailing_entries(b"abc", 0), b"abc");
    }

    #[test]
    fn test_utf8_floor() {
        let s = "aé".as_bytes(); // 61 C3 A9
        assert_eq!(utf8_floor(s, 2), 1);
        assert_eq!(utf8_floor(s, 3), 3);
        assert_eq!(utf8_floor(s, 1), 1);
    }
}
