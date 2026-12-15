//! Bounded reads for untrusted archives (EPUB, CBZ, …): protects against decompression bombs.

use std::io::{self, Read};

/// Maximum decompressed size accepted for a single archive entry.
pub const MAX_ARCHIVE_ENTRY_BYTES: u64 = 128 * 1024 * 1024;

/// Maximum stdout/stderr output retained from an external plugin subprocess.
pub const MAX_SUBPROCESS_OUTPUT_BYTES: u64 = 16 * 1024 * 1024;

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
        let text =
            String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        buf.push_str(&text);
        Ok(n)
    }

    /// Reads at most `max_bytes` into `buf` and drains any remaining bytes to `io::sink()`
    /// so a subprocess pipe never deadlocks. Returns `Ok(true)` if the stream exceeded `max_bytes`.
    fn read_bounded_and_drain(&mut self, buf: &mut Vec<u8>, max_bytes: u64) -> io::Result<bool> {
        let mut limited = (&mut *self).take(max_bytes + 1);
        let n = io::copy(&mut limited, buf)?;
        if n > max_bytes {
            buf.truncate(buf.len().saturating_sub((n - max_bytes) as usize));
            let _ = io::copy(&mut *self, &mut io::sink());
            return Ok(true);
        }
        Ok(false)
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

    #[test]
    fn test_read_bounded_and_drain_caps_buffer_and_drains_stream() {
        let mut within_cap = io::Cursor::new(vec![b'a'; 64]);
        let mut buf = Vec::new();
        assert_eq!(
            within_cap.read_bounded_and_drain(&mut buf, 128).ok(),
            Some(false)
        );
        assert_eq!(buf.len(), 64);

        let mut over_cap = io::Cursor::new(vec![b'x'; 250]);
        let mut capped_buf = Vec::new();
        assert_eq!(
            over_cap.read_bounded_and_drain(&mut capped_buf, 100).ok(),
            Some(true)
        );
        assert_eq!(capped_buf.len(), 100);
        assert_eq!(over_cap.position(), 250);
    }
}
