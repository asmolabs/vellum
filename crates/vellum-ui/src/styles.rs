pub const APP_CSS: &str = include_str!("styles.css");

#[cfg(test)]
mod tests {
    use super::APP_CSS;

    fn without_comments(css: &str) -> String {
        let mut out = String::with_capacity(css.len());
        let mut rest = css;
        while let Some(start) = rest.find("/*") {
            out.push_str(&rest[..start]);
            rest = rest[start + 2..]
                .find("*/")
                .map_or("", |end| &rest[start + 2 + end + 2..]);
        }
        out.push_str(rest);
        out
    }

    /// A stray `}` closes `@layer base` early and breaks the cascade.
    #[test]
    fn stylesheet_braces_are_balanced() {
        let css = without_comments(APP_CSS);
        let mut depth = 0i32;
        for ch in css.chars() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    assert!(depth >= 0, "unbalanced closing brace in styles.css");
                }
                _ => {}
            }
        }
        assert_eq!(depth, 0, "unclosed block in styles.css");
    }

    /// `--x: var(--x)` is an invalid cycle: the property silently falls back.
    #[test]
    fn no_custom_property_references_itself() {
        let css = without_comments(APP_CSS);
        for decl in css.split([';', '{', '}']) {
            if let Some((name, value)) = decl.trim().split_once(':') {
                let name = name.trim();
                if name.starts_with("--") {
                    assert!(
                        !value.contains(&format!("var({name})"))
                            && !value.contains(&format!("var({name},")),
                        "{name} references itself"
                    );
                }
            }
        }
    }
}
