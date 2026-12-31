//! Opens comics (CBZ, CBR), books (EPUB) and PDF documents. They come from a server, so sizes are
//! limited and nothing in them is trusted. Nothing is written to disk.

use crate::i18n::{tr, tr_with};
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::{Arc, Mutex, PoisonError};

#[cfg(not(windows))]
use crate::droid::PdfDocument;
#[cfg(windows)]
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
#[cfg(windows)]
use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
use zip::ZipArchive;

/// Largest file that is opened, and largest thing unpacked from it.
pub const MAX_FILE: u64 = 400 << 20;
const MAX_ENTRY: u64 = 80 << 20;

pub enum Book {
    Paged(Paged),
    Text(Text),
}

/// Something with fixed pages.
pub struct Paged {
    source: Source,
    len: usize,
    /// Width by height of the first page, if pages are drawn as sharp as asked for instead of
    /// being pictures.
    pub shape: Option<f32>,
}

type Rar = rar_reader::Archive<Cursor<Arc<[u8]>>>;

enum Source {
    Zip {
        data: Arc<Vec<u8>>,
        names: Vec<String>,
    },
    /// Kept open, because pages may build on the ones before them.
    Rar {
        archive: Arc<Mutex<Rar>>,
        entries: Vec<usize>,
    },
    /// Drawn by Windows.
    Pdf(PdfDocument),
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
        // Some PDF files start with a few stray bytes.
        let pdf = data.windows(5).take(1024).any(|w| w == b"%PDF-");
        let kind = match &data[..data.len().min(8)] {
            [b'P', b'K', ..] => None,
            [b'R', b'a', b'r', b'!', ..] => return rar(data).map(Self::Paged),
            _ if pdf => return self::pdf(&data).map(Self::Paged),
            [b'7', b'z', ..] => Some(tr("CB7 (7-Zip)")),
            _ => Some(tr("This format")),
        };
        if let Some(kind) = kind {
            return Err(tr_with(
                "{kind} can't be read here. GStream opens EPUB, PDF, CBZ and CBR files.",
                &[("kind", &kind)],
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
        let mut pages: Vec<String> = names.into_iter().filter(|n| is_page(n)).collect();
        if pages.is_empty() {
            return Err(tr("There are no pages in this file.").into());
        }
        pages.sort_by_cached_key(|n| natural(n));
        Ok(Self::Paged(Paged {
            len: pages.len(),
            shape: None,
            source: Source::Zip { data, names: pages },
        }))
    }
}

impl Paged {
    pub fn len(&self) -> usize {
        self.len
    }

    /// Unpacks or draws a page on whatever thread runs the closure. The width only matters for
    /// scalable pages.
    pub fn page(
        &self,
        n: usize,
        width: u32,
    ) -> Box<dyn FnOnce() -> Option<Vec<u8>> + Send + 'static> {
        match &self.source {
            Source::Zip { data, names } => {
                let (data, name) = (data.clone(), names.get(n).cloned());
                Box::new(move || read(&mut archive(&data).ok()?, &name?))
            }
            Source::Rar { archive, entries } => {
                let (archive, entry) = (archive.clone(), entries.get(n).copied());
                Box::new(move || {
                    let mut out = Vec::new();
                    let mut archive = archive.lock().unwrap_or_else(PoisonError::into_inner);
                    match archive.extract(entry?, &mut out) {
                        Ok(_) => Some(out),
                        Err(e) => {
                            log::warn!("a page couldn't be unpacked: {e}");
                            None
                        }
                    }
                })
            }
            Source::Pdf(doc) => {
                let doc = doc.clone();
                Box::new(move || {
                    draw(&doc, n as u32, width)
                        .inspect_err(|e| log::warn!("a page couldn't be drawn: {}", why(e)))
                        .ok()
                })
            }
        }
    }
}

fn is_page(name: &str) -> bool {
    is_image(name) && !name.contains("__MACOSX") && !file_name(name).starts_with('.')
}

fn rar(data: Vec<u8>) -> Result<Paged, String> {
    let mut limits = rar_reader::Limits::default();
    limits.max_entry_size = MAX_ENTRY;
    let archive = Rar::with_limits(Cursor::new(Arc::from(data)), limits).map_err(|e| {
        log::warn!("the archive couldn't be opened: {e}");
        tr("This comic is damaged, protected by a password or split into several files.").to_owned()
    })?;
    let mut pages: Vec<(usize, String)> = archive
        .entries()
        .iter()
        .enumerate()
        .filter(|(_, e)| e.is_file())
        .map(|(i, e)| (i, e.name.replace('\\', "/")))
        .filter(|(_, n)| is_page(n))
        .collect();
    if pages.is_empty() {
        return Err(tr("There are no pages in this file.").into());
    }
    pages.sort_by_cached_key(|(_, n)| natural(n));
    Ok(Paged {
        len: pages.len(),
        shape: None,
        source: Source::Rar {
            archive: Arc::new(Mutex::new(archive)),
            entries: pages.into_iter().map(|p| p.0).collect(),
        },
    })
}

#[cfg(not(windows))]
fn pdf(data: &[u8]) -> Result<Paged, String> {
    let (doc, len, shape) = PdfDocument::open(data)
        .ok_or_else(|| tr("This PDF is damaged or protected by a password.").to_owned())?;
    if len == 0 {
        return Err(tr("There are no pages in this file.").into());
    }
    Ok(Paged {
        len,
        shape: Some(shape),
        source: Source::Pdf(doc),
    })
}

#[cfg(windows)]
fn why(e: &windows::core::Error) -> windows::core::HRESULT {
    e.code()
}

#[cfg(not(windows))]
fn why(e: &str) -> &str {
    e
}

/// A page as PNG, in the given width.
#[cfg(not(windows))]
fn draw(doc: &PdfDocument, n: u32, width: u32) -> Result<Vec<u8>, String> {
    doc.draw(n, width).ok_or_else(|| "page not drawn".into())
}

#[cfg(windows)]
fn pdf(data: &[u8]) -> Result<Paged, String> {
    /// `ERROR_WRONG_PASSWORD`
    const LOCKED: i32 = 0x8007_052B_u32 as i32;
    let open = || -> windows::core::Result<PdfDocument> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(data)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        PdfDocument::LoadFromStreamAsync(&stream)?.join()
    };
    let doc = open().map_err(|e| match e.code().0 {
        LOCKED => tr("This PDF is protected by a password.").to_owned(),
        code => {
            log::warn!("the PDF couldn't be opened: {code:#x}");
            tr("This PDF is damaged or uses something Windows can't show.").to_owned()
        }
    })?;
    match doc.PageCount() {
        Ok(n) if n > 0 => Ok(Paged {
            len: n as usize,
            shape: Some(
                doc.GetPage(0)
                    .and_then(|p| p.Size())
                    .map_or(0.7, |s| s.Width / s.Height.max(1.0)),
            ),
            source: Source::Pdf(doc),
        }),
        _ => Err(tr("There are no pages in this file.").into()),
    }
}

/// A page as PNG, in the given width.
#[cfg(windows)]
fn draw(doc: &PdfDocument, n: u32, width: u32) -> windows::core::Result<Vec<u8>> {
    let page = doc.GetPage(n)?;
    let size = page.Size()?;
    let options = PdfPageRenderOptions::new()?;
    // Extremely tall pages stay within what a texture can hold.
    let tall = size.Height / size.Width.max(1.0);
    let width = (width as f32).min(8000.0 / tall.max(1.0));
    options.SetDestinationWidth(width as u32)?;
    let out = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&out, &options)?
        .join()?;
    let len = out.Size()? as u32;
    let reader = DataReader::CreateDataReader(&out.GetInputStreamAt(0)?)?;
    reader.LoadAsync(len)?.join()?;
    let mut png = vec![0; len as usize];
    reader.ReadBytes(&mut png)?;
    Ok(png)
}

impl Text {
    pub fn image(&self, path: &str) -> impl FnOnce() -> Option<Vec<u8>> + Send + 'static {
        let (data, path) = (self.data.clone(), path.to_owned());
        move || read(&mut archive(&data).ok()?, &path)
    }
}

fn archive(data: &[u8]) -> Result<Archive<'_>, String> {
    ZipArchive::new(Cursor::new(data)).map_err(|_| tr("This file is damaged.").into())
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
    let broken = || tr("This book is damaged.").to_owned();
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
        return Err(tr("There is no readable text in this book.").into());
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
        let Ok(Book::Paged(c)) = Book::open(data) else {
            panic!()
        };
        let Source::Zip { names, .. } = &c.source else {
            panic!()
        };
        assert_eq!(names, &["c/1.PNG", "c/2.jpg", "c/10.jpg"]);
    }

    /// A RAR 5 archive without compression, which is common for comics.
    fn stored(files: &[(&str, &[u8])]) -> Vec<u8> {
        fn crc(data: &[u8]) -> [u8; 4] {
            let mut c = !0u32;
            for b in data {
                c ^= u32::from(*b);
                for _ in 0..8 {
                    c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
                }
            }
            (!c).to_le_bytes()
        }
        let block = |head: &[u8], data: &[u8]| {
            let mut h = vec![head.len() as u8];
            h.extend(head);
            [&crc(&h), h.as_slice(), data].concat()
        };
        let mut out = b"Rar!\x1a\x07\x01\x00".to_vec();
        out.extend(block(&[1, 0, 0], b""));
        for (name, data) in files {
            let n = data.len() as u8;
            let mut head = vec![2, 2, n, 4, n, 0];
            head.extend(crc(data));
            head.extend([0, 1, name.len() as u8]);
            head.extend(name.as_bytes());
            out.extend(block(&head, data));
        }
        out.extend(block(&[5, 0, 0], b""));
        out
    }

    #[test]
    fn rar_comics_open() {
        let data = stored(&[("c/10.jpg", b"ten"), ("c/2.jpg", b"two"), ("x.xml", b"-")]);
        let Ok(Book::Paged(c)) = Book::open(data.clone()) else {
            panic!()
        };
        assert_eq!(c.len(), 2);
        // Any order, again and again.
        for (n, text) in [(1, "ten"), (0, "two"), (1, "ten")] {
            assert_eq!(c.page(n, 0)().unwrap(), text.as_bytes());
        }
        assert!(c.page(9, 0)().is_none());
        // A page with a wrong checksum isn't shown, a cut file doesn't panic.
        let mut bad = data.clone();
        let at = bad.windows(3).position(|w| w == b"ten").unwrap();
        bad[at] = b'x';
        let Ok(Book::Paged(c)) = Book::open(bad) else {
            panic!()
        };
        assert!(c.page(1, 0)().is_none());
        for n in 8..data.len() {
            let _ = Book::open(data[..n].to_vec());
        }
        assert!(Book::open(stored(&[("a.txt", b"-")])).is_err());
    }

    #[cfg(windows)]
    fn document(pages: usize) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut at = Vec::new();
        let kids: String = (0..pages).map(|n| format!("{} 0 R ", 3 + n * 2)).collect();
        let mut objects = vec![
            "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
            format!("<</Type/Pages/Count {pages}/Kids[{kids}]>>"),
        ];
        for n in 0..pages {
            // Every page is filled with another shade of red.
            let draw = format!("0.{} 0 0 rg 0 0 200 300 re f", n + 1);
            objects.push(format!(
                "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 300]/Contents {} 0 R>>",
                4 + n * 2
            ));
            objects.push(format!(
                "<</Length {}>>stream\n{draw}\nendstream",
                draw.len()
            ));
        }
        for (n, o) in objects.iter().enumerate() {
            at.push(out.len());
            out.extend(format!("{} 0 obj{o}endobj\n", n + 1).bytes());
        }
        let xref = out.len();
        let table: String = at.iter().map(|a| format!("{a:010} 00000 n \n")).collect();
        let size = at.len() + 1;
        out.extend(
            format!("xref\n0 {size}\n0000000000 65535 f \n{table}trailer<</Size {size}/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF")
                .bytes(),
        );
        out
    }

    #[cfg(windows)]
    #[test]
    fn pdf_pages_are_drawn_in_the_wanted_size() {
        let Ok(Book::Paged(p)) = Book::open(document(3)) else {
            panic!()
        };
        assert_eq!(p.len(), 3);
        // Windows computes the size through the display's resolution.
        assert!((p.shape.unwrap() - 200.0 / 300.0).abs() < 1e-5);
        for (n, width, red) in [(0, 400, 26), (2, 800, 77)] {
            let draw = p.page(n, width);
            let image = std::thread::spawn(draw).join().unwrap().unwrap();
            let image = crate::images::decode(&image).unwrap();
            assert_eq!(image.resolution(), [width as usize, width as usize * 3 / 2]);
            let pixel = image.pixels()[image.pixels().len() / 2];
            assert!(pixel.r().abs_diff(red) < 3 && pixel.g() == 0, "{pixel:?}");
        }
        assert!(p.page(3, 100)().is_none());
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
        assert!(error(b"%PDF-1.7").contains("damaged"));
        assert!(error(b"Rar!\x1a\x07").contains("damaged"));
        assert!(error(b"7z\xbc\xaf").starts_with("CB7"));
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
