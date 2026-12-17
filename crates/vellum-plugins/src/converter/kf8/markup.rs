//! EPUB → KF8 markup: resource links (`kindle:embed`), stylesheet flows (`kindle:flow`),
//! internal links (`kindle:pos:fid:XXXX:off:YYYYYYYYYY`), `aid` attributes and the
//! skeleton/chunk split (same approach as kindlegen and Calibre's `writer8`).

use super::css;
use super::epub::{resolve_href, EpubBook, TocEntry};
use super::html::{self, Element, Node, SVG_NS, XHTML_NS, XLINK_NS};
use super::images::{make_thumbnail, prepare_image};
use super::index::{ChunkEntry, GuideEntry, NcxEntry, SkelEntry};
use super::utils::{to_base32, to_ref, utf8_floor};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, Write};
use std::sync::LazyLock;

/// Maximum size of a chunk (fragment) of markup.
pub const CHUNK_SIZE: usize = 8192;
const PLACEHOLDER_PREFIX: &str = "kindle:pos:fid:0000:off:";
/// Maximum `@import` nesting followed between stylesheets (bounded recursion: a hostile EPUB
/// could chain thousands of them and overflow the stack).
const MAX_CSS_IMPORT_DEPTH: usize = 16;
/// Maximum number of table of contents entries kept (the NCX/TBS builders are quadratic).
const MAX_TOC_ENTRIES: usize = 10_000;

/// Tags to which kindlegen adds an `aid` attribute.
const AID_ABLE_TAGS: &[&str] = &[
    "a",
    "abbr",
    "address",
    "article",
    "aside",
    "audio",
    "b",
    "bdo",
    "blockquote",
    "body",
    "button",
    "cite",
    "code",
    "dd",
    "del",
    "details",
    "dfn",
    "div",
    "dl",
    "dt",
    "em",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "i",
    "ins",
    "kbd",
    "label",
    "legend",
    "li",
    "map",
    "mark",
    "meter",
    "nav",
    "ol",
    "output",
    "p",
    "pre",
    "progress",
    "q",
    "rp",
    "rt",
    "samp",
    "section",
    "select",
    "small",
    "span",
    "strong",
    "sub",
    "summary",
    "sup",
    "textarea",
    "time",
    "ul",
    "var",
    "video",
];

/// Everything the container writer needs.
pub struct Kf8Content {
    /// Flow 0 is the text (skeletons + chunks), the others CSS and SVG.
    pub flows: Vec<Vec<u8>>,
    pub skel_table: Vec<SkelEntry>,
    pub chunk_table: Vec<ChunkEntry>,
    pub ncx: Vec<NcxEntry>,
    pub guide: Vec<GuideEntry>,
    /// Offset (in the rebuilt text) of the "start reading" location.
    pub start_offset: Option<usize>,
    /// Image and font records, in order (`kindle:embed:0001` is the first).
    pub resources: Vec<Vec<u8>>,
    pub cover_offset: Option<usize>,
    pub thumbnail_offset: Option<usize>,
    pub has_fonts: bool,
}

struct Builder<'a, R: Read + Seek> {
    book: &'a mut EpubBook<R>,
    spine: HashSet<String>,
    flows: Vec<Vec<u8>>,
    sheet_flows: HashMap<String, usize>,
    inline_flows: HashMap<String, usize>,
    svg_file_flows: HashMap<String, usize>,
    resources: Vec<Vec<u8>>,
    image_map: HashMap<String, (usize, &'static str)>,
    font_map: HashMap<String, usize>,
    failed: HashSet<String>,
    has_fonts: bool,
    link_map: HashMap<String, (String, Option<String>)>,
    link_count: u64,
    id_map: HashMap<(String, String), String>,
    cid_count: usize,
    css_depth: usize,
}

pub fn build<R: Read + Seek>(book: &mut EpubBook<R>) -> Kf8Content {
    let spine_paths = book.spine.clone();
    let mut b = Builder {
        spine: spine_paths.iter().cloned().collect(),
        book,
        flows: vec![Vec::new()],
        sheet_flows: HashMap::new(),
        inline_flows: HashMap::new(),
        svg_file_flows: HashMap::new(),
        resources: Vec::new(),
        image_map: HashMap::new(),
        font_map: HashMap::new(),
        failed: HashSet::new(),
        has_fonts: false,
        link_map: HashMap::new(),
        link_count: 0,
        id_map: HashMap::new(),
        cid_count: 0,
        css_depth: 0,
    };

    // Cover first, immediately followed by its thumbnail (like kindlegen)
    let mut cover_offset = None;
    let mut thumbnail_offset = None;
    if let Some(cover) = b.book.cover_image.clone() {
        if b.image_ref(&cover).is_some() {
            cover_offset = Some(b.resources.len() - 1);
            let raw = b.book.read(&cover);
            if let Some(thumb) = raw.as_deref().and_then(make_thumbnail) {
                b.resources.push(thumb);
                thumbnail_offset = Some(b.resources.len() - 1);
            }
        }
    }

    // Parse and transform every spine document
    let mut docs = Vec::new();
    for (i, path) in spine_paths.iter().enumerate() {
        let Some(raw) = b.book.read(path) else {
            tracing::warn!("Document du spine introuvable : {path}");
            continue;
        };
        let mut root = html::parse_document(&raw);
        b.transform_document(path, &mut root);
        b.insert_aids(i, path, &mut root);
        docs.push((path.clone(), root));
    }
    if docs.is_empty() {
        let mut root = html::normalize_document(Element::new("html"));
        let path = "vellum-empty.xhtml".to_string();
        b.transform_document(&path, &mut root);
        b.insert_aids(0, &path, &mut root);
        docs.push((path, root));
    }

    // Skeletons and chunks
    let skeletons: Vec<Skeleton> = docs
        .into_iter()
        .enumerate()
        .map(|(i, (_, root))| Skeleton::new(i, root))
        .collect();
    let (skel_table, chunk_table) = create_tables(&skeletons);
    let raw_text: Vec<u8> = skeletons.iter().flat_map(Skeleton::raw_text).collect();
    let rebuilt: Vec<u8> = skeletons.iter().flat_map(Skeleton::rebuild).collect();
    let aid_offsets = aid_offset_map(&rebuilt, &chunk_table);

    // Resolve internal link placeholders
    let placeholder_targets: HashMap<String, (usize, usize)> = b
        .link_map
        .iter()
        .filter_map(|(ph, (path, frag))| {
            let aid = frag
                .as_ref()
                .and_then(|f| b.id_map.get(&(path.clone(), f.clone())))
                .or_else(|| b.id_map.get(&(path.clone(), String::new())))?;
            let (pos, fid, _) = aid_offsets.get(aid)?;
            Some((ph.clone(), (*pos, *fid)))
        })
        .collect();
    let text = replace_placeholders(&raw_text, &placeholder_targets);
    let text_len = text.len();
    b.flows[0] = text;

    let locate = |path: &str, frag: Option<&str>| -> Option<(usize, usize, usize)> {
        let aid = frag
            .and_then(|f| b.id_map.get(&(path.to_string(), f.to_string())))
            .or_else(|| b.id_map.get(&(path.to_string(), String::new())))?;
        aid_offsets.get(aid).copied()
    };

    // NCX
    let ncx = build_ncx(&b.book.toc, &locate, &chunk_table, text_len);

    // Guide
    let mut start_offset = None;
    let mut guide = Vec::new();
    for r in &b.book.guide {
        let Some((pos, fid, offset)) = locate(&r.path, r.fragment.as_deref()) else {
            continue;
        };
        let kind = r.kind.to_lowercase();
        if matches!(kind.as_str(), "start" | "other.start" | "text")
            || r.title.eq_ignore_ascii_case("start")
        {
            start_offset = Some(offset);
        }
        guide.push(GuideEntry {
            kind: r.kind.clone(),
            title: if r.title.trim().is_empty() {
                "Unknown".to_string()
            } else {
                r.title.clone()
            },
            pos_fid: (pos, fid),
        });
    }
    guide.sort_by(|a, b| a.kind.cmp(&b.kind));

    Kf8Content {
        flows: b.flows,
        skel_table,
        chunk_table,
        ncx,
        guide,
        start_offset,
        resources: b.resources,
        cover_offset,
        thumbnail_offset,
        has_fonts: b.has_fonts,
    }
}

impl<R: Read + Seek> Builder<'_, R> {
    // ---- resources ------------------------------------------------------

    /// `kindle:embed:XXXX?mime=...` for a raster image, adding its record on first use.
    fn image_ref(&mut self, path: &str) -> Option<String> {
        if let Some((idx, mime)) = self.image_map.get(path) {
            return Some(format!("kindle:embed:{}?mime={mime}", to_ref(*idx)));
        }
        if self.failed.contains(path) {
            return None;
        }
        let prepared = self.book.read(path).and_then(|raw| prepare_image(&raw));
        let Some(img) = prepared else {
            tracing::warn!("Image ignorée (illisible ou absente) : {path}");
            self.failed.insert(path.to_string());
            return None;
        };
        self.resources.push(img.data);
        let idx = self.resources.len();
        let mime = img.kind.mime();
        self.image_map.insert(path.to_string(), (idx, mime));
        Some(format!("kindle:embed:{}?mime={mime}", to_ref(idx)))
    }

    /// `kindle:embed:XXXX` for a TrueType/OpenType font (zlib-compressed FONT record).
    fn font_ref(&mut self, path: &str) -> Option<String> {
        if let Some(idx) = self.font_map.get(path) {
            return Some(format!("kindle:embed:{}", to_ref(*idx)));
        }
        if self.failed.contains(path) || self.book.encrypted.iter().any(|p| p == path) {
            return None;
        }
        let data = self.book.read(path).filter(|d| {
            d.starts_with(&[0, 1, 0, 0])
                || d.starts_with(b"true")
                || d.starts_with(b"OTTO")
                || d.starts_with(b"ttcf")
        });
        let Some(data) = data else {
            self.failed.insert(path.to_string());
            return None;
        };
        let record = font_record(&data)?;
        self.resources.push(record);
        let idx = self.resources.len();
        self.font_map.insert(path.to_string(), idx);
        self.has_fonts = true;
        Some(format!("kindle:embed:{}", to_ref(idx)))
    }

    fn css_url(&mut self, base_file: &str, url: &str) -> Option<String> {
        let (path, _) = resolve_href(base_file, url)?;
        if self.is_css(&path) {
            return self
                .sheet_flow(&path)
                .map(|i| format!("kindle:flow:{}?mime=text/css", to_ref(i)));
        }
        if has_extension(&path, &["ttf", "otf"]) {
            return self.font_ref(&path);
        }
        let is_image =
            self.book.item_by_path(&path).is_some_and(|i| {
                i.media_type.starts_with("image/") && i.media_type != "image/svg+xml"
            }) || has_extension(&path, &["jpg", "jpeg", "png", "gif", "webp"]);
        if is_image {
            return self.image_ref(&path);
        }
        None
    }

    fn is_css(&self, path: &str) -> bool {
        match self.book.item_by_path(path) {
            Some(item) => item.media_type == "text/css",
            None => has_extension(path, &["css"]),
        }
    }

    /// Flow index of a stylesheet file (its own references rewritten).
    fn sheet_flow(&mut self, path: &str) -> Option<usize> {
        if let Some(i) = self.sheet_flows.get(path) {
            return Some(*i);
        }
        if self.css_depth >= MAX_CSS_IMPORT_DEPTH {
            tracing::warn!("Feuille de style ignorée (trop d'@import imbriqués) : {path}");
            return None;
        }
        let raw = self.book.read(path)?;
        let idx = self.flows.len();
        self.flows.push(Vec::new());
        self.sheet_flows.insert(path.to_string(), idx);
        let text = html::decode_text(&raw);
        let base = path.to_string();
        self.css_depth += 1;
        let css = css::rewrite_urls(&text, &mut |u| self.css_url(&base, u));
        self.css_depth -= 1;
        self.flows[idx] = css.into_bytes();
        Some(idx)
    }

    fn inline_flow(&mut self, doc_path: &str, css_text: &str) -> usize {
        let css = css::rewrite_urls(css_text, &mut |u| self.css_url(doc_path, u));
        if let Some(i) = self.inline_flows.get(&css) {
            return *i;
        }
        let idx = self.flows.len();
        self.flows.push(css.clone().into_bytes());
        self.inline_flows.insert(css, idx);
        idx
    }

    fn svg_file_flow(&mut self, path: &str) -> Option<usize> {
        if let Some(i) = self.svg_file_flows.get(path) {
            return Some(*i);
        }
        let raw = self.book.read(path)?;
        let text = html::prepare_xml(&html::decode_text(&raw));
        let mut svg = {
            let doc = html::parse_xml_document(&text).ok()?;
            let root = doc.root_element();
            if root.tag_name().name() != "svg" {
                return None;
            }
            let wrapped = html::parse_document(text.as_bytes());
            wrapped
                .find_child("body")
                .and_then(|b| b.find_descendant("svg"))
                .cloned()?
        };
        self.rewrite_svg_images(path, &mut svg);
        let idx = self.flows.len();
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        out.push_str(&svg_to_string(svg));
        self.flows.push(out.into_bytes());
        self.svg_file_flows.insert(path.to_string(), idx);
        Some(idx)
    }

    fn rewrite_svg_images(&mut self, base_file: &str, svg: &mut Element) {
        let mut targets = Vec::new();
        svg.walk(&mut |e| {
            if e.name == "image" {
                if let Some(h) = e.attr("xlink:href").or_else(|| e.attr("href")) {
                    targets.push(h.to_string());
                }
            }
        });
        let mut refs = HashMap::new();
        for t in targets {
            if let Some((p, _)) = resolve_href(base_file, &t) {
                if let Some(r) = self.image_ref(&p) {
                    refs.insert(t, r);
                }
            }
        }
        svg.walk_mut(&mut |e| {
            if e.name == "image" {
                for key in ["xlink:href", "href"] {
                    if let Some(new) = e.attr(key).and_then(|h| refs.get(h)).cloned() {
                        e.set_attr(key, new);
                    }
                }
            }
        });
    }

    // ---- documents ------------------------------------------------------

    fn transform_document(&mut self, path: &str, root: &mut Element) {
        // Drop previous [ac]id attributes and duplicate anchors (the Kindle mishandles them)
        let mut seen = HashSet::new();
        root.walk_mut(&mut |e| {
            e.remove_attr("aid");
            e.remove_attr("cid");
            for key in ["id", "name"] {
                if let Some(v) = e.attr(key).map(str::to_string) {
                    if !seen.insert(v) {
                        e.remove_attr(key);
                    }
                }
            }
        });
        root.retain_elements(&|e| e.name == "script" || e.name == "noscript");

        // Head: title + stylesheets only
        if let Some(head) = root.find_child_mut("head") {
            let old = std::mem::take(&mut head.children);
            for c in old {
                if let Node::Element(e) = c {
                    match e.name.as_str() {
                        "title" => {
                            let mut t = Element::new("title");
                            t.children.push(Node::Text(e.text_content()));
                            head.children.push(Node::Element(t));
                        }
                        "link" | "style" => head.children.push(Node::Element(e)),
                        _ => {}
                    }
                }
            }
        }
        self.transform_children(path, root);

        // A body without any element would yield no chunk: give it an empty paragraph
        if let Some(body) = root.find_child_mut("body") {
            let has_content = body.children.iter().any(|c| match c {
                Node::Element(_) => true,
                Node::Text(t) => !t.trim().is_empty(),
            });
            if !has_content {
                body.children.clear();
                body.children.push(Node::Element(Element::new("p")));
            }
        }
        root.children.push(Node::Text("\n".to_string()));
        html::merge_text_nodes(root);
    }

    fn transform_children(&mut self, path: &str, el: &mut Element) {
        let children = std::mem::take(&mut el.children);
        let mut out = Vec::with_capacity(children.len());
        for c in children {
            let Node::Element(mut e) = c else {
                out.push(c);
                continue;
            };
            match e.name.as_str() {
                "svg" => {
                    self.rewrite_svg_images(path, &mut e);
                    let idx = self.flows.len();
                    self.flows.push(svg_to_string(e).into_bytes());
                    let mut img = Element::new("img");
                    img.set_attr(
                        "src",
                        format!("kindle:flow:{}?mime=image/svg+xml", to_ref(idx)),
                    );
                    out.push(Node::Element(img));
                    continue;
                }
                "style" => {
                    let text = e.text_content();
                    if text.trim().is_empty() {
                        continue;
                    }
                    let idx = self.inline_flow(path, &text);
                    out.push(Node::Element(stylesheet_link(idx)));
                    continue;
                }
                "link" => {
                    let is_sheet = e.attr("rel").is_some_and(|r| {
                        r.to_lowercase()
                            .split_whitespace()
                            .any(|x| x == "stylesheet")
                    });
                    let css_type = e
                        .attr("type")
                        .is_none_or(|t| t.to_lowercase().contains("css"));
                    let flow = if is_sheet && css_type {
                        e.attr("href")
                            .and_then(|h| resolve_href(path, h))
                            .filter(|(p, _)| self.is_css(p))
                            .and_then(|(p, _)| self.sheet_flow(&p))
                    } else {
                        None
                    };
                    if let Some(idx) = flow {
                        out.push(Node::Element(stylesheet_link(idx)));
                    }
                    continue;
                }
                "img" => {
                    if let Some(src) = e.attr("src").map(str::to_string) {
                        if let Some((p, _)) = resolve_href(path, &src) {
                            let is_svg = has_extension(&p, &["svg"])
                                || self
                                    .book
                                    .item_by_path(&p)
                                    .is_some_and(|i| i.media_type == "image/svg+xml");
                            let new = if is_svg {
                                self.svg_file_flow(&p).map(|i| {
                                    format!("kindle:flow:{}?mime=image/svg+xml", to_ref(i))
                                })
                            } else {
                                self.image_ref(&p)
                            };
                            if let Some(new) = new {
                                e.set_attr("src", new);
                            }
                        }
                    }
                }
                "a" => {
                    if let Some(href) = e.attr("href").map(str::to_string) {
                        self.link_count += 1;
                        if let Some((p, frag)) = resolve_href(path, &href) {
                            if self.spine.contains(&p) {
                                let ph = format!(
                                    "{PLACEHOLDER_PREFIX}{}",
                                    to_base32(self.link_count, 10)
                                );
                                self.link_map.insert(ph.clone(), (p, frag));
                                e.set_attr("href", ph);
                            }
                        }
                    }
                }
                _ => {}
            }
            self.transform_children(path, &mut e);
            out.push(Node::Element(e));
        }
        el.children = out;
    }

    fn insert_aids(&mut self, file_index: usize, path: &str, root: &mut Element) {
        let mut state = AidState {
            id_map: &mut self.id_map,
            path,
            base: file_index as u64 * 1_000_000,
            next: 0,
            cid: &mut self.cid_count,
        };
        state.visit(root, false);
    }
}

/// `aid` numbering of one document (`file index × 10⁶ + n`, base 32) and `cid` for tables.
struct AidState<'a> {
    id_map: &'a mut HashMap<(String, String), String>,
    path: &'a str,
    base: u64,
    next: u64,
    cid: &'a mut usize,
}

impl AidState<'_> {
    fn visit(&mut self, el: &mut Element, in_table: bool) {
        for c in &mut el.children {
            let Node::Element(e) = c else { continue };
            if e.name == "a" && e.attr("id").is_none() {
                if let Some(n) = e.attr("name").map(str::to_string) {
                    e.set_attr("id", n);
                }
            }
            let id = e.attr("id").map(str::to_string);
            let is_table = e.name == "table" || in_table;
            if id.is_some() || AID_ABLE_TAGS.contains(&e.name.as_str()) {
                if is_table {
                    // The Kindle renderer chokes on large tables carrying aids
                    if let Some(id) = id.filter(|s| !s.is_empty()) {
                        *self.cid += 1;
                        let val = format!("c{}", self.cid);
                        self.id_map.insert((self.path.to_string(), id), val.clone());
                        e.set_attr("cid", val);
                    }
                } else {
                    let aid = to_base32(self.base + self.next, 0);
                    e.set_attr("aid", aid.clone());
                    if e.name == "body" {
                        self.id_map
                            .insert((self.path.to_string(), String::new()), aid.clone());
                    }
                    if let Some(id) = id {
                        self.id_map.insert((self.path.to_string(), id), aid);
                    }
                    self.next += 1;
                }
            }
            self.visit(e, is_table);
        }
    }
}

fn has_extension(path: &str, exts: &[&str]) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

fn stylesheet_link(flow: usize) -> Element {
    let mut link = Element::new("link");
    link.set_attr("type", "text/css");
    link.set_attr("rel", "stylesheet");
    link.set_attr(
        "href",
        format!("kindle:flow:{}?mime=text/css", to_ref(flow)),
    );
    link
}

/// Standalone SVG markup with its namespace declarations.
fn svg_to_string(mut svg: Element) -> String {
    svg.remove_attr("xmlns");
    svg.remove_attr("xmlns:xlink");
    let mut uses_xlink = false;
    svg.walk(&mut |e| uses_xlink |= e.attrs.iter().any(|(k, _)| k.starts_with("xlink:")));
    uses_xlink |= svg.attrs.iter().any(|(k, _)| k.starts_with("xlink:"));
    let mut attrs = vec![("xmlns".to_string(), SVG_NS.to_string())];
    if uses_xlink {
        attrs.push(("xmlns:xlink".to_string(), XLINK_NS.to_string()));
    }
    attrs.append(&mut svg.attrs);
    svg.attrs = attrs;
    html::to_string(&svg)
}

/// FONT record: header + zlib-compressed TrueType/OpenType data (no obfuscation).
fn font_record(data: &[u8]) -> Option<Vec<u8>> {
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    enc.write_all(data).ok()?;
    let compressed = enc.finish().ok()?;
    let mut rec = b"FONT".to_vec();
    for v in [data.len() as u32, 0b1, 24, 0, 24] {
        rec.extend_from_slice(&v.to_be_bytes());
    }
    rec.extend(compressed);
    Some(rec)
}

// ---------------------------------------------------------------------------
// Chunker
// ---------------------------------------------------------------------------

struct Chunk {
    raw: Vec<u8>,
    selector: String,
    starts_tags: Vec<String>,
    ends_tags: Vec<String>,
    insert_pos: usize,
}

/// What precedes a text node while stepping into a tag (decides whether it stays in the skeleton).
#[derive(PartialEq)]
enum Prev {
    Start,
    Removed,
    Stepped,
}

struct Chunker {
    chunks: Vec<Chunk>,
    selector: String,
}

fn selector(kind: char, aid: &str) -> String {
    format!("{kind}-//*[@aid='{aid}']")
}

impl Chunker {
    fn push(&mut self, raw: Vec<u8>) {
        self.chunks.push(Chunk {
            raw,
            selector: self.selector.clone(),
            starts_tags: Vec::new(),
            ends_tags: Vec::new(),
            insert_pos: 0,
        });
    }

    fn chunk_up_text(&mut self, text: &str) {
        let mut escaped = String::with_capacity(text.len());
        html::escape_text(text, &mut escaped);
        let mut rest = escaped.as_bytes();
        let mut first = true;
        while !rest.is_empty() {
            let mut cut = utf8_floor(rest, CHUNK_SIZE);
            // Never split an entity reference (`&amp;`) between two chunks
            if cut < rest.len() {
                if let Some(amp) = rest[cut.saturating_sub(8)..cut]
                    .iter()
                    .rposition(|&b| b == b'&')
                {
                    let amp = cut.saturating_sub(8) + amp;
                    if !rest[amp..cut].contains(&b';') && amp > 0 {
                        cut = amp;
                    }
                }
            }
            let piece = &rest[..cut];
            if first {
                self.push(piece.to_vec());
                first = false;
            } else {
                let mut raw = b"<span class=\"AmznBigTextBlock\">".to_vec();
                raw.extend_from_slice(piece);
                raw.extend_from_slice(b"</span>");
                self.push(raw);
            }
            rest = &rest[cut..];
        }
    }

    fn step_into_tag(&mut self, tag: &mut Element) {
        let aid = tag.attr("aid").unwrap_or_default().to_string();
        self.selector = selector('P', &aid);
        let first = self.chunks.len();
        let mut prev = Prev::Start;
        let mut kept = Vec::new();
        for child in std::mem::take(&mut tag.children) {
            match child {
                Node::Text(t) => {
                    let keep_in_skeleton = match prev {
                        Prev::Removed => false,
                        Prev::Start | Prev::Stepped => t.trim().is_empty(),
                    };
                    if keep_in_skeleton {
                        kept.push(Node::Text(t));
                    } else if !t.is_empty() {
                        self.chunk_up_text(&t);
                    }
                }
                Node::Element(mut e) => {
                    let raw = html::to_string(&e).into_bytes();
                    if raw.len() > CHUNK_SIZE && e.attr("aid").is_some() {
                        self.step_into_tag(&mut e);
                        kept.push(Node::Element(e));
                        prev = Prev::Stepped;
                    } else {
                        self.push(raw);
                        prev = Prev::Removed;
                    }
                }
            }
        }
        tag.children = kept;

        if self.chunks.len() > first {
            self.chunks[first].starts_tags.push(aid.clone());
            if let Some(last) = self.chunks.last_mut() {
                last.ends_tags.push(aid.clone());
            }
        }
        self.selector = selector('S', &aid);
    }

    fn merge_small_chunks(chunks: Vec<Chunk>) -> Vec<Chunk> {
        let mut out: Vec<Chunk> = Vec::with_capacity(chunks.len());
        for chunk in chunks {
            match out.last_mut() {
                Some(prev)
                    if chunk.starts_tags.is_empty()
                        && chunk.raw.len() + prev.raw.len() <= CHUNK_SIZE
                        && prev.ends_tags.is_empty() =>
                {
                    prev.raw.extend_from_slice(&chunk.raw);
                    prev.ends_tags = chunk.ends_tags;
                }
                _ => out.push(chunk),
            }
        }
        out
    }
}

struct Skeleton {
    file_number: usize,
    skeleton: Vec<u8>,
    chunks: Vec<Chunk>,
}

/// Bytes contributed by an element of the skeleton before its first chunk (open tag + leading
/// text) and after its last one (close tag + trailing text).
fn collect_metrics(el: &Element, tail: Option<&str>, out: &mut HashMap<String, (usize, usize)>) {
    if let Some(aid) = el.attr("aid") {
        let mut open = String::new();
        html::open_tag(el, &mut open);
        let mut text_len = 0;
        if let Some(Node::Text(t)) = el.children.first() {
            let mut s = String::new();
            html::escape_text(t, &mut s);
            text_len = s.len();
        }
        let mut tail_s = String::new();
        if let Some(t) = tail {
            html::escape_text(t, &mut tail_s);
        }
        let end = el.name.len() + 3 + tail_s.len();
        out.insert(aid.to_string(), (open.len() + text_len, end));
    }
    for (i, c) in el.children.iter().enumerate() {
        if let Node::Element(e) = c {
            let tail = match el.children.get(i + 1) {
                Some(Node::Text(t)) => Some(t.as_str()),
                _ => None,
            };
            collect_metrics(e, tail, out);
        }
    }
}

impl Skeleton {
    fn new(file_number: usize, mut root: Element) -> Self {
        let mut chunker = Chunker {
            chunks: Vec::new(),
            selector: String::new(),
        };
        if let Some(body) = root.find_child_mut("body") {
            chunker.step_into_tag(body);
        }
        let mut chunks = Chunker::merge_small_chunks(chunker.chunks);

        root.attrs
            .insert(0, ("xmlns".to_string(), XHTML_NS.to_string()));
        let mut text = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        html::serialize(&root, &mut text);
        text.push('\n');
        let skeleton = text.into_bytes();

        let mut metrics = HashMap::new();
        collect_metrics(&root, None, &mut metrics);
        let body_offset = find(&skeleton, b"<body").unwrap_or(0);
        let mut pos = body_offset;
        for chunk in &mut chunks {
            for t in &chunk.starts_tags {
                pos += metrics.get(t).map_or(0, |m| m.0);
            }
            chunk.insert_pos = pos;
            pos += chunk.raw.len();
            for t in &chunk.ends_tags {
                pos += metrics.get(t).map_or(0, |m| m.1);
            }
        }
        Self {
            file_number,
            skeleton,
            chunks,
        }
    }

    fn len(&self) -> usize {
        self.skeleton.len() + self.chunks.iter().map(|c| c.raw.len()).sum::<usize>()
    }

    fn raw_text(&self) -> Vec<u8> {
        let mut out = self.skeleton.clone();
        for c in &self.chunks {
            out.extend_from_slice(&c.raw);
        }
        out
    }

    fn rebuild(&self) -> Vec<u8> {
        let mut out = self.skeleton.clone();
        for c in &self.chunks {
            let at = c.insert_pos.min(out.len());
            out.splice(at..at, c.raw.iter().copied());
        }
        out
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn create_tables(skeletons: &[Skeleton]) -> (Vec<SkelEntry>, Vec<ChunkEntry>) {
    let mut skel_table = Vec::new();
    let mut chunk_table = Vec::new();
    let mut sp = 0;
    let mut starts = Vec::new();
    for s in skeletons {
        starts.push(sp);
        skel_table.push(SkelEntry {
            file_number: s.file_number,
            chunk_count: s.chunks.len(),
            start_pos: sp,
            length: s.skeleton.len(),
        });
        sp += s.len();
    }
    let mut num = 0;
    for (s, start) in skeletons.iter().zip(starts) {
        let mut cp = 0;
        for c in &s.chunks {
            chunk_table.push(ChunkEntry {
                insert_pos: c.insert_pos + start,
                selector: c.selector.clone(),
                file_number: s.file_number,
                sequence_number: num,
                start_pos: cp,
                length: c.raw.len(),
            });
            cp += c.raw.len();
            num += 1;
        }
    }
    (skel_table, chunk_table)
}

static RE_AID: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
    regex::bytes::Regex::new(r#"<[^>]+? [ac]id=['"]([cA-Z0-9]+)['"]"#).expect("regex")
});
static RE_PLACEHOLDER: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
    regex::bytes::Regex::new(r"kindle:pos:fid:0000:off:[0-9A-V]{10}").expect("regex")
});

/// aid → (chunk sequence number, offset in chunk, offset in rebuilt text).
fn aid_offset_map(rebuilt: &[u8], chunks: &[ChunkEntry]) -> HashMap<String, (usize, usize, usize)> {
    let mut map = HashMap::new();
    if chunks.is_empty() {
        return map;
    }
    let last = chunks.len() - 1;
    let mut first = 0;
    for m in RE_AID.captures_iter(rebuilt) {
        let (Some(whole), Some(aid)) = (m.get(0), m.get(1)) else {
            continue;
        };
        let offset = whole.start();
        let mut found = None;
        for (i, c) in chunks.iter().enumerate().skip(first) {
            if c.insert_pos <= offset && offset < c.insert_pos + c.length {
                found = Some((c.sequence_number, offset - c.insert_pos, offset));
            } else if c.insert_pos > offset {
                // In the skeleton: use the next chunk
                found = Some((c.sequence_number, 0, offset));
            } else if i == last {
                found = Some((c.sequence_number, offset - c.insert_pos, offset));
            }
            if found.is_some() {
                first = i;
                break;
            }
        }
        if let Some(f) = found {
            map.insert(String::from_utf8_lossy(aid.as_bytes()).into_owned(), f);
        }
    }
    map
}

fn replace_placeholders(text: &[u8], targets: &HashMap<String, (usize, usize)>) -> Vec<u8> {
    RE_PLACEHOLDER
        .replace_all(text, |c: &regex::bytes::Captures<'_>| {
            let ph = String::from_utf8_lossy(&c[0]).into_owned();
            match targets.get(&ph) {
                Some((pos, fid)) => format!(
                    "kindle:pos:fid:{}:off:{}",
                    to_base32(*pos as u64, 4),
                    to_base32(*fid as u64, 10)
                )
                .into_bytes(),
                // Unresolvable target: point to the start of the book
                None => b"kindle:pos:fid:0000:off:0000000000".to_vec(),
            }
        })
        .into_owned()
}

// ---------------------------------------------------------------------------
// NCX
// ---------------------------------------------------------------------------

struct FlatToc<'a> {
    id: usize,
    entry: &'a TocEntry,
    depth: usize,
    parent: Option<usize>,
    children: Vec<usize>,
}

fn flatten<'a>(
    entries: &'a [TocEntry],
    depth: usize,
    parent: Option<usize>,
    out: &mut Vec<FlatToc<'a>>,
) -> Vec<usize> {
    let mut ids = Vec::new();
    for e in entries {
        if out.len() >= MAX_TOC_ENTRIES {
            break;
        }
        let id = out.len();
        ids.push(id);
        out.push(FlatToc {
            id,
            entry: e,
            depth,
            parent,
            children: Vec::new(),
        });
        let children = flatten(&e.children, depth + 1, Some(id), out);
        out[id].children = children;
    }
    ids
}

/// Table of contents entry with its resolved position, before linearization.
struct PositionedEntry {
    id: usize,
    label: String,
    depth: usize,
    parent: Option<usize>,
    children: Vec<usize>,
    pos_fid: (usize, usize),
    offset: usize,
}

/// Resolves `(path, fragment)` to `(chunk sequence number, offset in chunk, offset in text)`.
type Locator<'a> = dyn Fn(&str, Option<&str>) -> Option<(usize, usize, usize)> + 'a;

fn build_ncx(
    toc: &[TocEntry],
    locate: &Locator<'_>,
    chunks: &[ChunkEntry],
    text_len: usize,
) -> Vec<NcxEntry> {
    let mut flat = Vec::new();
    flatten(toc, 0, None, &mut flat);
    if flat.is_empty() {
        return Vec::new();
    }
    let mut tmp: Vec<PositionedEntry> = flat
        .iter()
        .map(|f| {
            let loc = f
                .entry
                .path
                .as_deref()
                .and_then(|p| locate(p, f.entry.fragment.as_deref()));
            let (pos_fid, offset) = match loc {
                Some((pos, fid, off)) => ((pos, fid), off),
                None => ((0, 0), chunks.first().map_or(0, |c| c.insert_pos)),
            };
            PositionedEntry {
                id: f.id,
                label: if f.entry.title.trim().is_empty() {
                    "Unknown".to_string()
                } else {
                    f.entry.title.clone()
                },
                depth: f.depth,
                parent: f.parent,
                children: f.children.clone(),
                pos_fid,
                offset,
            }
        })
        .collect();
    // The Kindle needs entries sorted by depth then position (linear ToC)
    tmp.sort_by_key(|t| (t.depth, t.offset));
    let id_to_index: HashMap<usize, usize> =
        tmp.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
    let mut out: Vec<NcxEntry> = tmp
        .iter()
        .enumerate()
        .map(|(i, t)| NcxEntry {
            index: i,
            label: t.label.clone(),
            depth: t.depth,
            offset: t.offset,
            length: 0,
            parent: t.parent.and_then(|p| id_to_index.get(&p).copied()),
            first_child: t.children.first().and_then(|c| id_to_index.get(c).copied()),
            last_child: t.children.last().and_then(|c| id_to_index.get(c).copied()),
            pos_fid: t.pos_fid,
        })
        .collect();
    let starts: Vec<(usize, usize)> = out.iter().map(|e| (e.depth, e.offset)).collect();
    for e in &mut out {
        let next = starts
            .iter()
            .filter(|(d, o)| *d <= e.depth && *o > e.offset)
            .map(|(_, o)| *o)
            .min()
            .unwrap_or(text_len);
        e.length = next.saturating_sub(e.offset);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(text: &str) -> Node {
        let mut e = Element::new("p");
        e.children.push(Node::Text(text.to_string()));
        Node::Element(e)
    }

    /// Rebuilding skeleton + chunks must give back the exact serialized document.
    #[test]
    fn test_skeleton_rebuild_matches_original() {
        let mut body = Element::new("body");
        body.set_attr("aid", "0");
        body.children.push(Node::Text("\n  ".into()));
        let mut div = Element::new("div");
        div.set_attr("class", "chapter");
        div.set_attr("aid", "1");
        div.children.push(Node::Text("\n".into()));
        for i in 0..400 {
            let mut para = Element::new("p");
            para.set_attr("aid", to_base32(i + 2, 0));
            para.children
                .push(Node::Text(format!("Paragraphe n°{i} — « été » & <ok>")));
            div.children.push(Node::Element(para));
            div.children.push(Node::Text("\n".into()));
        }
        body.children.push(Node::Element(div));
        body.children
            .push(Node::Text(" tail text after div ".into()));
        body.children.push(p("x"));
        body.children.push(Node::Text("é".repeat(9000)));
        let mut head = Element::new("head");
        head.children.push(Node::Element(Element::new("title")));
        let mut root = Element::new("html");
        root.children.push(Node::Element(head));
        root.children.push(Node::Text("\n".into()));
        root.children.push(Node::Element(body));
        root.children.push(Node::Text("\n".into()));

        let mut expected_root = root.clone();
        expected_root
            .attrs
            .insert(0, ("xmlns".into(), XHTML_NS.into()));
        let mut expected = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        html::serialize(&expected_root, &mut expected);
        expected.push('\n');

        let skel = Skeleton::new(0, root);
        assert!(skel.chunks.len() > 3);
        assert!(skel.chunks.iter().all(|c| c.raw.len() <= CHUNK_SIZE + 64));
        let rebuilt = String::from_utf8(skel.rebuild()).expect("utf8");
        // Long text is wrapped in AmznBigTextBlock spans, the rest must be identical
        let normalized = rebuilt
            .replace("<span class=\"AmznBigTextBlock\">", "")
            .replace("</span>", "");
        assert_eq!(normalized, expected);
    }

    #[test]
    fn test_placeholder_replacement() {
        let mut t = HashMap::new();
        t.insert(
            format!("{PLACEHOLDER_PREFIX}0000000001"),
            (33usize, 70usize),
        );
        let out = replace_placeholders(
            format!("<a href=\"{PLACEHOLDER_PREFIX}0000000001\">").as_bytes(),
            &t,
        );
        assert_eq!(out, b"<a href=\"kindle:pos:fid:0011:off:0000000026\">");
    }
}
