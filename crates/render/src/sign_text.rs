//! Shared layout for native sign text. Text and pictures travel as one unit when a line wraps.

use deckcraft_geom::Rect;
use deckcraft_model::{
    MediaId, Shape, SignPicture, SignText,
    resolve::Ctx,
    text::{Align, Run, TextBody},
};
use deckcraft_text::{NoFields, Opts, TextLayout};

const PAD: f64 = 10.0;
const LABEL_HEIGHT: f64 = 20.0;
const PICTURE_TO_FONT: f64 = 2.25;
const PICTURE_GAP: f64 = 4.0;
const LINE_GAP: f64 = 5.0;
pub const MAX_TEXT_BYTES: usize = 8_192;
pub const MAX_PICTURES_PER_ANNOTATION: usize = 8;

pub struct Layout {
    pub width: f64,
    pub height: f64,
    /// Word or phrase targets in layout coordinates, with UTF-8 byte ranges.
    pub words: Vec<(std::ops::Range<usize>, Rect)>,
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
    picture_gap: f64,
    align: Option<Align>,
    range: std::ops::Range<usize>,
}

fn picture_width(p: &SignPicture, height: f64) -> f64 {
    if p.aspect.is_finite() && p.aspect > 0.0 { p.aspect.min(100_000.0) * height } else { height }
}

fn unit<'a>(ctx: &Ctx, text: &str, start: usize, sign: &SignText, pictures: &'a [SignPicture], available: f64) -> Unit<'a> {
    let styles = &sign.styles;
    let mut body = TextBody::from_text(text);
    body.body.inset_l = Some(0.0);
    body.body.inset_r = Some(0.0);
    body.body.inset_t = Some(0.0);
    body.body.inset_b = Some(0.0);
    body.body.wrap = Some(false);
    for para in &mut body.paragraphs {
        para.props.align = Some(Align::Left);
        para.def_props.size = Some(16.0);
    }
    if let Some(para) = body.paragraphs.first_mut() {
        let mut runs = Vec::new();
        let mut cursor = 0;
        for style in styles.iter().skip_while(|style| style.end <= start).take_while(|style| style.start < start + text.len()) {
            let from = style.start.saturating_sub(start).max(cursor);
            let to = style.end.saturating_sub(start).min(text.len());
            if let Some(segment) = text.get(from..to).filter(|s| !s.is_empty()) {
                if cursor < from {
                    runs.push(Run::new(&text[cursor..from]));
                }
                runs.push(Run::with(segment, style.props.clone()));
                cursor = to;
            }
        }
        if cursor < text.len() {
            runs.push(Run::new(&text[cursor..]));
        }
        para.runs = runs;
    }
    let rect = Rect::new(0.0, 0.0, 1_000_000.0, LABEL_HEIGHT);
    let label = deckcraft_text::layout(ctx, &Shape::default(), &body, &Opts { rect, fields: &NoFields, prompt_color: None, no_shrink: false });
    let text_width = label.content_width.max(0.0);
    let gaps = PICTURE_GAP * pictures.len().saturating_sub(1) as f64;
    let font_size = label.runs.iter().map(|run| run.size).fold(0.0, f64::max);
    let picture_scale = scale_or_default(sign.picture_scale, 0.25);
    let height = font_size.max(1.0) * PICTURE_TO_FONT * picture_scale;
    let natural = pictures.iter().map(|picture| picture_width(picture, height)).sum::<f64>();
    let scale = if natural > 0.0 { ((available - gaps).max(1.0) / natural).min(1.0) } else { 0.0 };
    let align = styles.iter().find(|style| style.start <= start && start < style.end).and_then(|style| style.align);
    Unit {
        body,
        label,
        text_width,
        width: text_width.max(natural * scale + gaps),
        pictures,
        picture_height: height * scale,
        picture_gap: if pictures.is_empty() { 0.0 } else { font_size * scale_or_default(sign.picture_gap, 0.0) },
        align,
        range: start..start + text.len(),
    }
}

fn scale_or_default(value: f64, min: f64) -> f64 {
    if value.is_finite() { value.clamp(min, 4.0) } else { 1.0 }
}
fn finish_line(out: &mut Layout, line: &mut Vec<(f64, Unit<'_>)>, y: &mut f64, width: f64, wrapped: bool, sign: &SignText) {
    let baseline = |unit: &Unit| unit.label.lines.first().map_or(0.0, |l| l.baseline);
    let max_baseline = line.iter().map(|(_, unit)| baseline(unit)).fold(0.0, f64::max);
    // Align text baselines, then position every image relative to its own label.
    let text_y = *y + line.iter().map(|(_, u)| u.picture_height + u.picture_gap - (max_baseline - baseline(u))).fold(0.0, f64::max);
    let slack = line.last().map_or(0.0, |(x, unit)| (width - PAD - x - unit.width).max(0.0));
    let align = line.first().and_then(|(_, unit)| unit.align);
    let shift = match align {
        Some(Align::Center) => slack / 2.0,
        Some(Align::Right) => slack,
        _ => 0.0,
    };
    let extra_gap = if wrapped && align == Some(Align::Justify) && line.len() > 1 { slack / (line.len() - 1) as f64 } else { 0.0 };
    let mut text_height = LABEL_HEIGHT;
    for (i, (x, unit)) in line.drain(..).enumerate() {
        let x = x + shift + i as f64 * extra_gap;
        let images_width = unit.pictures.iter().map(|p| picture_width(p, unit.picture_height)).sum::<f64>()
            + PICTURE_GAP * unit.pictures.len().saturating_sub(1) as f64;
        let mut image_x = x + (unit.width - images_width) / 2.0;
        let offset = max_baseline - baseline(&unit);
        let image_bottom = text_y + offset - unit.picture_gap;
        let image_top = image_bottom - unit.picture_height;
        for pic in unit.pictures {
            let w = picture_width(pic, unit.picture_height);
            out.pictures.push((pic.media, Rect::new(image_x, image_top, image_x + w, image_bottom)));
            image_x += w + PICTURE_GAP;
        }
        text_height = text_height.max(unit.label.content_height + offset);
        out.words.push((unit.range, Rect::new(x, image_top, x + unit.width, text_y + offset + unit.label.content_height)));
        out.labels.push(Label {
            body: unit.body,
            rect: unit.label.inner,
            text: unit.label,
            x: x + (unit.width - unit.text_width) / 2.0,
            y: text_y + offset,
        });
        out.width = out.width.max(x + unit.width + PAD);
    }
    *y = text_y + text_height + LINE_GAP * scale_or_default(sign.line_spacing, 0.0);
}

pub fn layout(ctx: &Ctx, sign: &SignText) -> Layout {
    let width = if sign.width.is_finite() { sign.width.clamp(60.0, 4000.0) } else { 360.0 };
    let mut out = Layout { width, height: 0.0, words: Vec::new(), labels: Vec::new(), pictures: Vec::new() };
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
            finish_line(&mut out, &mut line, &mut y, width, false, sign);
            x = PAD;
            offset += if rest.starts_with("\r\n") { 2 } else { 1 };
            continue;
        }
        if ch.is_whitespace() {
            let font =
                sign.styles.iter().find(|style| style.start <= offset && offset < style.end).and_then(|style| style.props.size).unwrap_or(16.0);
            x += font.clamp(1.0, 4000.0) * if ch == '\t' { 1.0 } else { 0.25 } * scale_or_default(sign.word_spacing, 0.0);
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
        let u = unit(ctx, &rest[..word_len], offset, sign, pictures, width - 2.0 * PAD);
        if !line.is_empty() && x + u.width + PAD > width {
            finish_line(&mut out, &mut line, &mut y, width, true, sign);
            x = PAD;
        }
        let next = x + u.width;
        line.push((x, u));
        x = next;
        offset += word_len;
    }
    finish_line(&mut out, &mut line, &mut y, width, false, sign);
    out.height = (y - LINE_GAP * scale_or_default(sign.line_spacing, 0.0) + PAD).max(sign.min_height.clamp(0.0, 100000.0));
    out
}
