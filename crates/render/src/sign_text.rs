//! Shared layout for native sign text. Text and pictures travel as one unit when a line wraps.

use deckcraft_geom::Rect;
use deckcraft_model::{MediaId, Shape, SignPicture, SignText, resolve::Ctx, text::TextBody};
use deckcraft_text::{NoFields, Opts, TextLayout};

const PAD: f64 = 10.0;
const LABEL_HEIGHT: f64 = 20.0;
const PICTURE_HEIGHT: f64 = 36.0;
const PICTURE_GAP: f64 = 4.0;
const LINE_GAP: f64 = 5.0;
pub const MAX_TEXT_BYTES: usize = 8_192;
pub const MAX_PICTURES_PER_ANNOTATION: usize = 8;

pub struct Layout {
    pub width: f64,
    pub height: f64,
    pub(crate) labels: Vec<Label>,
    pub(crate) pictures: Vec<(MediaId, Rect)>,
}

pub(crate) struct Label {
    pub body: TextBody,
    pub text: TextLayout,
    pub rect: Rect,
    pub x: f64,
    pub y: f64,
}

struct Unit<'a> {
    body: TextBody,
    label: TextLayout,
    text_width: f64,
    width: f64,
    pictures: &'a [SignPicture],
    picture_height: f64,
}

fn picture_width(p: &SignPicture) -> f64 {
    if p.aspect.is_finite() && p.aspect > 0.0 { p.aspect.min(100_000.0) * PICTURE_HEIGHT } else { PICTURE_HEIGHT }
}

fn unit<'a>(ctx: &Ctx, text: &str, pictures: &'a [SignPicture], available: f64) -> Unit<'a> {
    let mut body = TextBody::from_text(text);
    body.body.inset_l = Some(0.0);
    body.body.inset_r = Some(0.0);
    body.body.inset_t = Some(0.0);
    body.body.inset_b = Some(0.0);
    body.body.wrap = Some(false);
    for para in &mut body.paragraphs {
        para.def_props.size = Some(16.0);
    }
    let rect = Rect::new(0.0, 0.0, 1_000_000.0, LABEL_HEIGHT);
    let label = deckcraft_text::layout(ctx, &Shape::default(), &body, &Opts { rect, fields: &NoFields, prompt_color: None, no_shrink: false });
    let text_width = label.content_width.max(0.0);
    let gaps = PICTURE_GAP * pictures.len().saturating_sub(1) as f64;
    let natural = pictures.iter().map(picture_width).sum::<f64>();
    let scale = if natural > 0.0 { ((available - gaps).max(1.0) / natural).min(1.0) } else { 0.0 };
    Unit { body, label, text_width, width: text_width.max(natural * scale + gaps), pictures, picture_height: PICTURE_HEIGHT * scale }
}

fn finish_line(out: &mut Layout, line: &mut Vec<(f64, Unit<'_>)>, y: &mut f64) {
    let images_height = line.iter().map(|(_, u)| u.picture_height).fold(0.0, f64::max);
    let text_y = *y + images_height + if images_height > 0.0 { PICTURE_GAP } else { 0.0 };
    let mut text_height = LABEL_HEIGHT;
    for (x, unit) in line.drain(..) {
        let scale = unit.picture_height / PICTURE_HEIGHT;
        let images_width =
            unit.pictures.iter().map(|p| picture_width(p) * scale).sum::<f64>() + PICTURE_GAP * unit.pictures.len().saturating_sub(1) as f64;
        let mut image_x = x + (unit.width - images_width) / 2.0;
        for pic in unit.pictures {
            let w = picture_width(pic) * scale;
            out.pictures.push((pic.media, Rect::new(image_x, *y, image_x + w, *y + unit.picture_height)));
            image_x += w + PICTURE_GAP;
        }
        text_height = text_height.max(unit.label.content_height);
        out.labels.push(Label { body: unit.body, rect: unit.label.inner, text: unit.label, x: x + (unit.width - unit.text_width) / 2.0, y: text_y });
        out.width = out.width.max(x + unit.width + PAD);
    }
    *y = text_y + text_height + LINE_GAP;
}

pub fn layout(ctx: &Ctx, sign: &SignText) -> Layout {
    let width = if sign.width.is_finite() { sign.width.clamp(60.0, 4000.0) } else { 360.0 };
    let mut out = Layout { width, height: 0.0, labels: Vec::new(), pictures: Vec::new() };
    let mut line = Vec::new();
    let (mut x, mut y) = (PAD, PAD);
    let mut annotations = sign.annotations.iter().peekable();
    let mut end = sign.text.len().min(MAX_TEXT_BYTES);
    while !sign.text.is_char_boundary(end) {
        end -= 1;
    }
    let mut offset = 0;
    while offset < end {
        let rest = &sign.text[offset..end];
        let Some(ch) = rest.chars().next() else { break };
        if matches!(ch, '\r' | '\n') {
            finish_line(&mut out, &mut line, &mut y);
            x = PAD;
            offset += if rest.starts_with("\r\n") { 2 } else { 1 };
            continue;
        }
        if ch.is_whitespace() {
            x += if ch == '\t' { 16.0 } else { 4.0 };
            offset += ch.len_utf8();
            continue;
        }
        while annotations.peek().is_some_and(|a| a.start < offset) {
            annotations.next();
        }
        let mut pictures = &[][..];
        let mut word_len = rest.find(char::is_whitespace).unwrap_or(rest.len());
        if let Some(a) = annotations.peek().copied()
            && a.start < offset + word_len
            && let Some(prefix) = sign.text.get(offset..a.start)
            && a.end > a.start
            && a.end <= end
            && let Some(surface) = sign.text.get(offset..a.end)
            && !surface.contains(['\n', '\r'])
        {
            if prefix.chars().any(char::is_alphanumeric) {
                word_len = prefix.len();
            } else {
                pictures = &a.pictures[..a.pictures.len().min(MAX_PICTURES_PER_ANNOTATION)];
                annotations.next();
                let suffix = &sign.text[a.end..end];
                word_len = surface.len() + suffix.find(char::is_whitespace).unwrap_or(suffix.len());
                if let Some(next) = annotations.peek()
                    && next.start >= a.end
                    && sign.text.is_char_boundary(next.start)
                {
                    word_len = word_len.min(next.start - offset);
                }
            }
        }
        let u = unit(ctx, &rest[..word_len], pictures, width - 2.0 * PAD);
        if !line.is_empty() && x + u.width + PAD > width {
            finish_line(&mut out, &mut line, &mut y);
            x = PAD;
        }
        let next = x + u.width;
        line.push((x, u));
        x = next;
        offset += word_len;
    }
    finish_line(&mut out, &mut line, &mut y);
    out.height = y - LINE_GAP + PAD;
    out
}
