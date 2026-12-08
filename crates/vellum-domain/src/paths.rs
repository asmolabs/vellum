//! Safe resolution of library-relative paths coming from untrusted sources (sync deltas, DB rows).

use std::path::{Component, Path, PathBuf};

/// Returns `true` when `relative` is a plain relative path: no root, drive prefix or `..`.
pub fn is_safe_relative_path(relative: &Path) -> bool {
    !relative.as_os_str().is_empty()
        && relative
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// Joins `relative` under `root`, refusing absolute paths and `..` components
/// (a plain `Path::join` with an absolute path silently replaces the root).
pub fn safe_join(root: &Path, relative: &Path) -> Option<PathBuf> {
    is_safe_relative_path(relative).then(|| root.join(relative))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_safe_join_rejects_escapes() {
        let root = Path::new("/lib");
        assert_eq!(
            safe_join(root, Path::new("Author/Book/book.epub")),
            Some(PathBuf::from("/lib/Author/Book/book.epub"))
        );
        assert_eq!(safe_join(root, Path::new("/etc/passwd")), None);
        assert_eq!(safe_join(root, Path::new("../outside.epub")), None);
        assert_eq!(safe_join(root, Path::new("Author/../../x")), None);
        assert_eq!(safe_join(root, Path::new("")), None);
    }
}
