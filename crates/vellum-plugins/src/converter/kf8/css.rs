//! CSS reference rewriting (`url(...)`, `@import "..."`) for KF8 flows.

use std::sync::LazyLock;

static RE_URL: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r#"(?i)url\(\s*(?:"([^"]*)"|'([^']*)'|([^)"'\s]*))\s*\)"#).expect("regex")
});
static RE_IMPORT_STRING: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r#"(?i)@import\s+(?:"([^"]*)"|'([^']*)')"#).expect("regex"));

/// Replaces every `url(...)` and `@import "..."` reference for which `map` returns a new URL.
pub fn rewrite_urls(css: &str, map: &mut dyn FnMut(&str) -> Option<String>) -> String {
    let step1 = RE_URL.replace_all(css, |c: &regex::Captures<'_>| {
        let url = c
            .get(1)
            .or_else(|| c.get(2))
            .or_else(|| c.get(3))
            .map_or("", |m| m.as_str());
        match map(url) {
            Some(new) => format!("url({new})"),
            None => c[0].to_string(),
        }
    });
    RE_IMPORT_STRING
        .replace_all(&step1, |c: &regex::Captures<'_>| {
            let url = c.get(1).or_else(|| c.get(2)).map_or("", |m| m.as_str());
            match map(url) {
                Some(new) => format!("@import url({new})"),
                None => c[0].to_string(),
            }
        })
        .into_owned()
}

/// Every URL referenced by a stylesheet.
pub fn collect_urls(css: &str) -> Vec<String> {
    let mut urls = Vec::new();
    rewrite_urls(css, &mut |u| {
        urls.push(u.to_string());
        None
    });
    urls
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rewrite_urls() {
        let css = r#"@import "base.css"; body { background: url( '../img/a b.png' ) } @font-face { src: url(f.ttf) format("truetype") } p { x: url(keep.png) }"#;
        let out = rewrite_urls(css, &mut |u| match u {
            "base.css" => Some("kindle:flow:0001?mime=text/css".into()),
            "../img/a b.png" => Some("kindle:embed:0002?mime=image/png".into()),
            "f.ttf" => Some("kindle:embed:0003".into()),
            _ => None,
        });
        assert_eq!(
            out,
            r#"@import url(kindle:flow:0001?mime=text/css); body { background: url(kindle:embed:0002?mime=image/png) } @font-face { src: url(kindle:embed:0003) format("truetype") } p { x: url(keep.png) }"#
        );
        assert_eq!(collect_urls(css).len(), 4);
    }
}
