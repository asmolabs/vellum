//! Minimal namespace-free (X)HTML tree: tolerant parsing of EPUB content documents and
//! deterministic serialization (the KF8 skeleton/chunk offsets depend on exact byte lengths).

use super::entities;
use std::fmt::Write as _;
use std::sync::LazyLock;

pub const XHTML_NS: &str = "http://www.w3.org/1999/xhtml";
pub const SVG_NS: &str = "http://www.w3.org/2000/svg";
pub const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const OPS_NS: &str = "http://www.idpf.org/2007/ops";
const MATHML_NS: &str = "http://www.w3.org/1998/Math/MathML";

/// Elements serialized as `<x/>`; every other empty element is written `<x></x>`.
const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Element(Element),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Element {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            ..Self::default()
        }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn set_attr(&mut self, name: &str, value: impl Into<String>) {
        let value = value.into();
        if let Some(slot) = self.attrs.iter_mut().find(|(k, _)| k == name) {
            slot.1 = value;
        } else {
            self.attrs.push((name.to_string(), value));
        }
    }

    pub fn remove_attr(&mut self, name: &str) -> Option<String> {
        let pos = self.attrs.iter().position(|(k, _)| k == name)?;
        Some(self.attrs.remove(pos).1)
    }

    pub fn child_elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|c| match c {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    pub fn find_child_mut(&mut self, name: &str) -> Option<&mut Element> {
        self.children.iter_mut().find_map(|c| match c {
            Node::Element(e) if e.name == name => Some(e),
            _ => None,
        })
    }

    pub fn find_child(&self, name: &str) -> Option<&Element> {
        self.child_elements().find(|e| e.name == name)
    }

    /// Depth-first search (self included).
    pub fn find_descendant(&self, name: &str) -> Option<&Element> {
        if self.name == name {
            return Some(self);
        }
        self.child_elements().find_map(|c| c.find_descendant(name))
    }

    /// Concatenated text content.
    pub fn text_content(&self) -> String {
        let mut s = String::new();
        self.collect_text(&mut s);
        s
    }

    fn collect_text(&self, out: &mut String) {
        for c in &self.children {
            match c {
                Node::Text(t) => out.push_str(t),
                Node::Element(e) => e.collect_text(out),
            }
        }
    }

    /// Visits every element below `self` (pre-order, `self` excluded).
    pub fn walk_mut(&mut self, f: &mut dyn FnMut(&mut Element)) {
        for c in &mut self.children {
            if let Node::Element(e) = c {
                f(e);
                e.walk_mut(f);
            }
        }
    }

    pub fn walk(&self, f: &mut dyn FnMut(&Element)) {
        for e in self.child_elements() {
            f(e);
            e.walk(f);
        }
    }

    /// Recursively removes the elements for which `drop` returns true.
    pub fn retain_elements(&mut self, drop: &dyn Fn(&Element) -> bool) {
        self.children.retain(|c| match c {
            Node::Element(e) => !drop(e),
            Node::Text(_) => true,
        });
        for c in &mut self.children {
            if let Node::Element(e) = c {
                e.retain_elements(drop);
            }
        }
    }
}

/// Merges adjacent text nodes and drops empty ones (recursively).
pub fn merge_text_nodes(el: &mut Element) {
    let mut out: Vec<Node> = Vec::with_capacity(el.children.len());
    for c in std::mem::take(&mut el.children) {
        match c {
            Node::Text(t) if t.is_empty() => {}
            Node::Text(t) => {
                if let Some(Node::Text(prev)) = out.last_mut() {
                    prev.push_str(&t);
                } else {
                    out.push(Node::Text(t));
                }
            }
            Node::Element(mut e) => {
                merge_text_nodes(&mut e);
                out.push(Node::Element(e));
            }
        }
    }
    el.children = out;
}

// ---------------------------------------------------------------------------
// Serialization
// ---------------------------------------------------------------------------

pub fn escape_text(s: &str, out: &mut String) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

pub fn escape_attr(s: &str, out: &mut String) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push_str("&#9;"),
            _ => out.push(ch),
        }
    }
}

pub fn is_void(name: &str) -> bool {
    VOID_ELEMENTS.contains(&name)
}

/// Opening tag (`<p a="b">`), without children.
pub fn open_tag(el: &Element, out: &mut String) {
    out.push('<');
    out.push_str(&el.name);
    for (k, v) in &el.attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        escape_attr(v, out);
        out.push('"');
    }
    out.push('>');
}

pub fn serialize(el: &Element, out: &mut String) {
    if el.children.is_empty() && is_void(&el.name) {
        out.push('<');
        out.push_str(&el.name);
        for (k, v) in &el.attrs {
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            escape_attr(v, out);
            out.push('"');
        }
        out.push_str("/>");
        return;
    }
    open_tag(el, out);
    for c in &el.children {
        match c {
            Node::Text(t) => escape_text(t, out),
            Node::Element(e) => serialize(e, out),
        }
    }
    let _ = write!(out, "</{}>", el.name);
}

pub fn to_string(el: &Element) -> String {
    let mut s = String::new();
    serialize(el, &mut s);
    s
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

/// Decodes a document: UTF-8 (BOM stripped), UTF-16 with BOM, else Windows-1252/Latin-1.
pub fn decode_text(raw: &[u8]) -> String {
    if let Some(rest) = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if raw.len() >= 2 && (raw[..2] == [0xFF, 0xFE] || raw[..2] == [0xFE, 0xFF]) {
        let le = raw[0] == 0xFF;
        let units: Vec<u16> = raw[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        return String::from_utf16_lossy(&units);
    }
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => raw.iter().map(|&b| cp1252(b)).collect(),
    }
}

fn cp1252(b: u8) -> char {
    const HIGH: [u16; 32] = [
        0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160,
        0x2039, 0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013,
        0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
    ];
    if (0x80..0xA0).contains(&b) {
        char::from_u32(u32::from(HIGH[(b - 0x80) as usize])).unwrap_or('\u{FFFD}')
    } else {
        char::from(b)
    }
}

/// Makes markup acceptable to an XML parser: drops the XML declaration (the text is already
/// decoded) and rewrites HTML named entities (`&nbsp;`) and stray `&` as numeric references.
pub fn prepare_xml(text: &str) -> String {
    let mut s = text.trim_start_matches('\u{FEFF}').trim_start();
    if s.starts_with("<?xml") {
        if let Some(end) = s.find("?>") {
            s = &s[end + 2..];
        }
    }
    let without_doctype = strip_doctype(s);
    let mut out = String::with_capacity(s.len() + 64);
    let mut rest = without_doctype.as_ref();
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        let ref_len = after
            .char_indices()
            .take(40)
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '#'))
            .and_then(|(i, c)| (c == ';' && i > 0).then_some(i));
        if let Some(len) = ref_len {
            let name = &after[..len];
            if let Some(num) = name.strip_prefix('#') {
                let valid = if let Some(hex) = num.strip_prefix(['x', 'X']) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    num.parse::<u32>().ok()
                }
                .and_then(char::from_u32)
                .is_some_and(is_xml_char);
                if valid {
                    let _ = write!(out, "&{name};");
                } else {
                    out.push_str("&#xFFFD;");
                }
            } else if matches!(name, "amp" | "lt" | "gt" | "quot" | "apos") {
                let _ = write!(out, "&{name};");
            } else if let Some(ch) = entities::lookup(name) {
                let _ = write!(out, "&#{};", ch as u32);
            } else {
                let _ = write!(out, "&amp;{name};");
            }
            rest = &after[len + 1..];
        } else {
            out.push_str("&amp;");
            rest = after;
        }
    }
    out.push_str(rest);
    // Characters forbidden by XML 1.0 (control characters) make the whole parse fail
    if out.chars().any(|c| !is_xml_char(c)) {
        out = out.chars().filter(|&c| is_xml_char(c)).collect();
    }
    out
}

/// Removes the document type declaration, internal subset included. Named HTML entities are
/// rewritten as numeric references by [`prepare_xml`], so the DTD is useless, and custom entities
/// declared there could expand exponentially ("billion laughs") once parsed.
fn strip_doctype(s: &str) -> std::borrow::Cow<'_, str> {
    let bytes = s.as_bytes();
    let Some(start) = find_ascii_ci(bytes, b"<!DOCTYPE") else {
        return s.into();
    };
    // Only a prolog DOCTYPE (no element before it)
    if bytes[..start]
        .windows(2)
        .any(|w| w[0] == b'<' && w[1].is_ascii_alphabetic())
    {
        return s.into();
    }
    let mut quote = 0u8;
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate().skip(start + 9) {
        if quote != 0 {
            if b == quote {
                quote = 0;
            }
            continue;
        }
        match b {
            b'"' | b'\'' => quote = b,
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            b'>' if depth == 0 => {
                // `start` and `i` are ASCII positions, hence char boundaries
                return format!("{}{}", &s[..start], &s[i + 1..]).into();
            }
            _ => {}
        }
    }
    // Unterminated declaration: drop everything from it (the parse would fail anyway)
    s[..start].to_string().into()
}

fn find_ascii_ci(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
}

fn is_xml_char(c: char) -> bool {
    matches!(c, '\u{9}' | '\u{A}' | '\u{D}' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

pub fn parse_xml_document(text: &str) -> Result<roxmltree::Document<'_>, roxmltree::Error> {
    roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            // `prepare_xml` already removed the DOCTYPE: any DTD left is rejected (no entity
            // expansion on untrusted input)
            allow_dtd: false,
            ..roxmltree::ParsingOptions::default()
        },
    )
}

/// Parses an XHTML content document into a normalized `html > (head, body)` tree.
/// Never fails: malformed markup goes through an HTML5 sanitizer, then a plain-text fallback.
pub fn parse_document(raw: &[u8]) -> Element {
    let text = prepare_xml(&decode_text(raw));
    if let Ok(doc) = parse_xml_document(&text) {
        if let Some(el) = convert_element(doc.root_element(), 0) {
            return normalize_document(el);
        }
    }
    tracing::debug!("XHTML invalide, reprise via ammonia");
    parse_html_fallback(&decode_text(raw))
}

/// Maximum element nesting kept (deeper markup is flattened to its text: bounded recursion).
const MAX_DEPTH: usize = 200;

fn convert_element(node: roxmltree::Node<'_, '_>, depth: usize) -> Option<Element> {
    let tag = node.tag_name();
    let ns = tag.namespace().unwrap_or("");
    let local = tag.name();
    let in_svg = ns == SVG_NS;
    if ns == OPS_NS || (!ns.is_empty() && ![XHTML_NS, SVG_NS, MATHML_NS].contains(&ns)) {
        return None;
    }
    let mut el = Element::new(&if in_svg {
        local.to_string()
    } else {
        local.to_ascii_lowercase()
    });
    for a in node.attributes() {
        let ans = a.namespace().unwrap_or("");
        let name = a.name();
        let key = match ans {
            "" => name.to_string(),
            XLINK_NS => format!("xlink:{name}"),
            XML_NS if name == "lang" && !in_svg => "lang".to_string(),
            XML_NS => format!("xml:{name}"),
            _ => continue,
        };
        if el.attr(&key).is_none() {
            el.attrs.push((key, a.value().to_string()));
        }
    }
    if local == "math" && ns == MATHML_NS {
        el.set_attr("xmlns", MATHML_NS);
    }
    if depth >= MAX_DEPTH {
        let text: String = node
            .descendants()
            .filter(roxmltree::Node::is_text)
            .filter_map(|t| t.text())
            .collect();
        push_text(&mut el.children, &text);
    } else {
        convert_children(node, &mut el.children, depth + 1);
    }
    Some(el)
}

/// Converts the children of `node` into `out`. Elements of unknown namespaces (`<o:p>`…) are
/// unwrapped, `<epub:switch>` keeps its `<epub:default>` fallback.
fn convert_children(node: roxmltree::Node<'_, '_>, out: &mut Vec<Node>, depth: usize) {
    for child in node.children() {
        if child.is_text() {
            if let Some(t) = child.text() {
                push_text(out, t);
            }
            continue;
        }
        if !child.is_element() {
            continue;
        }
        let ns = child.tag_name().namespace().unwrap_or("");
        if ns.is_empty() || [XHTML_NS, SVG_NS, MATHML_NS].contains(&ns) {
            if let Some(e) = convert_element(child, depth) {
                out.push(Node::Element(e));
            }
        } else if depth < MAX_DEPTH {
            let source = if ns == OPS_NS && child.tag_name().name() == "switch" {
                child
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "default")
            } else {
                Some(child)
            };
            if let Some(src) = source {
                convert_children(src, out, depth + 1);
            }
        }
    }
}

fn push_text(children: &mut Vec<Node>, t: &str) {
    if let Some(Node::Text(prev)) = children.last_mut() {
        prev.push_str(t);
    } else {
        children.push(Node::Text(t.to_string()));
    }
}

/// Guarantees an `html` root with exactly one `head` (first) and one `body`.
pub fn normalize_document(root: Element) -> Element {
    let mut html = Element::new("html");
    let mut head = Element::new("head");
    let mut body = Element::new("body");
    if root.name == "html" {
        for k in ["lang", "dir", "class", "style"] {
            if let Some(v) = root.attr(k) {
                html.set_attr(k, v);
            }
        }
        for c in root.children {
            match c {
                Node::Element(e) if e.name == "head" => head.children.extend(e.children),
                Node::Element(e) if e.name == "body" => {
                    body.attrs = e.attrs;
                    body.children.extend(e.children);
                }
                Node::Element(e) => body.children.push(Node::Element(e)),
                Node::Text(t) if !t.trim().is_empty() => body.children.push(Node::Text(t)),
                Node::Text(_) => {}
            }
        }
    } else {
        body.children.push(Node::Element(root));
    }
    html.children.push(Node::Element(head));
    html.children.push(Node::Text("\n".to_string()));
    html.children.push(Node::Element(body));
    html
}

static RE_TITLE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?is)<title[^>]*>(.*?)</title>").expect("regex"));
static RE_LINK: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?is)<link\b[^>]*>").expect("regex"));
static RE_HREF: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r#"(?is)\bhref\s*=\s*(?:"([^"]*)"|'([^']*)')"#).expect("regex")
});
static RE_STYLE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?is)<style[^>]*>(.*?)</style>").expect("regex"));
static RE_BODY: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?is)<body[^>]*>(.*?)(?:</body>|$)").expect("regex"));
static RE_TAGS: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?s)<[^>]*>").expect("regex"));

/// Malformed documents: keep head stylesheets, clean the body with `ammonia` (html5ever),
/// convert the result to XHTML and parse it again; last resort is plain text paragraphs.
fn parse_html_fallback(text: &str) -> Element {
    let title = RE_TITLE
        .captures(text)
        .map(|c| RE_TAGS.replace_all(&c[1], "").trim().to_string())
        .unwrap_or_default();
    let mut head = Element::new("head");
    if !title.is_empty() {
        let mut t = Element::new("title");
        t.children.push(Node::Text(decode_entities_lossy(&title)));
        head.children.push(Node::Element(t));
    }
    for m in RE_LINK.find_iter(text) {
        let tag = m.as_str();
        if !tag.to_ascii_lowercase().contains("stylesheet") {
            continue;
        }
        if let Some(c) = RE_HREF.captures(tag) {
            let href = c.get(1).or_else(|| c.get(2)).map_or("", |m| m.as_str());
            let mut link = Element::new("link");
            link.set_attr("rel", "stylesheet");
            link.set_attr("type", "text/css");
            link.set_attr("href", decode_entities_lossy(href));
            head.children.push(Node::Element(link));
        }
    }
    for c in RE_STYLE.captures_iter(text) {
        let mut style = Element::new("style");
        style.set_attr("type", "text/css");
        style.children.push(Node::Text(c[1].to_string()));
        head.children.push(Node::Element(style));
    }
    let body_html = RE_BODY
        .captures(text)
        .map_or_else(|| text.to_string(), |c| c[1].to_string());

    let cleaned = ammonia::Builder::default()
        .add_tags(["section", "article", "main", "big", "font", "aside", "nav"])
        .add_generic_attributes(["id", "class", "style", "lang", "dir", "title", "align"])
        .add_tag_attributes("a", ["name"])
        .add_tag_attributes("img", ["src", "alt", "width", "height"])
        .link_rel(None)
        .clean(&body_html)
        .to_string();
    let xhtml = format!("<body>{}</body>", close_void_tags(&cleaned));
    let body = parse_xml_document(&prepare_xml(&xhtml))
        .ok()
        .and_then(|doc| convert_element(doc.root_element(), 0))
        .unwrap_or_else(|| {
            let mut body = Element::new("body");
            let plain = decode_entities_lossy(&RE_TAGS.replace_all(&body_html, "\n"));
            for para in plain.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
                let mut p = Element::new("p");
                p.children.push(Node::Text(para.to_string()));
                body.children.push(Node::Element(p));
                body.children.push(Node::Text("\n".to_string()));
            }
            body
        });
    let mut html = Element::new("html");
    html.children.push(Node::Element(head));
    html.children.push(Node::Element(body));
    normalize_document(html)
}

/// Resolves entities of a text fragment (used on regex-extracted fallback snippets).
fn decode_entities_lossy(s: &str) -> String {
    let wrapped = format!("<x>{}</x>", prepare_xml(&s.replace('<', "&lt;")));
    parse_xml_document(&wrapped).ok().map_or_else(
        || s.to_string(),
        |d| d.root_element().text().unwrap_or("").to_string(),
    )
}

/// `<br>` → `<br/>` for HTML void elements (attribute values may contain `>`).
fn close_void_tags(html: &str) -> String {
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len() + 32);
    let mut i = 0;
    let mut last = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let name_end = bytes[i + 1..]
            .iter()
            .position(|b| !b.is_ascii_alphanumeric())
            .map_or(bytes.len(), |p| i + 1 + p);
        let name = html[i + 1..name_end].to_ascii_lowercase();
        // Find the end of the tag, honouring quotes
        let mut j = name_end;
        let mut quote = 0u8;
        while j < bytes.len() {
            let b = bytes[j];
            if quote != 0 {
                if b == quote {
                    quote = 0;
                }
            } else if b == b'"' || b == b'\'' {
                quote = b;
            } else if b == b'>' {
                break;
            }
            j += 1;
        }
        if j >= bytes.len() {
            break;
        }
        if is_void(&name) && bytes[j - 1] != b'/' {
            out.push_str(&html[last..j]);
            out.push_str("/>");
            last = j + 1;
        }
        i = j + 1;
    }
    out.push_str(&html[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_prepare_xml_entities() {
        assert_eq!(
            prepare_xml("<p>a&nbsp;b &amp; c &eacute; & d &bogus; &#233;</p>"),
            "<p>a&#160;b &amp; c &#233; &amp; d &amp;bogus; &#233;</p>"
        );
        assert_eq!(
            prepare_xml("<?xml version='1.0' encoding='iso-8859-1'?><a/>"),
            "<a/>"
        );
    }

    #[test]
    fn test_parse_and_serialize() {
        let raw = br#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="fr">
<head><title>T&eacute;st</title></head>
<body><p epub:type="x" class="a">Caf&eacute;&nbsp;! <br/><span></span></p><!-- c --></body></html>"#;
        let doc = parse_document(raw);
        assert_eq!(doc.attr("lang"), Some("fr"));
        let body = doc.find_child("body").expect("body");
        assert_eq!(
            to_string(body),
            "<body><p class=\"a\">Café\u{a0}! <br/><span></span></p></body>"
        );
        assert_eq!(doc.find_child("head").expect("head").text_content(), "Tést");
    }

    #[test]
    fn test_malformed_html_fallback() {
        let raw = b"<html><head><title>X</title><link rel=\"stylesheet\" href=\"a.css\"></head><body><p>Un<br>deux<p>trois &nbsp; <img src=\"i.jpg\"></body></html>";
        let doc = parse_document(raw);
        let head = doc.find_child("head").expect("head");
        assert!(head.find_child("link").is_some());
        let body = to_string(doc.find_child("body").expect("body"));
        assert!(body.contains("<br/>"), "{body}");
        assert!(body.contains("trois"), "{body}");
        assert!(body.contains("<img src=\"i.jpg\""), "{body}");
    }

    #[test]
    fn test_deep_nesting_and_foreign_namespaces() {
        let mut raw = String::from(
            "<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:o=\"urn:office\"><body>",
        );
        raw.push_str(&"<div>".repeat(5000));
        raw.push_str("fond");
        raw.push_str(&"</div>".repeat(5000));
        raw.push_str("<p>a<o:p>b</o:p>c</p></body></html>");
        let doc = parse_document(raw.as_bytes());
        let out = to_string(&doc);
        assert!(out.contains("fond"));
        assert!(
            out.contains("<p>abc</p>"),
            "unknown namespaces are unwrapped"
        );
    }

    #[test]
    fn test_decode_text_cp1252() {
        assert_eq!(decode_text(b"caf\xe9 \x80"), "café €");
    }
}
