//! Opens comics (CBZ) and books (EPUB). Both are ZIP archives and come from a server, so sizes are
//! limited and nothing in them is trusted. Nothing is written to disk.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::Arc;

use zip::ZipArchive;

/// Largest file that is opened, and largest thing unpacked from it.
pub const MAX_FILE: u64 = 400 << 20;
const MAX_ENTRY: u64 = 80 << 20;

pub enum Book {
    Comic(Comic),
    Text(Text),
}

pub struct Comic {
    data: Arc<Vec<u8>>,
    pages: Vec<String>,
}

pub struct Text {
    data: Arc<Vec<u8>>,
    pub chapters: Vec<Chapter>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub blocks: Vec<Block>,
}

#[derive(Debug, PartialEq)]
pub enum Block {
    /// 1 is the largest.
    Heading(u8, Vec<Span>),
    Text(Vec<Span>),
    Quote(Vec<Span>),
    Point(Vec<Span>),
    /// Path inside the archive.
    Image(String),
    Rule,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
}

type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

impl Book {
    /// Can take a moment, so not for the UI thread.
    pub fn open(data: Vec<u8>) -> Result<Self, String> {
        let kind = match &data[..data.len().min(8)] {
            [b'P', b'K', ..] => None,
            [b'%', b'P', b'D', b'F', ..] => Some("PDF"),
            [b'R', b'a', b'r', b'!', ..] => Some("CBR (RAR)"),
            [b'7', b'z', ..] => Some("CB7 (7-Zip)"),
            _ => Some("This format"),
        };
        if let Some(kind) = kind {
            return Err(format!(
                "{kind} can't be read here. GStream opens EPUB and CBZ files."
            ));
        }
        let data = Arc::new(data);
        let mut zip = archive(&data)?;
        let names: Vec<String> = zip
            .file_names()
            .filter_map(|n| Some(n.ok()?.into_owned()))
            .collect();
        if names.iter().any(|n| n == "META-INF/container.xml") {
            let chapters = epub(&mut zip)?;
            return Ok(Self::Text(Text { data, chapters }));
        }
        let mut pages: Vec<String> = names
            .into_iter()
            .filter(|n| is_image(n) && !n.contains("__MACOSX") && !file_name(n).starts_with('.'))
            .collect();
        if pages.is_empty() {
            return Err("There are no pages in this file.".into());
        }
        pages.sort_by_cached_key(|n| natural(n));
        Ok(Self::Comic(Comic { data, pages }))
    }
}

impl Comic {
    pub fn len(&self) -> usize {
        self.pages.len()
    }

    /// Unpacks a page on whatever thread runs the closure.
    pub fn page(&self, n: usize) -> impl FnOnce() -> Option<Vec<u8>> + Send + 'static {
        let (data, name) = (self.data.clone(), self.pages.get(n).cloned());
        move || read(&mut archive(&data).ok()?, &name?)
    }
}

impl Text {
    pub fn image(&self, path: &str) -> impl FnOnce() -> Option<Vec<u8>> + Send + 'static {
        let (data, path) = (self.data.clone(), path.to_owned());
        move || read(&mut archive(&data).ok()?, &path)
    }
}

fn archive(data: &[u8]) -> Result<Archive<'_>, String> {
    ZipArchive::new(Cursor::new(data)).map_err(|_| "This file is damaged.".into())
}

fn read(zip: &mut Archive, name: &str) -> Option<Vec<u8>> {
    let file = zip.by_name(name).ok()?;
    let mut out = Vec::new();
    file.take(MAX_ENTRY).read_to_end(&mut out).ok()?;
    Some(out)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_image(name: &str) -> bool {
    let end = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    matches!(end.as_str(), "jpg" | "jpeg" | "png" | "webp")
}

/// Sorts `2.jpg` before `10.jpg`.
fn natural(name: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    let mut rest = name;
    while !rest.is_empty() {
        let text = rest
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(rest.len());
        let (a, b) = rest.split_at(text);
        let digits = b.find(|c: char| !c.is_ascii_digit()).unwrap_or(b.len());
        out.push((0, a.to_lowercase()));
        if digits > 0 {
            out.push((b[..digits].parse().unwrap_or(u64::MAX), String::new()));
        }
        rest = &b[digits..];
    }
    out
}

// --- EPUB ---

fn epub(zip: &mut Archive) -> Result<Vec<Chapter>, String> {
    let broken = || "This book is damaged.".to_owned();
    let mut text = |name: &str| read(zip, name).map(|b| String::from_utf8_lossy(&b).into_owned());
    let container = text("META-INF/container.xml").ok_or_else(broken)?;
    let opf = tokens(&container)
        .find_map(|t| match t {
            Token::Open(name, attrs) if name == "rootfile" => attrs.get("full-path").cloned(),
            _ => None,
        })
        .ok_or_else(broken)?;
    let package = text(&opf).ok_or_else(broken)?;
    let mut manifest = HashMap::new();
    let mut spine = Vec::new();
    for t in tokens(&package) {
        let Token::Open(name, mut attrs) = t else {
            continue;
        };
        match name.as_str() {
            "item" => {
                if let (Some(id), Some(href)) = (attrs.remove("id"), attrs.remove("href")) {
                    manifest.insert(id, resolve(&opf, &href));
                }
            }
            "itemref" => spine.extend(attrs.remove("idref")),
            _ => {}
        }
    }
    let mut chapters = Vec::new();
    for path in spine.iter().filter_map(|id| manifest.get(id)) {
        let Some(html) = text(path) else { continue };
        let blocks = blocks(&html, path);
        if blocks.is_empty() {
            continue;
        }
        let title = blocks.iter().find_map(|b| match b {
            Block::Heading(_, s) => Some(plain(s)),
            _ => None,
        });
        chapters.push(Chapter {
            title: title.unwrap_or_else(|| format!("{}", chapters.len() + 1)),
            blocks,
        });
    }
    if chapters.is_empty() {
        return Err("There is no readable text in this book.".into());
    }
    Ok(chapters)
}

fn plain(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// A link inside the archive, relative to the file it is in.
fn resolve(from: &str, href: &str) -> String {
    let href = percent(href.split('#').next().unwrap_or_default());
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for p in href.split('/') {
        match p {
            "" | "." => {}
            ".." => drop(parts.pop()),
            p => parts.push(p),
        }
    }
    parts.join("/")
}

fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let code = (b[i] == b'%')
            .then(|| s.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match code {
            Some(c) => {
                out.push(c);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// --- Markup ---

#[derive(Debug)]
enum Token {
    Open(String, HashMap<String, String>),
    Close(String),
    Text(String),
}

/// Splits HTML or XML into tags and text. Forgiving, because real books are messy.
fn tokens(src: &str) -> impl Iterator<Item = Token> + '_ {
    let mut rest = src;
    // A self-closing tag counts as opened and closed.
    let mut pending = None;
    std::iter::from_fn(move || {
        if let Some(t) = pending.take() {
            return Some(t);
        }
        loop {
            if rest.is_empty() {
                return None;
            }
            if let Some(after) = rest.strip_prefix("<!--") {
                rest = after.split_once("-->").map_or("", |(_, r)| r);
                continue;
            }
            if rest.starts_with("<!") || rest.starts_with("<?") {
                rest = rest.split_once('>').map_or("", |(_, r)| r);
                continue;
            }
            if let Some(after) = rest.strip_prefix('<') {
                let end = tag_end(after);
                let tag = &after[..end];
                rest = after.get(end + 1..).unwrap_or_default();
                if let Some(name) = tag.strip_prefix('/') {
                    return Some(Token::Close(local(name.trim())));
                }
                let (tag, closed) = match tag.strip_suffix('/') {
                    Some(t) => (t, true),
                    None => (tag, false),
                };
                let split = tag.find(|c: char| c.is_whitespace()).unwrap_or(tag.len());
                let name = local(&tag[..split]);
                if closed {
                    pending = Some(Token::Close(name.clone()));
                }
                return Some(Token::Open(name, attributes(&tag[split..])));
            }
            let end = rest.find('<').unwrap_or(rest.len());
            let text = entities(&rest[..end]);
            rest = &rest[end..];
            return Some(Token::Text(text));
        }
    })
}

/// End of a tag, not fooled by `>` inside quotes.
fn tag_end(s: &str) -> usize {
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) if q == c => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => return i,
            None => {}
        }
    }
    s.len()
}

/// Name without its namespace, in lower case.
fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_lowercase()
}

fn attributes(mut s: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    while let Some((name, after)) = s.split_once('=') {
        let after = after.trim_start();
        let Some(q) = after.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            break;
        };
        let Some((value, next)) = after[1..].split_once(q) else {
            break;
        };
        let name = name
            .trim()
            .rsplit(char::is_whitespace)
            .next()
            .unwrap_or_default();
        out.insert(local(name), entities(value));
        s = next;
    }
    out
}

fn entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest
            .char_indices()
            .take(12)
            .find(|(_, c)| *c == ';')
            .map(|(i, _)| i);
        let c = end.and_then(|end| {
            let name = &rest[1..end];
            Some(match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                "shy" => '\u{ad}',
                "ndash" => '\u{2013}',
                "mdash" => '\u{2014}',
                "hellip" => '\u{2026}',
                "lsquo" => '\u{2018}',
                "rsquo" => '\u{2019}',
                "ldquo" => '\u{201c}',
                "rdquo" => '\u{201d}',
                "bdquo" => '\u{201e}',
                "laquo" => '\u{ab}',
                "raquo" => '\u{bb}',
                "copy" => '\u{a9}',
                _ => {
                    let n = name.strip_prefix('#')?;
                    let code = match n.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16).ok()?,
                        None => n.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            })
        });
        match (c, end) {
            (Some(c), Some(end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Turns a chapter into paragraphs. Layout and styles are the reader's business.
fn blocks(html: &str, path: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut line: Vec<Span> = Vec::new();
    let (mut bold, mut italic, mut skip, mut quote) = (0, 0, 0, 0);
    let mut heading = 0;
    let mut point = false;
    let flush =
        |line: &mut Vec<Span>, heading: u8, quote: bool, point: bool, out: &mut Vec<Block>| {
            if let Some(last) = line.last_mut() {
                last.text.truncate(last.text.trim_end().len());
            }
            line.retain(|s| !s.text.is_empty());
            if line.is_empty() {
                return;
            }
            let spans = std::mem::take(line);
            out.push(match () {
                () if heading > 0 => Block::Heading(heading, spans),
                () if point => Block::Point(spans),
                () if quote => Block::Quote(spans),
                () => Block::Text(spans),
            });
        };
    for t in tokens(html) {
        match t {
            Token::Open(name, attrs) => match name.as_str() {
                "head" | "script" | "style" => skip += 1,
                "b" | "strong" => bold += 1,
                "i" | "em" | "cite" => italic += 1,
                "br" => {
                    if let Some(s) = line.last_mut() {
                        s.text.push('\n');
                    }
                }
                "img" | "image" => {
                    if let Some(src) = attrs.get("src").or(attrs.get("href")) {
                        flush(&mut line, heading, quote > 0, point, &mut out);
                        out.push(Block::Image(resolve(path, src)));
                    }
                }
                "hr" => {
                    flush(&mut line, heading, quote > 0, point, &mut out);
                    out.push(Block::Rule);
                }
                n if is_block(n) => {
                    flush(&mut line, heading, quote > 0, point, &mut out);
                    match n {
                        "blockquote" => quote += 1,
                        "li" => point = true,
                        _ => {}
                    }
                    if let Some(l) = n.strip_prefix('h').and_then(|l| l.parse().ok()) {
                        heading = l;
                    }
                }
                _ => {}
            },
            Token::Close(name) => match name.as_str() {
                "head" | "script" | "style" => skip = (skip - 1).max(0),
                "b" | "strong" => bold = (bold - 1).max(0),
                "i" | "em" | "cite" => italic = (italic - 1).max(0),
                n if is_block(n) => {
                    flush(&mut line, heading, quote > 0, point, &mut out);
                    match n {
                        "blockquote" => quote = (quote - 1).max(0),
                        "li" => point = false,
                        _ if n.starts_with('h') => heading = 0,
                        _ => {}
                    }
                }
                _ => {}
            },
            Token::Text(text) if skip == 0 => {
                // Line breaks and indentation in the source mean nothing.
                let mut clean = String::with_capacity(text.len());
                let mut space = line
                    .last()
                    .is_none_or(|s: &Span| s.text.ends_with([' ', '\n']));
                for c in text.chars() {
                    if matches!(c, ' ' | '\t' | '\r' | '\n') {
                        if !space {
                            clean.push(' ');
                        }
                        space = true;
                    } else {
                        clean.push(c);
                        space = false;
                    }
                }
                if !clean.is_empty() {
                    line.push(Span {
                        text: clean,
                        bold: bold > 0,
                        italic: italic > 0,
                    });
                }
            }
            Token::Text(_) => {}
        }
    }
    flush(&mut line, heading, quote > 0, point, &mut out);
    out
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "section"
            | "article"
            | "body"
            | "blockquote"
            | "li"
            | "ul"
            | "ol"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "table"
            | "tr"
            | "td"
            | "th"
            | "figure"
            | "figcaption"
            | "pre"
            | "header"
            | "footer"
            | "aside"
            | "nav"
            | "dt"
            | "dd"
            | "dl"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zipped(files: &[(&str, &str)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            let o = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            z.start_file(*name, o).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn comics_sort_pages_like_people_do() {
        let data = zipped(&[
            ("c/10.jpg", ""),
            ("c/2.jpg", ""),
            ("c/1.PNG", ""),
            ("__MACOSX/c/1.jpg", ""),
            ("info.xml", ""),
        ]);
        let Ok(Book::Comic(c)) = Book::open(data) else {
            panic!()
        };
        assert_eq!(c.pages, ["c/1.PNG", "c/2.jpg", "c/10.jpg"]);
    }

    #[test]
    fn books_follow_the_reading_order() {
        let data = zipped(&[
            (
                "META-INF/container.xml",
                r#"<container><rootfiles><rootfile full-path="O/b.opf"/></rootfiles></container>"#,
            ),
            (
                "O/b.opf",
                r#"<opf:package><opf:manifest><opf:item id="a" href="t/a%20b.xhtml"/><opf:item id="z" href="z.xhtml"/>
                </opf:manifest><opf:spine><opf:itemref idref="z"/><opf:itemref idref="a"/></opf:spine></opf:package>"#,
            ),
            (
                "O/z.xhtml",
                "<html><head><title>no</title></head><body><h2>First</h2><p>One\n  <b>two</b> &amp; <i>three</i>&#8212;x</p></body></html>",
            ),
            (
                "O/t/a b.xhtml",
                r#"<body><p>Text</p><img alt="a > b" src="../i/p.png"/><ul><li>Point</li></ul><hr/></body>"#,
            ),
        ]);
        let Ok(Book::Text(t)) = Book::open(data) else {
            panic!()
        };
        assert_eq!(t.chapters.len(), 2);
        assert_eq!(t.chapters[0].title, "First");
        let Block::Text(s) = &t.chapters[0].blocks[1] else {
            panic!()
        };
        assert_eq!(plain(s), "One two & three\u{2014}x");
        assert!(s[1].bold && s[3].italic && !s[2].bold);
        assert_eq!(t.chapters[1].blocks[1], Block::Image("O/i/p.png".into()));
        assert!(matches!(t.chapters[1].blocks[2], Block::Point(_)));
        assert_eq!(t.chapters[1].blocks[3], Block::Rule);
    }

    #[test]
    fn other_formats_are_named_and_garbage_is_refused() {
        let error = |b: &[u8]| Book::open(b.to_vec()).err().unwrap();
        assert!(error(b"%PDF-1.7").starts_with("PDF"));
        assert!(error(b"Rar!\x1a\x07").starts_with("CBR"));
        assert!(error(b"PK\x03\x04garbage").contains("damaged"));
        assert!(error(b"").contains("format"));
        // Broken markup must neither hang nor panic.
        for bad in [
            "<",
            "<p",
            "<p a=\"",
            "&",
            "&#xffffffff;",
            "<!--",
            "</",
            "<a =>x",
            "a<b>c</",
        ] {
            blocks(bad, "x");
        }
    }
}
