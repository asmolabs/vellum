//! Text normalization shared by every fuzzy comparison (titles, authors, device paths).

use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// Removes diacritics so that NFC and NFD spellings (macOS filenames) compare equal:
/// decomposes (NFD), drops combining marks, then folds letters NFD cannot decompose
/// (`ø`, `ł`, `æ`, `œ`, `ß`, …). Case is preserved.
pub fn fold_diacritics(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.nfd().filter(|c| !is_combining_mark(*c)) {
        match c {
            'ø' => out.push('o'),
            'Ø' => out.push('O'),
            'ł' => out.push('l'),
            'Ł' => out.push('L'),
            'đ' => out.push('d'),
            'Đ' => out.push('D'),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'Æ' => out.push_str("AE"),
            'œ' => out.push_str("oe"),
            'Œ' => out.push_str("OE"),
            'þ' => out.push_str("th"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fold_diacritics_nfc_nfd_and_ligatures() {
        let nfc = "García Márquez – Søren Ærø, Łódź, cœur";
        let nfd: String = nfc.nfd().collect();
        assert_eq!(fold_diacritics(nfc), fold_diacritics(&nfd));
        assert_eq!(
            fold_diacritics(nfc),
            "Garcia Marquez – Soren AEro, Lodz, coeur"
        );
    }
}
