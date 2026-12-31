//! PDF pages through Android's `PdfRenderer`, the counterpart of `Windows.Data.Pdf` in `book.rs`.

use std::sync::Arc;

use super::{Paged, Source};
use crate::android::bridge;
use crate::i18n::tr;

#[derive(Clone)]
pub struct PdfDocument(Arc<Handle>);

/// The open document in Java, closed with the last copy.
struct Handle(String);

impl Drop for Handle {
    fn drop(&mut self) {
        bridge::tell("pdf.close", &self.0);
    }
}

/// Java says why in its log.
pub struct Failed;

impl Failed {
    pub fn code(&self) -> i32 {
        -1
    }
}

pub fn pdf(data: &[u8]) -> Result<Paged, String> {
    let damaged = || tr("This PDF is damaged or uses something Windows can't show.").to_owned();
    // Number of the document, pages and width to height of the first one, or `locked`.
    let answer = bridge::call("pdf.open", "", data).ok_or_else(damaged)?;
    let answer = String::from_utf8_lossy(&answer);
    if answer == "locked" {
        return Err(tr("This PDF is protected by a password.").into());
    }
    let mut parts = answer.split(' ');
    let (Some(id), Some(len), Some(shape)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(damaged());
    };
    let len: usize = len.parse().map_err(|_| damaged())?;
    let doc = PdfDocument(Arc::new(Handle(id.to_owned())));
    if len == 0 {
        return Err(tr("There are no pages in this file.").into());
    }
    Ok(Paged {
        len,
        shape: shape.parse().ok(),
        source: Source::Pdf(doc),
    })
}

/// A page as PNG, in the given width.
pub fn draw(doc: &PdfDocument, n: u32, width: u32) -> Result<Vec<u8>, Failed> {
    let what = format!("{} {n} {width}", doc.0.0);
    bridge::call("pdf.page", &what, &[]).ok_or(Failed)
}
