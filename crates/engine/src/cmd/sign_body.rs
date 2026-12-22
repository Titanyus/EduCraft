//! Sign text seen as an ordinary text body, so the text editor, formatting and Find work on it.
//!
//! [`SignText`] stays the only stored form. Every line of its text is one paragraph here.

use deckcraft_model::text::{Paragraph, Run, TextBody};
use deckcraft_model::{SignStyle, SignText};
use deckcraft_render::sign_text::{MAX_TEXT_BYTES, style_near};

use super::bad;
use crate::Result;

/// The text size of sign text that sets none.
pub(super) const DEFAULT_SIZE: f64 = 16.0;

/// The byte ranges of the lines of `text`, without their line ends.
fn lines(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if !matches!(ch, '\n' | '\r') {
            continue;
        }
        out.push(start..i);
        start = i + 1;
        if ch == '\r' && chars.next_if(|(_, next)| *next == '\n').is_some() {
            start += 1;
        }
    }
    out.push(start..text.len());
    out
}

pub(super) fn to_body(sign: &SignText) -> TextBody {
    let paragraphs = lines(&sign.text)
        .into_iter()
        .map(|line| {
            let mut para = Paragraph::default();
            para.def_props.size = Some(DEFAULT_SIZE);
            let near =
                sign.styles.iter().find(|s| s.start <= line.start && line.start < s.end && !line.is_empty()).or_else(|| style_near(sign, line.start));
            if let Some(style) = near {
                para.props.align = style.align;
                para.end_props = style.props.clone();
            }
            let mut at = line.start;
            for style in &sign.styles {
                let (from, to) = (style.start.max(at), style.end.min(line.end));
                let (Some(plain), Some(styled)) = (sign.text.get(at..from.max(at)), sign.text.get(from..to.max(from))) else { continue };
                if styled.is_empty() {
                    continue;
                }
                if !plain.is_empty() {
                    para.runs.push(Run::new(plain));
                }
                para.runs.push(Run::with(styled, style.props.clone()));
                para.end_props = style.props.clone();
                at = to;
            }
            if let Some(rest) = sign.text.get(at..line.end).filter(|s| !s.is_empty()) {
                para.runs.push(Run::new(rest));
            }
            para
        })
        .collect();
    TextBody { paragraphs, ..Default::default() }
}

/// `sign` with the text and formatting of `body`; pictures stay on the words that did not change.
pub(super) fn from_body(mut sign: SignText, body: &TextBody) -> Result<SignText> {
    let mut text = String::new();
    let mut styles: Vec<SignStyle> = Vec::new();
    let mut push = |text: &mut String, part: &str, style: SignStyle| {
        let start = text.len();
        text.push_str(part);
        match styles.last_mut() {
            Some(last) if last.end == start && last.props == style.props && last.align == style.align => last.end = text.len(),
            _ => styles.push(SignStyle { start, end: text.len(), ..style }),
        }
    };
    for (i, para) in body.paragraphs.iter().enumerate() {
        let style = |props: &deckcraft_model::text::RunProps| SignStyle { start: 0, end: 0, props: props.clone(), align: para.props.align };
        if i > 0 {
            // The line end carries the look of its line, so an empty line keeps it.
            push(&mut text, "\n", style(para.runs.first().map_or(&para.end_props, |r| &r.props)));
        }
        for run in para.runs.iter().filter(|r| !r.content().is_empty()) {
            push(&mut text, &run.content().replace(['\u{b}', '\r'], "\n"), style(&run.props));
        }
    }
    if text.len() > MAX_TEXT_BYTES {
        return Err(bad("signtext.set", "Der Text darf höchstens 8192 UTF-8-Bytes umfassen."));
    }
    if text.is_empty() {
        // Remember the look for what is typed next.
        styles = body
            .paragraphs
            .first()
            .map(|p| SignStyle { start: 0, end: 0, props: p.runs.first().map_or(&p.end_props, |r| &r.props).clone(), align: p.props.align })
            .into_iter()
            .collect();
    }
    super::sign_text::move_annotations(&mut sign, &text);
    sign.text = text;
    sign.styles = styles;
    Ok(sign)
}
