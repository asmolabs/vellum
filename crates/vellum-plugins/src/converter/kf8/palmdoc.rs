//! `PalmDOC` (LZ77 variant) compressor used for MOBI/KF8 text records.
//!
//! Encoding (inverse of `mobi_to_epub::decompress_palmdoc`):
//! - `0x00`, `0x09..=0x7F`: literal byte
//! - `0x01..=0x08`: the next 1–8 bytes are literals (used for bytes `0x01..=0x08` and `0x80..=0xFF`)
//! - `0x80..=0xBF` + 1 byte: back reference, 11-bit distance (1–2047) and length 3–10
//! - `0xC0..=0xFF`: a space followed by the byte `b ^ 0x80` (`0x40..=0x7F`)

const MAX_DISTANCE: usize = 2047;
const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 10;
const HASH_SIZE: usize = 1 << 12;
const MAX_CHAIN: usize = 128;

fn hash3(data: &[u8], i: usize) -> usize {
    let v = (u32::from(data[i]) << 16) | (u32::from(data[i + 1]) << 8) | u32::from(data[i + 2]);
    (v.wrapping_mul(2_654_435_761) >> 20) as usize & (HASH_SIZE - 1)
}

fn needs_escape(b: u8) -> bool {
    (0x01..=0x08).contains(&b) || b >= 0x80
}

pub fn compress_palmdoc(data: &[u8]) -> Vec<u8> {
    let n = data.len();
    let mut out = Vec::with_capacity(n);
    let mut head = vec![usize::MAX; HASH_SIZE];
    let mut prev = vec![usize::MAX; n];
    let mut inserted = 0usize;

    let mut insert_until = |head: &mut Vec<usize>, prev: &mut Vec<usize>, upto: usize| {
        while inserted < upto {
            if inserted + MIN_MATCH <= n {
                let h = hash3(data, inserted);
                prev[inserted] = head[h];
                head[h] = inserted;
            }
            inserted += 1;
        }
    };

    let mut i = 0;
    while i < n {
        insert_until(&mut head, &mut prev, i);

        // Longest back reference within the window
        let mut best_len = 0;
        let mut best_dist = 0;
        if i + MIN_MATCH <= n {
            let max_len = MAX_MATCH.min(n - i);
            let mut cand = head[hash3(data, i)];
            let mut chain = 0;
            while cand != usize::MAX && i - cand <= MAX_DISTANCE && chain < MAX_CHAIN {
                let mut l = 0;
                while l < max_len && data[cand + l] == data[i + l] {
                    l += 1;
                }
                if l > best_len {
                    best_len = l;
                    best_dist = i - cand;
                    if l == max_len {
                        break;
                    }
                }
                cand = prev[cand];
                chain += 1;
            }
        }

        if best_len >= MIN_MATCH {
            let code = 0x8000u16 | ((best_dist as u16) << 3) | (best_len - MIN_MATCH) as u16;
            out.extend_from_slice(&code.to_be_bytes());
            i += best_len;
            continue;
        }

        let b = data[i];
        if b == b' ' && i + 1 < n && (0x40..0x80).contains(&data[i + 1]) {
            out.push(data[i + 1] ^ 0x80);
            i += 2;
            continue;
        }
        if !needs_escape(b) {
            out.push(b);
            i += 1;
            continue;
        }
        // Run of up to 8 bytes that need escaping
        let start = i;
        let mut end = i;
        while end < n && end - start < 8 && needs_escape(data[end]) {
            end += 1;
        }
        out.push((end - start) as u8);
        out.extend_from_slice(&data[start..end]);
        i = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::converter::mobi_to_epub::decompress_palmdoc;

    fn check(data: &[u8]) {
        let c = compress_palmdoc(data);
        assert_eq!(
            decompress_palmdoc(&c),
            data,
            "round trip failed for {data:?}"
        );
    }

    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }
    }

    #[test]
    fn test_palmdoc_known_cases() {
        assert_eq!(compress_palmdoc(b" A"), b"\xc1");
        assert_eq!(compress_palmdoc(b""), b"");
        check(b"abc\x03\x04\x05\x06ms");
        check(b"a b c \xfed ");
        check(b"0123456789axyz2bxyz2cdfgfo9iuyerh");
        check(b"abcdefghij".repeat(50).as_slice());
        check(&[0u8; 500]);
        check(&[0x80u8; 300]);
        check(b" ");
        check(b" \x80");
        check(b"abc  A");
    }

    #[test]
    fn test_palmdoc_random_and_utf8_round_trip() {
        let mut rng = Lcg(42);
        for alphabet in [2u64, 3, 16, 200, 256] {
            let data: Vec<u8> = (0..4096).map(|_| (rng.next() % alphabet) as u8).collect();
            check(&data);
        }
        let text = "Élève à l’œuvre : « ça déménage ! » — 日本語のテキスト, ünïcödé. ".repeat(80);
        check(text.as_bytes());
        // Repeat at maximum distance
        let base: Vec<u8> = (0..12).map(|_| (rng.next() % 90 + 32) as u8).collect();
        for gap in 2040..2052 {
            let mut data = base.clone();
            data.extend((0..gap).map(|_| (rng.next() % 120 + 128) as u8));
            data.extend_from_slice(&base);
            check(&data);
        }
        let html =
            "<p class=\"calibre\">Il était une fois, dans un pays lointain…</p>\n".repeat(60);
        let compressed = compress_palmdoc(html.as_bytes());
        assert!(compressed.len() < html.len() / 2);
        check(html.as_bytes());
    }
}
