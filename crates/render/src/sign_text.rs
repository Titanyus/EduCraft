//! Shared layout for native sign text. Text and pictures travel as one unit when a line wraps.

use deckcraft_geom::Rect;
use deckcraft_model::{
    MediaId, Shape, SignPicture, SignStyle, SignText,
    resolve::Ctx,
    text::{Align, Run, TextBody},
};
use deckcraft_text::{LineInfo, NoFields, Opts, TextLayout};

const PAD: f64 = 10.0;
const LABEL_HEIGHT: f64 = 20.0;
const PICTURE_TO_FONT: f64 = 2.25;
const PICTURE_GAP: f64 = 4.0;
const LINE_GAP: f64 = 5.0;
/// Visible letters above and below the baseline, in font sizes. The part below is half a
/// descender: the same for every word, so typing a `g` does not move the text.
const CAP_HEIGHT: f64 = 0.72;
const DESCENT: f64 = 0.1;
pub const MAX_TEXT_BYTES: usize = 8_192;
pub const MAX_PICTURES_PER_ANNOTATION: usize = 8;

pub struct Layout {
    pub width: f64,
    pub height: f64,
    /// Word or phrase targets in layout coordinates, with UTF-8 byte ranges.
    pub words: Vec<(std::ops::Range<usize>, Rect)>,
    /// The drawn text, one label per word or phrase in the order of `words`.
    pub labels: Vec<Label>,
    /// The drawn sign pictures in layout coordinates.
    pub pictures: Vec<(MediaId, Rect)>,
    rows: Vec<Row>,
}

/// One visual line: its labels and where its text stands.
struct Row {
    labels: std::ops::Range<usize>,
    source: std::ops::Range<usize>,
    /// Where text would begin on a row without labels.
    start_x: f64,
    top: f64,
    baseline: f64,
    bottom: f64,
    /// Where the pictures or letters of the row visibly begin and end.
    ink: (f64, f64),
}

/// One word or phrase as it is drawn.
pub struct Label {
    pub body: TextBody,
    pub text: TextLayout,
    pub rect: Rect,
    /// Where the label's box begins in layout coordinates.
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
    font_size: f64,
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
    // The layout reads insets, wrapping and anchor from the shape, not from the body beside it.
    let shape = Shape { text: Some(body.clone()), text_box: true, ..Default::default() };
    let label = deckcraft_text::layout(ctx, &shape, &body, &Opts { rect, fields: &NoFields, prompt_color: None, no_shrink: false });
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
        font_size,
        align,
        range: start..start + text.len(),
    }
}

fn scale_or_default(value: f64, min: f64) -> f64 {
    if value.is_finite() { value.clamp(min, 4.0) } else { 1.0 }
}
fn finish_line(
    out: &mut Layout,
    line: &mut Vec<(f64, Unit<'_>)>,
    y: &mut f64,
    width: f64,
    wrapped: bool,
    sign: &SignText,
    source: std::ops::Range<usize>,
) {
    let baseline = |unit: &Unit| unit.label.lines.first().map_or(0.0, |l| l.baseline);
    let max_baseline = line.iter().map(|(_, unit)| baseline(unit)).fold(0.0, f64::max);
    // Align text baselines, then position every image relative to its own label.
    let text_y = *y + line.iter().map(|(_, u)| u.picture_height + u.picture_gap - (max_baseline - baseline(u))).fold(0.0, f64::max);
    let slack = line.last().map_or(0.0, |(x, unit)| (width - PAD - x - unit.width).max(0.0));
    let align = line.first().map_or_else(|| style_near(sign, source.start).and_then(|style| style.align), |(_, unit)| unit.align);
    let first_label = out.labels.len();
    let shift = match align {
        Some(Align::Center) => slack / 2.0,
        Some(Align::Right) => slack,
        _ => 0.0,
    };
    let extra_gap = if wrapped && align == Some(Align::Justify) && line.len() > 1 { slack / (line.len() - 1) as f64 } else { 0.0 };
    let mut text_height = LABEL_HEIGHT;
    let row_baseline = text_y + max_baseline;
    let mut ink: Option<(f64, f64)> = None;
    for (i, (x, unit)) in line.drain(..).enumerate() {
        let x = x + shift + i as f64 * extra_gap;
        let images_width = unit.pictures.iter().map(|p| picture_width(p, unit.picture_height)).sum::<f64>()
            + PICTURE_GAP * unit.pictures.len().saturating_sub(1) as f64;
        let mut image_x = x + (unit.width - images_width) / 2.0;
        let offset = max_baseline - baseline(&unit);
        let image_bottom = text_y + offset - unit.picture_gap;
        let image_top = image_bottom - unit.picture_height;
        let top = if unit.pictures.is_empty() { row_baseline - CAP_HEIGHT * unit.font_size } else { image_top };
        let bottom = row_baseline + DESCENT * unit.font_size;
        ink = Some(ink.map_or((top, bottom), |ink| (ink.0.min(top), ink.1.max(bottom))));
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
    out.rows.push(Row {
        labels: first_label..out.labels.len(),
        source,
        start_x: match align {
            Some(Align::Center) => width / 2.0,
            Some(Align::Right) => width - PAD,
            _ => PAD,
        },
        top: text_y,
        baseline: text_y + if max_baseline > 0.0 { max_baseline } else { text_height * 0.8 },
        bottom: text_y + text_height,
        ink: ink.unwrap_or((text_y, text_y + text_height)),
    });
    *y = text_y + text_height + LINE_GAP * scale_or_default(sign.line_spacing, 0.0);
}

fn space_width(sign: &SignText, offset: usize, ch: char) -> f64 {
    let font = sign.styles.iter().find(|style| style.start <= offset && offset < style.end).and_then(|style| style.props.size).unwrap_or(16.0);
    font.clamp(1.0, 4000.0) * if ch == '\t' { 1.0 } else { 0.25 } * scale_or_default(sign.word_spacing, 0.0)
}

/// The style at `offset`, else the one before it: what an empty line there looks like.
pub fn style_near(sign: &SignText, offset: usize) -> Option<&SignStyle> {
    sign.styles.iter().rfind(|style| style.start < offset || (style.start == 0 && offset == 0))
}

/// The words of `sign` as ordinary text lines, for the caret, the text selection and hit testing.
/// Paragraphs are the lines of the text, positions count characters, coordinates are the layout's.
pub fn text_layout(sign: &SignText, layout: &Layout) -> TextLayout {
    let mut out = TextLayout { inner: Rect::new(PAD, PAD, layout.width - PAD, layout.height - PAD), font_scale: 1.0, ..Default::default() };
    let mut start = 0;
    let mut last_source_end = None;
    for row in &layout.rows {
        // A wrapped row goes on in its paragraph, right where the row before it ended.
        let wraps = last_source_end == Some(row.source.start) && row.source.start > 0;
        if !wraps {
            start = 0;
            out.para_lines.push((out.lines.len(), 0));
            out.boundaries.push(vec![true]);
        }
        last_source_end = Some(row.source.end);
        let para = out.para_lines.len().saturating_sub(1);
        let mut line = LineInfo {
            para,
            start,
            end: start,
            top: row.top,
            baseline: row.baseline,
            bottom: row.bottom,
            caret_x: Vec::new(),
            column: 0,
            rtl: false,
            levels: Vec::new(),
            edges: Vec::new(),
            boundary: Vec::new(),
            extent: (row.start_x, row.start_x),
            start_offset: 0.0,
        };
        let mut at = row.source.start;
        let mut right = None;
        for index in row.labels.clone() {
            let (Some(label), Some((range, _))) = (layout.labels.get(index), layout.words.get(index)) else { continue };
            push_spaces(&mut line, sign, at..range.start, right, Some(label.x));
            let shaped = label.text.lines.first();
            for (k, _) in sign.text.get(range.clone()).unwrap_or_default().chars().enumerate() {
                let edge = shaped.and_then(|l| l.edges.get(k)).map_or((label.text.content_width, label.text.content_width), |e| *e);
                line.edges.push((label.x + edge.0, label.x + edge.1));
                line.levels.push(shaped.and_then(|l| l.levels.get(k)).copied().unwrap_or(0));
                line.boundary.push(shaped.and_then(|l| l.boundary.get(k)).copied().unwrap_or(true));
            }
            right = Some(label.x + label.text.content_width);
            at = range.end;
        }
        push_spaces(&mut line, sign, at..row.source.end, right.or(Some(row.start_x)), None);
        line.end = start + line.edges.len();
        start = line.end;
        let leading = |(k, e): (usize, &(f64, f64))| if line.levels.get(k).is_some_and(|l| l % 2 == 1) { e.1 } else { e.0 };
        line.caret_x = line.edges.iter().enumerate().map(leading).collect();
        let end_x = match (line.edges.last(), line.levels.last()) {
            (Some(e), Some(l)) => {
                if l % 2 == 1 {
                    e.0
                } else {
                    e.1
                }
            }
            _ => row.start_x,
        };
        line.caret_x.push(end_x);
        if !line.edges.is_empty() {
            line.extent = line.edges.iter().fold((f64::MAX, f64::MIN), |x, e| (x.0.min(e.0), x.1.max(e.1)));
        }
        if let Some(b) = out.boundaries.last_mut() {
            b.pop();
            b.extend(line.boundary.iter().copied());
            b.push(true);
        }
        if let Some(lines) = out.para_lines.last_mut() {
            lines.1 += 1;
        }
        out.content_width = out.content_width.max(line.extent.1 - line.extent.0);
        out.lines.push(line);
    }
    out.content_height = out.lines.last().map_or(0.0, |l| l.bottom - PAD);
    out
}

/// Boxes for the white space in `range`: spread between its neighbours, else at its natural width.
fn push_spaces(line: &mut LineInfo, sign: &SignText, range: std::ops::Range<usize>, left: Option<f64>, right: Option<f64>) {
    let from = range.start;
    let text = sign.text.get(range).unwrap_or_default();
    let count = text.chars().count();
    let widths: Vec<f64> = text.char_indices().map(|(i, ch)| space_width(sign, from + i, ch)).collect();
    let (mut x, step) = match (left, right) {
        (Some(left), Some(right)) => (left, Some((right - left).max(0.0) / count.max(1) as f64)),
        (Some(left), None) => (left, None),
        (None, right) => (right.unwrap_or(PAD) - widths.iter().sum::<f64>(), None),
    };
    for width in widths {
        let next = x + step.unwrap_or(width);
        line.edges.push((x, next));
        line.levels.push(0);
        line.boundary.push(true);
        x = next;
    }
}

pub fn layout(ctx: &Ctx, sign: &SignText) -> Layout {
    let width = if sign.width.is_finite() { sign.width.clamp(60.0, 4000.0) } else { 360.0 };
    layout_in(ctx, sign, width, sign.min_height)
}

/// `sign` in a table cell of this size: the cell gives the width, and the least height to fill.
pub fn cell_layout(ctx: &Ctx, sign: &SignText, width: f64, height: f64) -> Layout {
    layout_in(ctx, sign, if width.is_finite() { width.clamp(2.0 * PAD, 4000.0) } else { 360.0 }, height)
}

fn layout_in(ctx: &Ctx, sign: &SignText, width: f64, min_height: f64) -> Layout {
    let mut out = Layout { width, height: 0.0, words: Vec::new(), labels: Vec::new(), pictures: Vec::new(), rows: Vec::new() };
    let mut line = Vec::new();
    let (mut x, mut y) = (PAD, PAD);
    let mut annotations = sign.annotations.iter().peekable();
    let mut end = sign.text.len().min(MAX_TEXT_BYTES);
    while !sign.text.is_char_boundary(end) {
        end -= 1;
    }
    let mut offset = 0;
    let mut row_start = 0;
    while offset < end {
        let rest = &sign.text[offset..end];
        let Some(ch) = rest.chars().next() else { break };
        if matches!(ch, '\r' | '\n') {
            finish_line(&mut out, &mut line, &mut y, width, false, sign, row_start..offset);
            x = PAD;
            offset += if rest.starts_with("\r\n") { 2 } else { 1 };
            row_start = offset;
            continue;
        }
        if ch.is_whitespace() {
            x += space_width(sign, offset, ch);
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
                if !a.hidden {
                    pictures = &a.pictures[..a.pictures.len().min(MAX_PICTURES_PER_ANNOTATION)];
                }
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
            finish_line(&mut out, &mut line, &mut y, width, true, sign, row_start..offset);
            x = PAD;
            row_start = offset;
        }
        let next = x + u.width;
        line.push((x, u));
        x = next;
        offset += word_len;
    }
    finish_line(&mut out, &mut line, &mut y, width, false, sign, row_start..end);
    out.height = (y - LINE_GAP * scale_or_default(sign.line_spacing, 0.0) + PAD).max(min_height.clamp(0.0, 100000.0));
    center_vertically(&mut out);
    out
}

/// Leave the same visible space above the first row and below the last.
fn center_vertically(out: &mut Layout) {
    let (Some(first), Some(last)) = (out.rows.first(), out.rows.last()) else { return };
    let shift = (out.height - first.ink.0 - last.ink.1) / 2.0;
    for rect in out.words.iter_mut().map(|(_, rect)| rect).chain(out.pictures.iter_mut().map(|(_, rect)| rect)) {
        rect.y0 += shift;
        rect.y1 += shift;
    }
    for label in &mut out.labels {
        label.y += shift;
    }
    for row in &mut out.rows {
        for y in [&mut row.top, &mut row.baseline, &mut row.bottom, &mut row.ink.0, &mut row.ink.1] {
            *y += shift;
        }
    }
}
