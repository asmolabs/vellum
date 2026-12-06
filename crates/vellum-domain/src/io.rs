//! Bounded reads for untrusted archives (EPUB, CBZ, …): protects against decompression bombs.

use std::io::{self, Read};

/// Maximum decompressed size accepted for a single archive entry.
pub const MAX_ARCHIVE_ENTRY_BYTES: u64 = 128 * 1024 * 1024;

/// `read_to_end` / `read_to_string` variants that fail instead of allocating without bound.
pub trait ReadLimitExt: Read {
    fn read_to_end_limited(&mut self, buf: &mut Vec<u8>) -> io::Result<usize> {
        let n = self.take(MAX_ARCHIVE_ENTRY_BYTES + 1).read_to_end(buf)?;
        if n as u64 > MAX_ARCHIVE_ENTRY_BYTES {
            buf.truncate(buf.len() - n);
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("entrée d'archive trop volumineuse (> {MAX_ARCHIVE_ENTRY_BYTES} octets)"),
            ));
        }
        Ok(n)
    }

    fn read_to_string_limited(&mut self, buf: &mut String) -> io::Result<usize> {
        let mut bytes = Vec::new();
        let n = self.read_to_end_limited(&mut bytes)?;
        let text = String::from_utf8(bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        buf.push_str(&text);
        Ok(n)
    }
}

impl<R: Read + ?Sized> ReadLimitExt for R {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_limited_rejects_oversized_input() {
        let mut small = io::Cursor::new(vec![1u8; 10]);
        let mut buf = Vec::new();
        assert_eq!(small.read_to_end_limited(&mut buf).ok(), Some(10));

        let mut huge = io::repeat(0).take(MAX_ARCHIVE_ENTRY_BYTES + 10);
        let mut buf = Vec::new();
        assert!(huge.read_to_end_limited(&mut buf).is_err());
        assert!(buf.is_empty());
    }
}
