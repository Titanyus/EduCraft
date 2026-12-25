//! Native sign-text creation and editing through the command registry.

use deckcraft_color::SchemeSlot;
use deckcraft_geom::Xfrm;
use deckcraft_model::{
    ColorRef, Fill, Geom, Line, MediaId, Presentation, Shape, ShapeId, ShapeKind, SignAnnotation, SignPicture, SignStyle, SignText,
    resolve::{self, Ctx},
};
use deckcraft_render::sign_text::{MAX_PICTURES_PER_ANNOTATION, MAX_TEXT_BYTES};
use serde::Deserialize;
use serde_json::{Value, json};
use unicode_segmentation::UnicodeSegmentation;

use super::sign_library::Alphabet;
use super::{CommandSpec, always, bad, cmd, has_selection, has_slide, id_param, xfrm_of};
use crate::{Result, Session, Target};

const CREATE: &str = "signtext.create";
const CONVERT: &str = "signtext.convert";
const SET: &str = "signtext.set";
const INSPECT: &str = "signtext.inspect";
const REFRESH: &str = "signtext.refresh";
const HIDE: &str = "signtext.hideSign";
const TO_TEXT: &str = "signtext.toText";
const NO_SIGN_CELL: &str = "Dieses Tabellenfeld enthält keinen Gebärdentext.";

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "signtext.create",
            "Gebärdentext einfügen",
            [],
            None,
            "{text?: without it an empty object opens for typing, library?: local image folder, alphabet?: pms|fingeralphabet (pictures for the initials of names, default pms), x?, y?, width?, framed?, cornerRadius?: pt, frameWidth?: pt (line of the frame), pictureScale?: 0.25-4 (1 = 100 %), wordSpacing?: 0-4 (1 = 100 %), lineSpacing?: 0-4 (1 = 100 %), pictureGap?: 0-4 (from pictures to text, 0.25 = 25 %), annotations?: [{start,end,pictures:[{signId,media}]}], dictionary?, images?: object mapping sign IDs to embedded media IDs, assign?: {phrase,media}, look?: from signtext.look} → {id, unresolved}",
            has_slide,
            create
        ),
        cmd!(
            "signtext.convert",
            "In Gebärdentext umwandeln",
            [],
            None,
            "{id?: a text box (an empty one opens for typing), framed?, library?: local image folder, alphabet?: pms|fingeralphabet (pictures for the initials of names, default pms), annotations?, dictionary?, images?, look?: from signtext.look} → {id, unresolved}",
            has_selection,
            convert
        ),
        cmd!(
            "signtext.set",
            "Gebärdentext bearbeiten",
            [],
            None,
            "{id?, cell?: [r, c] of a table (without it and without text the options go to all its sign text), text?, library?, alphabet?, width?, framed?, cornerRadius?: pt, frameWidth?: pt (line of the frame), pictureScale?: 0.25-4 (1 = 100 %), wordSpacing?: 0-4 (1 = 100 %), lineSpacing?: 0-4 (1 = 100 %), pictureGap?: 0-4 (from pictures to text, 0.25 = 25 %), annotations?, dictionary?, images?, assign?: {phrase,media}} → {id, unresolved}",
            has_selection,
            set
        ),
        cmd!(query "signtext.inspect", "Gebärdentext prüfen", [], None, "{id?, cell?: [r, c] of a table} → original text, picture annotations and layout options", has_selection, inspect),
        cmd!(query "signtext.alternatives", "Alternative Gebärden suchen", [], None,
            "{id?, cell?: [r, c] of a table, start, end, library, alphabet?} → possible images for a word or phrase", has_selection, alternatives),
        cmd!(query "signtext.checkLibrary", "Gebärdenordner prüfen", [], None,
            "{library, alphabet?} → {pictures: count, problems: [{key, reason: unreadable, noWord or letterName}]}: pictures no text can show", always, check_library),
        cmd!(query "signtext.search", "Gebärden suchen", [], None,
            "{query, library, alphabet?, limit?: 1-16 (default 3)} → the best matching images of the whole folder, best first", has_slide, search),
        cmd!(
            "signtext.replaceSign",
            "Gebärdenbild ersetzen",
            [],
            None,
            "{id?, cell?: [r, c] of a table, start, end, library, key: from signtext.alternatives or signtext.search, alphabet?, add?: bool (put it beside the word's other pictures, at most 8)} → {id}",
            has_selection,
            replace_sign
        ),
        cmd!(
            "signtext.removeSign",
            "Gebärde entfernen",
            [],
            None,
            "{id?, cell?, start, end, index (which of the word's pictures, counted from 0)} → {id}",
            has_selection,
            remove_sign
        ),
        cmd!(
            "signtext.hideSign",
            "Gebärde ausblenden",
            [],
            None,
            "{id?, cell?: [r, c] of a table, start, end, hidden?: bool (default true; false shows the same picture again), library?: local image folder to look up a word that had no picture, alphabet?} → {id}",
            has_selection,
            hide_sign
        ),
        cmd!(
            "signtext.toText",
            "In normalen Text umwandeln",
            [],
            None,
            "{id?} → {id} of the same object as a text box; its sign pictures are removed",
            has_selection,
            to_text
        ),
        // Completes what was just typed, so it belongs to that edit and is no undo step of its own.
        CommandSpec {
            id: "signtext.refresh",
            label: "Gebärdenbilder ergänzen",
            menu: &[],
            shortcut: None,
            params: "{id?, library, alphabet?} — add pictures to the words that have none; not an undo step → {id, unresolved}",
            enabled: has_selection,
            run: refresh,
            journal: false,
            undoable: false,
        },
    ]
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PictureInput {
    sign_id: String,
    media: MediaId,
}

#[derive(Deserialize)]
struct AnnotationInput {
    start: usize,
    end: usize,
    pictures: Vec<PictureInput>,
}

fn picture(doc: &Presentation, p: PictureInput, command: &str) -> Result<SignPicture> {
    if p.sign_id.trim().is_empty() {
        return Err(bad(command, "Die Gebärden-ID darf nicht leer sein."));
    }
    let item =
        doc.media(p.media).filter(|m| m.link.is_none()).ok_or_else(|| bad(command, "Das Gebärdenbild muss in der Präsentation eingebettet sein."))?;
    let (w, h) = deckcraft_render::natural_size(&item.data).ok_or_else(|| bad(command, "Das Gebärdenbild muss eine lesbare Rastergrafik sein."))?;
    Ok(SignPicture { sign_id: p.sign_id, media: p.media, aspect: w / h })
}

fn pictures(doc: &Presentation, params: &Value, sign: &mut SignText, command: &str) -> Result<Vec<Value>> {
    let mut unresolved = Vec::new();
    if let Some(value) = params.get("annotations") {
        if params.get("dictionary").is_some() || params.get("images").is_some() {
            return Err(bad(command, "supply annotations or dictionary and images"));
        }
        let entries: Vec<AnnotationInput> = serde_json::from_value(value.clone()).map_err(|e| bad(command, format!("invalid annotations: {e}")))?;
        sign.annotations.clear();
        let range_starts: std::collections::HashSet<_> = sign.text.unicode_word_indices().map(|(i, _)| i).collect();
        let range_ends: std::collections::HashSet<_> = sign.text.unicode_word_indices().map(|(i, w)| i + w.len()).collect();
        for entry in entries {
            let surface = sign
                .text
                .get(entry.start..entry.end)
                .filter(|surface| !surface.contains(['\n', '\r']) && !surface.is_empty())
                .ok_or_else(|| bad(command, "annotation must cover a valid range on one line"))?;
            if !range_starts.contains(&entry.start) || !range_ends.contains(&entry.end) {
                return Err(bad(command, format!("annotation must cover whole words at byte {}", entry.start)));
            }
            if entry.pictures.is_empty() || entry.pictures.len() > MAX_PICTURES_PER_ANNOTATION {
                return Err(bad(command, "an annotation must contain one to eight pictures"));
            }
            let images = entry.pictures.into_iter().map(|p| picture(doc, p, command)).collect::<Result<_>>()?;
            sign.annotations.push(SignAnnotation {
                start: entry.start,
                end: entry.start + surface.len(),
                pictures: images,
                ambiguous: false,
                hidden: false,
            });
        }
        sign.annotations.sort_by_key(|a| a.start);
        if sign.annotations.windows(2).any(|p| p[0].end > p[1].start) {
            return Err(bad(command, "annotations must not overlap"));
        }
    } else if params.get("dictionary").is_some() || params.get("images").is_some() {
        let dictionary = params.get("dictionary").and_then(Value::as_object).ok_or_else(|| bad(command, "dictionary must be an object"))?;
        let images = params.get("images").and_then(Value::as_object).ok_or_else(|| bad(command, "images must be an object"))?;
        let mut retained = sign.annotations.iter().peekable();
        let mut assigned = Vec::new();
        for span in super::signs::spans(&sign.text, dictionary)? {
            while retained.peek().is_some_and(|a| a.end <= span.start) {
                retained.next();
            }
            if retained.peek().is_some_and(|a| span.end > a.start) {
                continue;
            }
            if let [sign_id] = span.candidates.as_slice()
                && let Some(media) = images.get(*sign_id)
            {
                let media = serde_json::from_value(media.clone()).map_err(|e| bad(command, format!("invalid media ID: {e}")))?;
                let image = picture(doc, PictureInput { sign_id: (*sign_id).into(), media }, command)?;
                assigned.push(SignAnnotation { start: span.start, end: span.end, pictures: vec![image], ambiguous: false, hidden: false });
                continue;
            }
            unresolved.push(json!({"start": span.start, "end": span.end, "candidates": span.candidates}));
        }
        sign.annotations.extend(assigned);
        sign.annotations.sort_by_key(|a| a.start);
    }
    Ok(unresolved)
}

/// Byte lengths of the start and the end that `old` and `new` share.
fn common_ends(old: &str, new: &str) -> (usize, usize) {
    let prefix = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).map(|(ch, _)| ch.len_utf8()).sum::<usize>();
    let suffix = old[prefix..].chars().rev().zip(new[prefix..].chars().rev()).take_while(|(a, b)| a == b).map(|(ch, _)| ch.len_utf8()).sum::<usize>();
    (prefix, suffix)
}

/// Keep ranges on unchanged words before and after the edit. The changed middle is reassigned
/// explicitly or on the next catalog lookup, so an old sign cannot land on a changed word.
fn update_text(sign: &mut SignText, text: &str) {
    if text == sign.text {
        return;
    }
    let (prefix, suffix) = common_ends(&sign.text, text);
    let first = sign.styles.first().cloned();
    let old_tail = sign.text.len() - suffix;
    let new_tail = text.len() - suffix;
    let mut styles = Vec::new();
    for style in &sign.styles {
        let end = style.end.min(prefix);
        if style.start < end {
            styles.push(SignStyle { end, ..style.clone() });
        }
    }
    if prefix < new_tail
        && let Some(style) = sign.styles.iter().find(|r| r.start <= prefix && prefix < r.end).or_else(|| sign.styles.last())
    {
        styles.push(SignStyle { start: prefix, end: new_tail, ..style.clone() });
    }
    for style in &sign.styles {
        let start = style.start.max(old_tail);
        if start < style.end && style.end <= sign.text.len() {
            styles.push(SignStyle { start: new_tail + (start - old_tail), end: new_tail + (style.end - old_tail), ..style.clone() });
        }
    }
    sign.styles = styles;
    if text.is_empty() {
        sign.styles.extend(first.map(|style| SignStyle { start: 0, end: 0, ..style }));
    }
    move_annotations(sign, text);
    sign.text = text.to_owned();
}

/// Move the pictures of `sign` along to `text`, dropping those of words the edit touched.
pub(super) fn move_annotations(sign: &mut SignText, text: &str) {
    let (prefix, suffix) = common_ends(&sign.text, text);
    let old_tail = sign.text.len() - suffix;
    let new_tail = text.len() - suffix;
    let starts: std::collections::HashSet<_> = text.unicode_word_indices().map(|(i, _)| i).collect();
    let ends: std::collections::HashSet<_> = text.unicode_word_indices().map(|(i, w)| i + w.len()).collect();
    let whole = |start: usize, end: usize| starts.contains(&start) && ends.contains(&end);
    let old = std::mem::take(&mut sign.annotations);
    // Where the search goes on for words between two separate changes (Replace All).
    let mut next = prefix;
    for mut a in old {
        let Some(surface) = sign.text.get(a.start..a.end).filter(|s| !s.is_empty()) else { continue };
        let start = if a.end <= prefix {
            Some(a.start)
        } else if a.start >= old_tail {
            Some(new_tail + a.start - old_tail)
        } else {
            let middle = text.get(next..new_tail).unwrap_or_default();
            middle.match_indices(surface).map(|(i, _)| next + i).find(|i| whole(*i, i + surface.len()))
        };
        let Some(start) = start.filter(|start| whole(*start, start + surface.len())) else { continue };
        a.end = start + surface.len();
        a.start = start;
        next = next.max(a.end);
        sign.annotations.push(a);
    }
}

/// Refit the boxes of the sign text on slide `index` whose text differs from `before`.
pub(super) fn refit_changed(doc: &mut Presentation, index: usize, before: &deckcraft_model::Slide) {
    let mut fitted = Vec::new();
    if let Some(slide) = doc.slides.get(index)
        && let Some(ctx) = Ctx::for_slide(doc, slide)
    {
        deckcraft_model::walk(&before.shapes, &mut |old, _| {
            let sign = deckcraft_model::find_shape(&slide.shapes, old.id).and_then(|sh| sh.sign_text.as_ref());
            if let Some(sign) = sign.filter(|sign| old.sign_text.as_ref() != Some(sign)) {
                let mut shape = old.clone();
                place(&ctx, &mut shape, sign.clone(), false);
                fitted.push(shape);
            }
        });
    }
    let Some(slide) = doc.slides.get_mut(index).map(std::sync::Arc::make_mut) else { return };
    for shape in fitted {
        if let Some(target) = deckcraft_model::find_shape_mut(&mut slide.shapes, shape.id) {
            *target = shape;
        }
    }
}

pub(super) fn options(doc: &Presentation, p: &Value, sign: &mut SignText, command: &str) -> Result<Vec<Value>> {
    if let Some(value) = p.get("text") {
        let text =
            value.as_str().filter(|s| s.len() <= MAX_TEXT_BYTES).ok_or_else(|| bad(command, "Der Text darf höchstens 8192 UTF-8-Bytes umfassen."))?;
        update_text(sign, text);
    }
    if sign.text.len() > MAX_TEXT_BYTES {
        return Err(bad(command, "Der Text überschreitet 8192 UTF-8-Bytes."));
    }
    if let Some(value) = p.get("width") {
        sign.width =
            value.as_f64().filter(|w| (60.0..=4000.0).contains(w)).ok_or_else(|| bad(command, "Die Breite muss zwischen 60 und 4000 pt liegen."))?;
    }
    if let Some(value) = p.get("framed") {
        sign.framed = value.as_bool().ok_or_else(|| bad(command, "framed must be a boolean"))?;
    }
    if let Some(value) = p.get("cornerRadius") {
        sign.corner_radius =
            value.as_f64().filter(|v| (0.0..=200.0).contains(v)).ok_or_else(|| bad(command, "Der Eckradius muss zwischen 0 und 200 pt liegen."))?;
    }
    if let Some(value) = p.get("pictureScale") {
        sign.picture_scale =
            value.as_f64().filter(|v| (0.25..=4.0).contains(v)).ok_or_else(|| bad(command, "Die Bildgröße muss zwischen 25 und 400 % liegen."))?;
    }
    if let Some(value) = p.get("wordSpacing") {
        sign.word_spacing =
            value.as_f64().filter(|v| (0.0..=4.0).contains(v)).ok_or_else(|| bad(command, "Der Wortabstand muss zwischen 0 und 400 % liegen."))?;
    }
    if let Some(value) = p.get("lineSpacing") {
        sign.line_spacing =
            value.as_f64().filter(|v| (0.0..=4.0).contains(v)).ok_or_else(|| bad(command, "Zeilenabstand muss zwischen 0 und 400 % liegen"))?;
    }
    if let Some(value) = p.get("pictureGap") {
        sign.picture_gap =
            value.as_f64().filter(|v| (0.0..=4.0).contains(v)).ok_or_else(|| bad(command, "Bildabstand muss zwischen 0 und 400 % liegen"))?;
    }
    let unresolved = pictures(doc, p, sign, command)?;
    if let Some(value) = p.get("assign") {
        let phrase = value
            .get("phrase")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.contains(['\n', '\r']))
            .ok_or_else(|| bad(command, "Gib ein Wort oder eine Wortgruppe in einer Zeile ein."))?;
        let starts: std::collections::HashSet<_> = sign.text.unicode_word_indices().map(|(i, _)| i).collect();
        let ends: std::collections::HashSet<_> = sign.text.unicode_word_indices().map(|(i, w)| i + w.len()).collect();
        let mut matches = sign.text.match_indices(phrase).map(|(i, _)| i).filter(|i| starts.contains(i) && ends.contains(&(i + phrase.len())));
        let start = matches.next().ok_or_else(|| bad(command, "Der Ausdruck kommt im Text nicht als vollständiges Wort oder Wortgruppe vor."))?;
        if matches.next().is_some() {
            return Err(bad(command, "Der Ausdruck kommt mehrfach vor. Klicke direkt auf das gewünschte Wort."));
        }
        let end = start + phrase.len();
        let media = value
            .get("media")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .map(MediaId)
            .ok_or_else(|| bad(command, "Wähle ein eingebettetes Gebärdenbild aus."))?;
        let image = picture(doc, PictureInput { media, sign_id: phrase.into() }, command)?;
        sign.annotations.retain(|a| a.end <= start || a.start >= end);
        sign.annotations.push(SignAnnotation { start, end, pictures: vec![image], ambiguous: false, hidden: false });
        sign.annotations.sort_by_key(|a| a.start);
    }
    Ok(unresolved)
}

/// Keep the opposite handle fixed when the content forces a larger frame.
pub(crate) fn resize_frame(doc: &mut Presentation, sel: &crate::Selection, id: ShapeId, set_height: bool, anchor: (f64, f64)) -> Result<()> {
    use deckcraft_geom::Point;
    if sel.target != Target::Slides {
        return Ok(());
    }
    let Some(shape) = super::current_shapes(doc, sel).and_then(|list| deckcraft_model::find_shape(list, id)) else { return Ok(()) };
    let (Some(mut sign), Some(mut frame)) = (shape.sign_text.clone(), shape.xfrm) else { return Ok(()) };
    let ctx = doc.slides.get(sel.slide).and_then(|slide| Ctx::for_slide(doc, slide)).ok_or_else(|| bad(SET, "Kein Folienlayout vorhanden."))?;
    let fixed = |x: Xfrm| x.affine() * Point::new(anchor.0 * x.w, anchor.1 * x.h);
    let before = fixed(frame);
    sign.width = frame.w.clamp(60.0, 4000.0);
    if set_height {
        sign.min_height = frame.h.clamp(0.0, 100000.0);
    }
    let layout = deckcraft_render::sign_text::layout(&ctx, &sign);
    frame.w = layout.width;
    frame.h = layout.height;
    let offset = before - fixed(frame);
    frame.x += offset.x;
    frame.y += offset.y;
    if let Some(sh) = crate::shapes_mut(doc, sel).and_then(|shapes| deckcraft_model::find_shape_mut(shapes, id)) {
        sh.geom = sign.outline(frame.w, frame.h);
        sh.sign_text = Some(sign);
        sh.xfrm = Some(frame);
    }
    Ok(())
}

/// Keep the corner radius just set on the outline of a sign text for its next sizes.
pub(crate) fn adopt_outline(shape: &mut Shape) {
    if let (Some(sign), Some(x)) = (&mut shape.sign_text, shape.xfrm) {
        sign.adopt_outline(&shape.geom, x.w, x.h);
    }
}

pub(super) fn layout_shape(s: &Session, shape: &mut Shape, sign: SignText, command: &str, reflow: bool) -> Result<()> {
    let st = s.doc()?;
    let ctx = st.current_slide().and_then(|slide| Ctx::for_slide(&st.doc, slide)).ok_or_else(|| bad(command, "Kein Folienlayout vorhanden."))?;
    place(&ctx, shape, sign, reflow);
    Ok(())
}

/// Give `shape` the sign text and the box it needs. Unless it reflows, the shape keeps its scale.
pub(super) fn place(ctx: &Ctx, shape: &mut Shape, sign: SignText, reflow: bool) {
    let bounds = deckcraft_render::sign_text::layout(ctx, &sign);
    let mut x = shape.xfrm.unwrap_or_default();
    let (sx, sy) = if let Some(prior) = shape.sign_text.as_ref().filter(|_| !reflow) {
        let metrics = deckcraft_render::sign_text::layout(ctx, prior);
        (x.w / metrics.width, x.h / metrics.height)
    } else {
        (1.0, 1.0)
    };
    x.w = bounds.width * sx;
    x.h = bounds.height * sy;
    shape.xfrm = Some(x);
    shape.geom = sign.outline(x.w, x.h);
    // A frame that is already there keeps its line.
    if !sign.framed {
        shape.line = Some(Line::none());
    } else if !shape.sign_text.as_ref().is_some_and(|prior| prior.framed) {
        shape.line = Some(Line::solid(ColorRef::scheme(SchemeSlot::Tx1), 1.0));
    }
    shape.text = None;
    shape.text_box = false;
    shape.ph = None;
    shape.descr.clone_from(&sign.text);
    shape.sign_text = Some(sign);
}

/// Turn a scale of the whole object, which its sizes do not tell, into the width of `sign`.
pub(super) fn unscale(s: &Session, shape: &Shape, sign: &mut SignText, command: &str) -> Result<()> {
    let st = s.doc()?;
    let ctx = st.current_slide().and_then(|slide| Ctx::for_slide(&st.doc, slide)).ok_or_else(|| bad(command, "Kein Folienlayout vorhanden."))?;
    let (Some(prior), Some(x)) = (&shape.sign_text, shape.xfrm) else { return Ok(()) };
    let drawn = deckcraft_render::sign_text::layout(&ctx, prior);
    let (sx, sy) = (x.w / drawn.width, x.h / drawn.height);
    if (sx - 1.0).abs() > 1e-6 {
        sign.width = x.w.clamp(60.0, 4000.0);
    }
    if (sy - 1.0).abs() > 1e-6 {
        sign.min_height *= sy;
    }
    Ok(())
}

/// The line width `frameWidth` asks for, which only a framed object has.
pub(super) fn frame_width(p: &Value, sign: &SignText, command: &str) -> Result<Option<f64>> {
    let Some(value) = p.get("frameWidth") else { return Ok(None) };
    if !sign.framed {
        return Err(bad(command, "Schalte zuerst den Rahmen ein."));
    }
    let width = value.as_f64().filter(|v| (0.5..=20.0).contains(v));
    width.map(Some).ok_or_else(|| bad(command, "Die Linienstärke muss zwischen 0,5 und 20 pt liegen."))
}

pub(super) fn set_frame_width(shape: &mut Shape, width: Option<f64>) {
    if let (Some(line), Some(width)) = (&mut shape.line, width) {
        line.width = Some(width);
    }
}

/// Where sign text lives: the object itself, or one cell of a table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SignAt {
    pub shape: ShapeId,
    pub cell: Option<(usize, usize)>,
}

/// Put `sign` into cell (`r`, `c`) of `shape`. The row grows with it when it is drawn.
fn put_in_cell(shape: &mut Shape, (r, c): (usize, usize), sign: SignText) -> Result<()> {
    let ShapeKind::Table(table) = &mut shape.kind else { return Err(bad(SET, "Das Objekt ist keine Tabelle.")) };
    let slot = table.cell_mut(r, c).and_then(|cell| cell.sign_text.as_mut()).ok_or_else(|| bad(SET, NO_SIGN_CELL))?;
    **slot = sign;
    Ok(())
}

/// Write `sign` back to where it lives on the current slide and refit the box of an object.
pub(super) fn store(doc: &mut Presentation, sel: &crate::Selection, at: SignAt, sign: SignText) -> Result<()> {
    let id = at.shape;
    let gone = || bad(SET, "Das Objekt ist nicht mehr auf der Folie.");
    let mut shape = super::current_shapes(doc, sel).and_then(|list| deckcraft_model::find_shape(list, id)).cloned().ok_or_else(gone)?;
    if let Some(cell) = at.cell {
        put_in_cell(&mut shape, cell, sign)?;
    } else {
        let ctx = super::text::ctx_for(doc, sel).ok_or_else(|| bad(SET, "Kein Folienlayout vorhanden."))?;
        place(&ctx, &mut shape, sign, false);
    }
    *crate::shapes_mut(doc, sel).and_then(|tree| deckcraft_model::find_shape_mut(tree, id)).ok_or_else(gone)? = shape;
    Ok(())
}

pub(super) fn selected(s: &Session, p: &Value, command: &str) -> Result<ShapeId> {
    let selection = &s.doc()?.selection;
    if selection.target != Target::Slides {
        return Err(bad(command, "Gebärdentext ist auf Folien verfügbar."));
    }
    if let Some(id) = id_param(p, "id", command)? {
        return Ok(id);
    }
    match selection.shapes.as_slice() {
        [id] => Ok(*id),
        _ => Err(bad(command, "Wähle ein Objekt aus.")),
    }
}

/// The sign text a command names by `id` and `cell`, or that is selected or being typed in.
fn located(s: &Session, p: &Value, command: &str) -> Result<SignAt> {
    let shape = selected(s, p, command)?;
    let st = s.doc()?;
    if !st.shape(shape).is_some_and(|sh| matches!(sh.kind, ShapeKind::Table(_))) {
        return Ok(SignAt { shape, cell: None });
    }
    let typing = st.selection.text.as_ref().filter(|t| t.shape == shape).and_then(|t| t.cell);
    let picked = st.selection.cells.filter(|(id, ..)| *id == shape).map(|(_, first, _)| first);
    let cell = super::table::cell_param(p, "cell", command)?.or(typing).or(picked);
    cell.map(|cell| SignAt { shape, cell: Some(cell) }).ok_or_else(|| bad(command, "Gib das Tabellenfeld als `cell` an."))
}

/// The unlocked object at `at` and its sign text.
pub(super) fn load(s: &Session, at: SignAt, command: &str) -> Result<(Shape, SignText)> {
    let shape = s.doc()?.shape(at.shape).filter(|sh| !sh.locked).ok_or_else(|| bad(command, "Wähle ein entsperrtes Gebärdenobjekt aus."))?;
    let missing = if at.cell.is_some() { NO_SIGN_CELL } else { "Wähle ein Gebärdenobjekt aus." };
    let sign = shape.sign_at(at.cell).ok_or_else(|| bad(command, missing))?;
    Ok((shape.clone(), sign.clone()))
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    let st = s.doc()?;
    if st.selection.target != Target::Slides {
        return Err(bad(CREATE, "Gebärdentext ist auf Folien verfügbar."));
    }
    let mut sign = SignText::empty(360.0);
    let mut unresolved = options(&st.doc, p, &mut sign, CREATE)?;
    let frame_width = frame_width(p, &sign, CREATE)?;
    let empty = sign.text.is_empty();
    // Room for the first picture row, in the middle of the slide like a new text box.
    let page = st.doc.slide_size;
    let (left, top) = if empty { ((page.width - sign.width) / 2.0, page.height / 3.0) } else { (60.0, 60.0) };
    let mut shape = Shape {
        name: "Gebärdentext".into(),
        fill: Some(Fill::None),
        xfrm: Some(Xfrm::new(super::f64_param(p, "x").unwrap_or(left), super::f64_param(p, "y").unwrap_or(top), 0.0, 0.0)),
        ..Default::default()
    };
    if let Some(path) = super::str_param(p, "library") {
        let alphabet = alphabet(p, CREATE)?;
        unresolved = s.edit(|doc, _| super::sign_library::attach(doc, &mut sign, path, alphabet))?;
    }
    layout_shape(s, &mut shape, sign, CREATE, true)?;
    set_frame_width(&mut shape, frame_width);
    let id = super::insert::add_shape(s, CREATE, shape, true)?;
    super::sign_look::dress_new(s, id, p)?;
    if empty {
        start_typing(s, id)?;
    }
    Ok(json!({"id": id, "unresolved": unresolved}))
}

/// Put the caret into the empty sign text `id`.
fn start_typing(s: &mut Session, id: ShapeId) -> Result<()> {
    s.select(|_, sel| {
        sel.shapes = vec![id];
        sel.text = Some(crate::TextSel { shape: id, ..Default::default() });
    })
}

fn convert(s: &mut Session, p: &Value) -> Result<Value> {
    let id = selected(s, p, CONVERT)?;
    let st = s.doc()?;
    let mut shape = st
        .shape(id)
        .filter(|sh| matches!(sh.kind, ShapeKind::Shape) && !sh.locked && sh.sign_text.is_none())
        .cloned()
        .ok_or_else(|| bad(CONVERT, "Wähle ein entsperrtes Textfeld aus."))?;
    if shape.ph.is_some() {
        super::edit::detach_on_slide(&st.doc, &st.selection, std::slice::from_mut(&mut shape));
    }
    let body = shape.text.as_ref().ok_or_else(|| bad(CONVERT, "Wähle ein Textfeld aus."))?;
    let empty = body.is_empty();
    let ctx = st.current_slide().and_then(|slide| Ctx::for_slide(&st.doc, slide)).ok_or_else(|| bad(CONVERT, "Kein Folienlayout vorhanden."))?;
    let mut text = String::new();
    let mut styles = Vec::new();
    for (index, para) in body.paragraphs.iter().enumerate() {
        if index > 0 {
            text.push('\n');
        }
        let align = resolve::para(&ctx, &shape, para).align;
        let style = |start: usize, end: usize, props: &deckcraft_model::text::RunProps| {
            let mut props = resolve::run(&ctx, &shape, para, props);
            props.font = Some(resolve::font_family(&ctx, &props));
            props.size = props.size.or(Some(18.0));
            SignStyle { start, end, props, align }
        };
        if empty {
            // Remember the look for what is typed next.
            styles.push(style(0, 0, &para.end_props));
            break;
        }
        for r in &para.runs {
            let start = text.len();
            if matches!(r.kind, deckcraft_model::text::RunKind::Break) {
                text.push('\n');
            } else {
                text.push_str(&r.text);
            }
            if start < text.len() {
                styles.push(style(start, text.len(), &r.props));
            }
        }
    }
    let x = xfrm_of(&st.doc, &st.selection, &shape);
    shape.xfrm = Some(x);
    let mut sign = SignText { text, styles, ..SignText::empty(x.w.clamp(60.0, 4000.0)) };
    let alphabet = alphabet(p, CONVERT)?;
    let mut unresolved = options(&st.doc, p, &mut sign, CONVERT)?;
    if let Some(library) = p.get("library") {
        let path = library.as_str().filter(|p| !p.trim().is_empty()).ok_or_else(|| bad(CONVERT, "Gib einen lokalen Gebärdenordner an."))?;
        if !sign.annotations.is_empty() || p.get("dictionary").is_some() || p.get("annotations").is_some() {
            return Err(bad(CONVERT, "supply either a library folder or explicit image mappings"));
        }
        unresolved = s.edit(|doc, _| super::sign_library::attach(doc, &mut sign, path, alphabet))?;
    }
    layout_shape(s, &mut shape, sign, CONVERT, true)?;
    replace(s, shape, CONVERT)?;
    super::sign_look::dress_new(s, id, p)?;
    if empty {
        start_typing(s, id)?;
    }
    Ok(json!({"id": id, "unresolved": unresolved}))
}

pub(super) fn replace(s: &mut Session, shape: Shape, command: &str) -> Result<()> {
    s.edit(|doc, sel| {
        let target = crate::shapes_mut(doc, sel)
            .and_then(|tree| deckcraft_model::find_shape_mut(tree, shape.id))
            .ok_or_else(|| bad(command, "Das Objekt ist nicht mehr auf der Folie."))?;
        let same_text = |cell| target.sign_at(cell).zip(shape.sign_at(cell)).is_some_and(|(a, b)| a.text == b.text);
        if sel.text.as_ref().is_some_and(|t| t.shape == shape.id && !same_text(t.cell)) {
            sel.text = None;
        }
        *target = shape;
        Ok(())
    })
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    if p.get("cell").is_none() && ["text", "annotations", "dictionary", "images", "assign"].iter().all(|key| p.get(key).is_none()) {
        let id = selected(s, p, SET)?;
        if s.doc()?.shape(id).is_some_and(|sh| matches!(sh.kind, ShapeKind::Table(_))) {
            return set_table(s, id, p);
        }
    }
    let at = located(s, p, SET)?;
    let id = at.shape;
    if at.cell.is_some() {
        refuse_frame(p)?;
    }
    let (mut shape, mut sign) = load(s, at, SET)?;
    let st = s.doc()?;
    let alphabet = alphabet(p, SET)?;
    let mut unresolved = options(&st.doc, p, &mut sign, SET)?;
    let frame_width = frame_width(p, &sign, SET)?;
    if let Some(path) = super::str_param(p, "library") {
        unresolved = s.edit(|doc, _| super::sign_library::attach(doc, &mut sign, path, alphabet))?;
    }
    if let Some(cell) = at.cell {
        put_in_cell(&mut shape, cell, sign)?;
    } else {
        layout_shape(s, &mut shape, sign, SET, p.get("width").is_some())?;
        set_frame_width(&mut shape, frame_width);
    }
    replace(s, shape, SET)?;
    Ok(json!({"id": id, "unresolved": unresolved}))
}

/// The table gives its cells their width and lines.
fn refuse_frame(p: &Value) -> Result<()> {
    match ["width", "framed", "cornerRadius", "frameWidth"].iter().find(|key| p.get(key).is_some()) {
        Some(key) => Err(bad(SET, format!("`{key}` gilt nicht für ein Tabellenfeld. Breite und Linien gehören zur Tabelle."))),
        None => Ok(()),
    }
}

/// Apply spacing and picture options, and a library lookup, to every sign text cell of table `id`.
fn set_table(s: &mut Session, id: ShapeId, p: &Value) -> Result<Value> {
    refuse_frame(p)?;
    let unresolved = change_cells(s, id, SET, |doc, sign| {
        options(doc, p, sign, SET)?;
        match super::str_param(p, "library") {
            Some(path) => super::sign_library::attach(doc, sign, path, alphabet(p, SET)?),
            None => Ok(Vec::new()),
        }
    })?;
    Ok(json!({"id": id, "unresolved": unresolved}))
}

/// Run `change` on every sign text cell of table `id`; what it returns, each with its `cell`.
pub(super) fn change_cells(
    s: &mut Session,
    id: ShapeId,
    command: &str,
    change: impl Fn(&mut Presentation, &mut SignText) -> Result<Vec<Value>>,
) -> Result<Vec<Value>> {
    let shape = s.doc()?.shape(id).filter(|sh| !sh.locked).ok_or_else(|| bad(command, "Wähle ein entsperrtes Gebärdenobjekt aus."))?;
    let ShapeKind::Table(table) = &shape.kind else { return Err(bad(command, "Das Objekt ist keine Tabelle.")) };
    let cells: Vec<_> = table.sign_cells().map(|(cell, sign)| (cell, sign.clone())).collect();
    if cells.is_empty() {
        return Err(bad(command, "Diese Tabelle enthält keinen Gebärdentext."));
    }
    s.edit(|doc, sel| {
        let mut out = Vec::new();
        for (cell, before) in cells {
            let mut sign = before.clone();
            for mut value in change(doc, &mut sign)? {
                value["cell"] = json!([cell.0, cell.1]);
                out.push(value);
            }
            if sign != before {
                store(doc, sel, SignAt { shape: id, cell: Some(cell) }, sign)?;
            }
        }
        Ok(out)
    })
}

pub(super) fn alphabet(p: &Value, command: &str) -> Result<Alphabet> {
    p.get("alphabet")
        .map_or(Ok(Alphabet::default()), |v| serde_json::from_value(v.clone()).map_err(|_| bad(command, "alphabet must be pms or fingeralphabet")))
}

fn refresh(s: &mut Session, p: &Value) -> Result<Value> {
    let id = selected(s, p, REFRESH)?;
    let path = super::str_param(p, "library").ok_or_else(|| bad(REFRESH, "Wähle einen Gebärdenordner aus."))?;
    let alphabet = alphabet(p, REFRESH)?;
    if s.doc()?.shape(id).is_some_and(|sh| matches!(sh.kind, ShapeKind::Table(_))) {
        let unresolved = change_cells(s, id, REFRESH, |doc, sign| super::sign_library::attach(doc, sign, path, alphabet))?;
        return Ok(json!({"id": id, "unresolved": unresolved}));
    }
    let at = SignAt { shape: id, cell: None };
    let (_, mut sign) = load(s, at, REFRESH)?;
    let before = sign.annotations.len();
    let unresolved = s.edit(|doc, sel| {
        let unresolved = super::sign_library::attach(doc, &mut sign, path, alphabet)?;
        if sign.annotations.len() != before {
            store(doc, sel, at, sign)?;
        }
        Ok(unresolved)
    })?;
    Ok(json!({"id": id, "unresolved": unresolved}))
}

fn hide_sign(s: &mut Session, p: &Value) -> Result<Value> {
    let at = located(s, p, HIDE)?;
    let (_, mut sign) = load(s, at, HIDE)?;
    let (range, _) = word_target(&sign, p, HIDE)?;
    let alphabet = alphabet(p, HIDE)?;
    let hidden = super::bool_or(p, "hidden", true);
    let library = super::str_param(p, "library").filter(|_| !hidden);
    if let Some(annotation) = sign.annotations.iter_mut().find(|a| a.start == range.start && a.end == range.end) {
        annotation.hidden = hidden;
    } else if hidden {
        sign.annotations.push(SignAnnotation { start: range.start, end: range.end, pictures: Vec::new(), ambiguous: false, hidden });
        sign.annotations.sort_by_key(|a| a.start);
    }
    // A word hidden before it had a picture is looked up like any other again.
    sign.annotations.retain(|a| a.hidden || !a.pictures.is_empty());
    s.edit(|doc, sel| {
        if let Some(path) = library {
            super::sign_library::attach(doc, &mut sign, path, alphabet)?;
        }
        if !hidden {
            show_only(&mut sign, &range);
        }
        store(doc, sel, at, sign)
    })?;
    Ok(json!({"id": at.shape}))
}

fn to_text(s: &mut Session, p: &Value) -> Result<Value> {
    let id = selected(s, p, TO_TEXT)?;
    let mut shape = s.doc()?.shape(id).filter(|sh| !sh.locked).cloned().ok_or_else(|| bad(TO_TEXT, "Wähle ein entsperrtes Gebärdenobjekt aus."))?;
    let sign = shape.sign_text.take().ok_or_else(|| bad(TO_TEXT, "Wähle ein Gebärdenobjekt aus."))?;
    let mut body = super::sign_body::to_body(&sign);
    for para in &mut body.paragraphs {
        // A plain text box has its own default size, so the one shown here becomes explicit.
        para.def_props.size = None;
        for props in para.runs.iter_mut().map(|r| &mut r.props).chain([&mut para.end_props]) {
            props.size = props.size.or(Some(super::sign_body::DEFAULT_SIZE));
        }
    }
    body.body.autofit = Some(deckcraft_model::text::AutoFit::Shape);
    body.body.wrap = Some(true);
    shape.text = Some(body);
    shape.text_box = true;
    shape.geom = Geom::preset("rect");
    // The text was its own description; a text box needs none.
    if shape.descr == sign.text {
        shape.descr.clear();
    }
    replace(s, shape, TO_TEXT)?;
    super::text::fit_text_box(s, id)?;
    Ok(json!({"id": id}))
}

fn inspect(s: &mut Session, p: &Value) -> Result<Value> {
    let at = located(s, p, INSPECT)?;
    let sign = s.doc()?.shape(at.shape).and_then(|sh| sh.sign_at(at.cell)).ok_or_else(|| bad(INSPECT, "Wähle ein Gebärdenobjekt aus."))?;
    Ok(json!(sign))
}

fn word_target<'a>(sign: &'a SignText, p: &Value, command: &str) -> Result<(std::ops::Range<usize>, Option<&'a str>)> {
    let start = super::usize_param(p, "start").ok_or_else(|| bad(command, "missing word start"))?;
    let end = super::usize_param(p, "end").ok_or_else(|| bad(command, "missing word end"))?;
    let text = sign.text.get(start..end).ok_or_else(|| bad(command, "Ungültiger Wortbereich."))?;
    if let Some(annotation) = sign.annotations.iter().find(|a| a.start >= start && a.end <= end) {
        return Ok((annotation.start..annotation.end, annotation.pictures.first().map(|p| p.sign_id.as_str())));
    }
    let (offset, word) = text.unicode_word_indices().next().ok_or_else(|| bad(command, "An dieser Stelle steht kein Wort."))?;
    let from = start + offset;
    Ok((from..from + word.len(), None))
}

/// Applies the regular formatting commands to native sign text and returns the ordinary shapes.
pub(super) fn format_native(s: &mut Session, ids: Vec<ShapeId>, change: impl Fn(&mut SignStyle)) -> Result<Vec<ShapeId>> {
    let mut ordinary = Vec::new();
    for id in ids {
        let st = s.doc()?;
        let Some(mut shape) = st.shape(id).filter(|shape| shape.has_sign_content()).cloned() else {
            ordinary.push(id);
            continue;
        };
        if let ShapeKind::Table(table) = &mut shape.kind {
            // Its other cells are formatted like those of any table.
            ordinary.push(id);
            let range = super::table::selected_range(st.selection.cells, id, table);
            for (r, row) in table.rows.iter_mut().enumerate() {
                for (c, cell) in row.cells.iter_mut().enumerate() {
                    if let Some(sign) = cell.sign_text.as_mut().filter(|_| super::table::in_range(range, r, c)) {
                        restyle(sign, &change);
                    }
                }
            }
        } else if let Some(mut sign) = shape.sign_text.clone() {
            restyle(&mut sign, &change);
            layout_shape(s, &mut shape, sign, SET, false)?;
        }
        replace(s, shape, SET)?;
    }
    Ok(ordinary)
}

/// Run `change` on the look of all of `sign`, text without a style of its own included.
pub(super) fn restyle(sign: &mut SignText, change: impl Fn(&mut SignStyle)) {
    let mut complete = Vec::new();
    let mut cursor = 0;
    for style in std::mem::take(&mut sign.styles) {
        if style.start > cursor {
            complete.push(default_style(cursor, style.start.min(sign.text.len())));
        }
        if style.start >= cursor && style.end <= sign.text.len() && style.start <= style.end {
            cursor = style.end;
            complete.push(style);
        }
    }
    if cursor < sign.text.len() || complete.is_empty() {
        complete.push(default_style(cursor, sign.text.len()));
    }
    complete.iter_mut().for_each(change);
    sign.styles = complete;
}

fn default_style(start: usize, end: usize) -> SignStyle {
    SignStyle { start, end, props: deckcraft_model::text::RunProps { size: Some(super::sign_body::DEFAULT_SIZE), ..Default::default() }, align: None }
}

fn alternatives(s: &mut Session, p: &Value) -> Result<Value> {
    let command = "signtext.alternatives";
    let at = located(s, p, command)?;
    let sign = s.doc()?.shape(at.shape).and_then(|sh| sh.sign_at(at.cell)).ok_or_else(|| bad(command, "Wähle ein Gebärdenobjekt aus."))?;
    let (range, current) = word_target(sign, p, command)?;
    let root = super::str_param(p, "library").ok_or_else(|| bad(command, "Wähle einen Gebärdenordner aus."))?;
    let term = sign.text.get(range).ok_or_else(|| bad(command, "Ungültiger Wortbereich."))?;
    Ok(json!(super::sign_library::alternatives(std::path::Path::new(root), term, current, alphabet(p, command)?)?))
}

fn search(_: &mut Session, p: &Value) -> Result<Value> {
    let command = "signtext.search";
    let root = super::str_param(p, "library").ok_or_else(|| bad(command, "Wähle einen Gebärdenordner aus."))?;
    let query = super::str_param(p, "query").unwrap_or_default();
    let limit = super::usize_param(p, "limit").unwrap_or(3).min(16);
    Ok(json!(super::sign_library::search(std::path::Path::new(root), query, alphabet(p, command)?, limit)?))
}

fn check_library(_: &mut Session, p: &Value) -> Result<Value> {
    let command = "signtext.checkLibrary";
    let root = super::str_param(p, "library").ok_or_else(|| bad(command, "Wähle einen Gebärdenordner aus."))?;
    super::sign_library::check(std::path::Path::new(root), alphabet(p, command)?)
}

fn replace_sign(s: &mut Session, p: &Value) -> Result<Value> {
    let command = "signtext.replaceSign";
    let at = located(s, p, command)?;
    let (_, mut sign) = load(s, at, command)?;
    let (range, _) = word_target(&sign, p, command)?;
    let root = super::str_param(p, "library").ok_or_else(|| bad(command, "Wähle einen Gebärdenordner aus."))?;
    let key = super::str_param(p, "key").ok_or_else(|| bad(command, "Wähle ein Gebärdenbild aus."))?;
    let alphabet = alphabet(p, command)?;
    let mut pictures = Vec::new();
    if super::bool_or(p, "add", false) {
        pictures = sign.annotations.iter().find(|a| a.start == range.start && a.end == range.end).map(|a| a.pictures.clone()).unwrap_or_default();
        if pictures.len() >= MAX_PICTURES_PER_ANNOTATION {
            return Err(bad(command, "Ein Wort kann höchstens acht Gebärden haben."));
        }
    }
    s.edit(|doc, sel| {
        pictures.push(super::sign_library::replace_picture(doc, std::path::Path::new(root), key, alphabet)?);
        sign.annotations.retain(|a| a.end <= range.start || a.start >= range.end);
        sign.annotations.push(SignAnnotation { start: range.start, end: range.end, pictures, ambiguous: false, hidden: false });
        sign.annotations.sort_by_key(|a| a.start);
        show_only(&mut sign, &range);
        store(doc, sel, at, sign)
    })?;
    Ok(json!({"id": at.shape}))
}

/// A card has room for one sign: the one just chosen at `range` takes the place of the others.
fn show_only(sign: &mut SignText, range: &std::ops::Range<usize>) {
    if sign.arrangement == deckcraft_model::SignArrangement::Card {
        for annotation in &mut sign.annotations {
            annotation.hidden = annotation.start != range.start;
        }
    }
}

/// Take one of several pictures off a word. The only one can be hidden instead ([`hide_sign`]).
fn remove_sign(s: &mut Session, p: &Value) -> Result<Value> {
    let command = "signtext.removeSign";
    let at = located(s, p, command)?;
    let (_, mut sign) = load(s, at, command)?;
    let (range, _) = word_target(&sign, p, command)?;
    let index = super::usize_param(p, "index").ok_or_else(|| bad(command, "missing `index`"))?;
    let annotation = sign.annotations.iter_mut().find(|a| a.start == range.start && a.end == range.end);
    let annotation = annotation.filter(|a| index < a.pictures.len()).ok_or_else(|| bad(command, "Dieses Wort hat keine solche Gebärde."))?;
    if annotation.pictures.len() == 1 {
        return Err(bad(command, "Die einzige Gebärde eines Wortes lässt sich nur ausblenden."));
    }
    annotation.pictures.remove(index);
    s.edit(|doc, sel| store(doc, sel, at, sign))?;
    Ok(json!({"id": at.shape}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of synthetic sign pictures, removed again when dropped.
    struct TestLibrary(std::path::PathBuf);

    impl TestLibrary {
        /// `files` are paths below the folder with the shade of their picture.
        fn new(name: &str, files: &[(&str, u8)]) -> Result<Self> {
            let library = Self(std::env::temp_dir().join(format!("educraft-signs-{name}-{}", std::process::id())));
            let failed = |e: std::io::Error| bad(CONVERT, e.to_string());
            std::fs::create_dir(&library.0).map_err(failed)?;
            for (file, shade) in files {
                let path = library.0.join(file);
                std::fs::create_dir_all(path.parent().unwrap_or(&library.0)).map_err(failed)?;
                let png = deckcraft_render::Image { width: 4, height: 4, pixels: [*shade, 18, 88, 255].repeat(16) }.to_png();
                std::fs::write(path, png).map_err(failed)?;
            }
            Ok(library)
        }
    }

    impl Drop for TestLibrary {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn sign(s: &Session) -> Result<SignText> {
        let st = s.doc()?;
        st.shapes().iter().find_map(|sh| sh.sign_text.clone()).ok_or_else(|| bad(SET, "no sign text"))
    }

    /// Each annotated word with the picture it shows.
    fn shown(s: &Session) -> Result<Vec<(String, Option<String>)>> {
        let sign = sign(s)?;
        let picture = |a: &SignAnnotation| a.pictures.first().filter(|_| !a.hidden).map(|p| p.sign_id.clone());
        Ok(sign.annotations.iter().map(|a| (sign.text[a.start..a.end].to_owned(), picture(a))).collect())
    }

    fn word(text: &str, picture: &str) -> (String, Option<String>) {
        (text.to_owned(), Some(picture.to_owned()))
    }

    #[test]
    fn numbered_duplicate_and_name_pictures_are_found() -> Result<()> {
        let library = TestLibrary::new(
            "variants",
            &[
                ("Apfel10.png", 1),
                ("Apfel2.png", 2),
                ("a/Brot.png", 3),
                ("b/Brot.png", 3),
                ("PMS/P.png", 4),
                ("Fingeralphabet/P.png", 5),
                ("U1.png", 6),
            ],
        )?;
        std::fs::write(library.0.join("gebaerden_config.txt"), "N:Peter|P\n").map_err(|e| bad(CONVERT, e.to_string()))?;
        let mut s = Session::with_new();
        s.execute(CREATE, &json!({"text": "Apfel Brot Peter Haus U"}))?;
        let set = s.execute(SET, &json!({"library": library.0}))?;
        assert_eq!(shown(&s)?, [word("Apfel", "Apfel2.png"), word("Brot", "a/Brot.png"), word("Peter", "PMS/P.png")]);
        // Two different pictures are a choice to confirm; two copies of one picture are not.
        assert_eq!(sign(&s)?.annotations.iter().map(|a| a.ambiguous).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!(set["unresolved"].as_array().map(Vec::len), Some(3));
        s.execute("signtext.replaceSign", &json!({"start": 0, "end": 5, "library": library.0, "key": "Apfel10.png"}))?;
        assert!(!sign(&s)?.annotations[0].ambiguous);
        s.execute(SET, &json!({"text": "Peter", "annotations": []}))?;
        s.execute(REFRESH, &json!({"library": library.0, "alphabet": "fingeralphabet"}))?;
        assert_eq!(shown(&s)?, [word("Peter", "Fingeralphabet/P.png")]);
        Ok(())
    }

    #[test]
    fn an_exception_shows_its_picture_for_all_inflections_and_before_a_picture_of_that_name() -> Result<()> {
        let library = TestLibrary::new("exceptions", &[("a/Freude.png", 1), ("Bank - Geld.png", 2), ("Bank - Sitz.png", 3)])?;
        let file = library.0.join("gebaerden_ausnahmen.txt");
        let failed = |e: std::io::Error| bad(CONVERT, e.to_string());
        std::fs::write(&file, "# Notiz\r\nohne Strich\r\n").map_err(failed)?;
        let mut s = Session::with_new();
        let set = "signtext.setException";
        assert_eq!(s.execute(set, &json!({"library": library.0, "word": "freut", "key": "a/Freude.png"}))?["word"], "freuen");
        s.execute(set, &json!({"library": library.0, "word": "Bank", "key": "Bank - Geld.png"}))?;
        s.execute(set, &json!({"library": library.0, "word": "bank", "key": "Bank - Sitz.png"}))?;
        assert!(s.execute(set, &json!({"library": library.0, "word": "Bank", "key": "Weg.png"})).is_err());
        assert!(s.execute(set, &json!({"library": library.0, "word": "a|b", "key": "a/Freude.png"})).is_err());

        s.execute(CREATE, &json!({"text": "freuen freute gefreut Bank"}))?;
        s.execute(SET, &json!({"library": library.0}))?;
        let joy = |text| word(text, "a/Freude.png");
        assert_eq!(shown(&s)?, [joy("freuen"), joy("freute"), joy("gefreut"), word("Bank", "Bank - Sitz.png")]);
        assert!(sign(&s)?.annotations.iter().all(|a| !a.ambiguous));

        let listed = |s: &mut Session, p: Value| s.execute("signtext.exceptions", &p);
        let all = listed(&mut s, json!({"library": library.0}))?;
        assert_eq!(all["exceptions"].as_array().map(Vec::len), Some(2));
        let one = listed(&mut s, json!({"library": library.0, "word": "Freut"}))?;
        assert_eq!((&one["word"], &one["exceptions"][0]["name"]), (&json!("freuen"), &json!("Freude")));

        // A picture sorted into another folder is still found; a deleted one stays in the list.
        std::fs::rename(library.0.join("a/Freude.png"), library.0.join("Freude.png")).map_err(failed)?;
        std::fs::remove_file(library.0.join("Bank - Sitz.png")).map_err(failed)?;
        let all = listed(&mut s, json!({"library": library.0}))?;
        assert!(all["exceptions"][0]["preview"].is_null() && all["exceptions"][1]["preview"].is_string());

        s.execute("signtext.removeException", &json!({"library": library.0, "word": "freuen"}))?;
        s.execute(SET, &json!({"text": "freuen Bank", "annotations": [], "library": library.0}))?;
        assert_eq!(shown(&s)?, [word("Bank", "Bank - Geld.png")]);
        assert!(std::fs::read_to_string(&file).map_err(failed)?.starts_with("# Notiz\nohne Strich\n"));
        Ok(())
    }

    #[test]
    fn typing_on_the_slide_keeps_pictures_and_the_lookup_is_no_undo_step() -> Result<()> {
        let library = TestLibrary::new("typing", &[("Apfel.png", 1), ("Brot.png", 2)])?;
        let mut s = Session::with_new();
        s.execute(CREATE, &json!({"text": "Ein Apfel"}))?;
        s.execute(SET, &json!({"library": library.0}))?;
        s.execute("text.edit", &json!({"at": [0, 4]}))?;
        s.execute("text.insert", &json!({"text": "Brot "}))?;
        assert_eq!(sign(&s)?.text, "Ein Brot Apfel");
        assert_eq!(shown(&s)?, [word("Apfel", "Apfel.png")]);
        let caret = s.doc()?.selection.text.as_ref().map(|t| t.caret);
        let steps = s.doc()?.history.undo.len();
        s.execute(REFRESH, &json!({"library": library.0}))?;
        assert_eq!(shown(&s)?, [word("Brot", "Brot.png"), word("Apfel", "Apfel.png")]);
        assert_eq!(s.doc()?.history.undo.len(), steps);
        assert_eq!(s.doc()?.selection.text.as_ref().map(|t| t.caret), caret);
        // Backspace in the text removes a character, not the object.
        s.execute("text.delete", &json!({"dir": "backward"}))?;
        assert_eq!(sign(&s)?.text, "Ein BrotApfel");
        s.execute("edit.undo", &json!({}))?;
        s.execute("edit.undo", &json!({}))?;
        assert_eq!(sign(&s)?.text, "Ein Apfel");
        assert_eq!(shown(&s)?, [word("Apfel", "Apfel.png")]);
        Ok(())
    }

    #[test]
    fn the_frame_keeps_its_corner_radius_at_every_size() -> Result<()> {
        let mut s = Session::with_new();
        s.execute(CREATE, &json!({"text": "Apfel Brot", "framed": true}))?;
        let radius = |s: &Session| -> Result<f64> {
            let st = s.doc()?;
            let shape = st.shapes().iter().find(|sh| sh.sign_text.is_some()).ok_or_else(|| bad(SET, "no sign text"))?;
            let (Geom::Preset { adj, .. }, Some(x)) = (&shape.geom, shape.xfrm) else { return Err(bad(SET, "no outline")) };
            Ok(adj.first().copied().unwrap_or(16_667.0) / 100_000.0 * x.w.min(x.h))
        };
        let same = |a: f64, b: f64| (a - b).abs() < 1e-6;
        let first = radius(&s)?;
        s.execute("shape.resize", &json!({"h": 300}))?;
        assert!(same(radius(&s)?, first));
        s.execute(SET, &json!({"cornerRadius": 20, "text": "Apfel\nBrot"}))?;
        assert!(same(radius(&s)?, 20.0));
        // A radius set on the outline itself holds as well.
        s.execute("shape.adjust", &json!({"value": 10_000}))?;
        let adjusted = radius(&s)?;
        s.execute("shape.resize", &json!({"h": 200}))?;
        assert!(same(radius(&s)?, adjusted));
        Ok(())
    }

    #[test]
    fn pictures_and_text_stand_in_the_middle_of_the_frame() -> Result<()> {
        let library = TestLibrary::new("middle", &[("Apfel.png", 200)])?;
        let mut s = Session::with_new();
        s.execute(CREATE, &json!({"text": "Apfel", "x": 100, "y": 60, "width": 200}))?;
        s.execute(SET, &json!({"library": library.0}))?;
        for height in [None, Some(300)] {
            if let Some(h) = height {
                s.execute("shape.resize", &json!({"h": h}))?;
            }
            let st = s.doc()?;
            let x = st.shapes().iter().find(|sh| sh.sign_text.is_some()).and_then(|sh| sh.xfrm).ok_or_else(|| bad(SET, "no box"))?;
            let mut doc = (*st.doc).clone();
            // Only the sign text, so every painted pixel is its own.
            if let Some(slide) = doc.slides.first_mut() {
                std::sync::Arc::make_mut(slide).shapes.retain(|sh| sh.sign_text.is_some());
            }
            let image = deckcraft_render::render_slide(&doc, 0, &Default::default());
            let scale = f64::from(image.height) / crate::page_size(st).height;
            let painted: Vec<_> = image
                .pixels
                .chunks_exact(image.width as usize * 4)
                .enumerate()
                .filter(|(_, row)| row.chunks_exact(4).any(|p| p[0] < 128 || p[1] < 128))
                .map(|(y, _)| y as f64 / scale)
                .collect();
            let (Some(top), Some(bottom)) = (painted.first(), painted.last()) else { return Err(bad(SET, "nothing painted")) };
            let (above, below) = (top - x.y, x.y + x.h - bottom);
            assert!((above - below).abs() < 3.0, "{above} above, {below} below");
        }
        Ok(())
    }

    #[test]
    fn the_frame_line_keeps_its_width_and_reaches_powerpoint() -> Result<()> {
        let mut s = Session::with_new();
        s.execute(CREATE, &json!({"text": "Apfel"}))?;
        assert!(s.execute(SET, &json!({"frameWidth": 4})).is_err(), "there is no frame yet");
        s.execute(SET, &json!({"framed": true, "frameWidth": 4}))?;
        s.execute(SET, &json!({"text": "Apfel Brot"}))?;
        s.execute("shape.resize", &json!({"h": 300}))?;
        let split = crate::sign_export::split(&s.doc()?.doc)?.ok_or_else(|| bad(SET, "nothing split"))?;
        let mut widths = Vec::new();
        for slide in &split.slides {
            deckcraft_model::walk(&slide.shapes, &mut |sh, _| widths.extend(sh.line.as_ref().and_then(|line| line.width)));
        }
        assert_eq!(widths, [4.0]);
        Ok(())
    }

    #[test]
    fn an_empty_text_box_becomes_sign_text_ready_for_typing() -> Result<()> {
        let mut s = Session::with_new();
        s.execute("insert.textBox", &json!({}))?;
        s.execute("format.size", &json!({"size": 30}))?;
        let converted = s.execute(CONVERT, &json!({}))?["id"].clone();
        s.execute("text.insert", &json!({"text": "Apfel"}))?;
        let sign = sign(&s)?;
        assert_eq!(sign.text, "Apfel");
        assert_eq!(sign.styles.first().and_then(|style| style.props.size), Some(30.0));
        assert_eq!(json!(s.doc()?.selection.shapes), json!([converted]));
        Ok(())
    }

    #[test]
    fn a_word_stands_centered_under_its_picture() -> Result<()> {
        let library = TestLibrary::new("under", &[("Ei.png", 200)])?;
        let mut s = Session::with_new();
        s.execute(CREATE, &json!({"text": "Ei", "width": 200}))?;
        s.execute(SET, &json!({"library": library.0}))?;
        let sign = sign(&s)?;
        let st = s.doc()?;
        let ctx = st.current_slide().and_then(|slide| Ctx::for_slide(&st.doc, slide)).ok_or_else(|| bad(SET, "no slide"))?;
        let layout = deckcraft_render::sign_text::layout(&ctx, &sign);
        let text = deckcraft_render::sign_text::text_layout(&sign, &layout);
        let (Some((_, word)), Some(line)) = (layout.words.first(), text.lines.first()) else { return Err(bad(SET, "no word")) };
        let (picture, letters) = ((word.x0 + word.x1) / 2.0, (line.extent.0 + line.extent.1) / 2.0);
        assert!((picture - letters).abs() < 1.0, "picture at {picture}, letters at {letters}");
        Ok(())
    }

    #[test]
    fn every_picture_is_found_by_the_word_in_its_file_name() -> Result<()> {
        let cases = [
            ("A\u{308}pfel.png", "Äpfel"),
            ("Guten_Morgen.PNG", "Guten Morgen"),
            ("E-Mail.png", "E-Mail"),
            ("01_Ball.png", "Ball"),
            ("Bank (Geld).png", "Bank"),
            ("Tisch [rund] 2.png", "Tisch"),
            ("Haus - klein.png", "Haus"),
            ("Tuer.png", "Tür"),
            ("Strasse.png", "Straße"),
            ("Spaß.png", "Spass"),
            ("neue.png", "neue"),
            ("3 Uhr.png", "3 Uhr"),
            ("5.png", "5"),
            ("Tiere/Hund.jpeg", "Hund"),
            ("z.B..png", "z.B."),
        ];
        let library = TestLibrary::new("names", &cases.iter().map(|(file, _)| (*file, 9)).collect::<Vec<_>>())?;
        let mut s = Session::with_new();
        s.execute(CREATE, &json!({"text": "x"}))?;
        for (file, text) in cases {
            s.execute(SET, &json!({"text": "x", "annotations": []}))?;
            s.execute(SET, &json!({"text": text, "library": library.0}))?;
            let found: Vec<_> = sign(&s)?.annotations.iter().flat_map(|a| a.pictures.clone()).map(|p| p.sign_id).collect();
            assert_eq!(found, [file], "{text}");
        }
        Ok(())
    }

    #[test]
    fn an_umlaut_of_the_word_decides_between_two_pictures() -> Result<()> {
        let pictures = ["schon", "schön", "Mus", "müssen", "Wunsch", "wünschen", "Baum"].map(|name| format!("{name}.png"));
        let library = TestLibrary::new("umlauts", &pictures.iter().map(String::as_str).zip(1..).collect::<Vec<_>>())?;
        let mut s = Session::with_new();
        s.execute(CREATE, &json!({"text": "Schöne Bäume müsst wünsche Wünsche schon"}))?;
        s.execute(SET, &json!({"library": library.0}))?;
        let expected = [
            ("Schöne", "schön.png", false),
            ("Bäume", "Baum.png", false),
            ("müsst", "müssen.png", true),
            ("wünsche", "wünschen.png", true),
            ("Wünsche", "Wunsch.png", true),
            ("schon", "schon.png", false),
        ];
        assert_eq!(shown(&s)?, expected.map(|(text, picture, _)| word(text, picture)));
        assert_eq!(sign(&s)?.annotations.iter().map(|a| a.ambiguous).collect::<Vec<_>>(), expected.map(|(_, _, ambiguous)| ambiguous));
        Ok(())
    }

    #[test]
    fn a_filled_shape_keeps_its_fill_under_the_sign_text() -> Result<()> {
        let library = TestLibrary::new("filled", &[("Hund.png", 1)])?;
        let mut s = Session::with_new();
        let made = s.execute("shape.insert", &json!({"preset": "rect", "rect": [60, 60, 400, 100], "text": "Hund"}))?;
        let id = id_param(&made, "id", CONVERT)?.ok_or_else(|| bad(CONVERT, "no id"))?;
        let fill = |s: &Session| -> Result<Option<Fill>> { Ok(s.doc()?.shape(id).ok_or_else(|| bad(CONVERT, "no shape"))?.fill.clone()) };
        let before = fill(&s)?;
        s.execute(CONVERT, &json!({"library": library.0}))?;
        assert_eq!(fill(&s)?, before);
        s.execute(SET, &json!({"text": "Hund Hund"}))?;
        assert_eq!(fill(&s)?, before);
        Ok(())
    }

    #[test]
    fn a_damaged_picture_does_not_block_the_others() -> Result<()> {
        let library = TestLibrary::new("damaged", &[("Apfel2.png", 1), ("Brot.png", 2)])?;
        for file in ["Apfel1.png", "Haus.png"] {
            std::fs::write(library.0.join(file), b"no picture").map_err(|e| bad(CONVERT, e.to_string()))?;
        }
        let mut s = Session::with_new();
        s.execute(CREATE, &json!({"text": "Haus Apfel Brot"}))?;
        s.execute(SET, &json!({"library": library.0}))?;
        assert_eq!(shown(&s)?, [word("Apfel", "Apfel2.png"), word("Brot", "Brot.png")]);
        Ok(())
    }

    #[test]
    fn the_folder_check_names_the_pictures_no_text_can_show() -> Result<()> {
        let library = TestLibrary::new(
            "check",
            &[
                ("Apfel.png", 1),
                ("Apfel2.png", 2),
                ("Guten Morgen.png", 3),
                ("!!!.png", 4),
                ("PMS/a.png", 5),
                ("PMS/Anna.png", 6),
                ("Fingeralphabet/a.png", 7),
            ],
        )?;
        std::fs::write(library.0.join("Haus.png"), b"no picture").map_err(|e| bad(CONVERT, e.to_string()))?;
        let result = Session::with_new().execute("signtext.checkLibrary", &json!({"library": library.0}))?;
        let mut problems: Vec<_> = result["problems"].as_array().into_iter().flatten().map(|p| (p["key"].as_str(), p["reason"].as_str())).collect();
        problems.sort_unstable();
        assert_eq!(problems, [(Some("!!!.png"), Some("noWord")), (Some("Haus.png"), Some("unreadable")), (Some("PMS/Anna.png"), Some("letterName"))]);
        Ok(())
    }

    #[test]
    fn search_ranks_the_whole_folder_and_its_hits_can_be_inserted() -> Result<()> {
        let library = TestLibrary::new(
            "search",
            &[("Apfelbaum.png", 1), ("Apfel.png", 2), ("Bratapfel.png", 3), ("Apfelsaft trinken.png", 4), ("Haus.png", 5), ("Bäume.png", 6)],
        )?;
        let mut s = Session::with_new();
        s.execute(CREATE, &json!({"text": "Obst"}))?;
        let mut names = |query: &str| -> Result<Vec<Value>> {
            let hits = s.execute("signtext.search", &json!({"query": query, "library": library.0}))?;
            Ok(hits.as_array().into_iter().flatten().map(|hit| hit["name"].clone()).collect())
        };
        // The word itself first, then what begins with it; only the best three.
        assert_eq!(names("apfel")?, ["Apfel", "Apfelbaum", "Apfelsaft trinken"]);
        assert_eq!(names("trin")?, ["Apfelsaft trinken"]);
        assert_eq!(names("baeu")?.first(), Some(&json!("Bäume")));
        assert!(names("xyz")?.is_empty() && names(" ")?.is_empty());
        s.execute("signtext.replaceSign", &json!({"start": 0, "end": 4, "library": library.0, "key": "Apfelbaum.png"}))?;
        assert_eq!(shown(&s)?, [word("Obst", "Apfelbaum.png")]);
        assert!(s.execute("signtext.replaceSign", &json!({"start": 0, "end": 4, "library": library.0, "key": "../fremd.png"})).is_err());
        Ok(())
    }

    #[test]
    fn a_hidden_sign_stays_hidden_until_it_is_shown_again() -> Result<()> {
        let library = TestLibrary::new("hidden", &[("Apfel1.png", 1), ("Apfel2.png", 2)])?;
        let mut s = Session::with_new();
        s.execute(CREATE, &json!({"text": "Apfel"}))?;
        s.execute(SET, &json!({"library": library.0}))?;
        s.execute("signtext.replaceSign", &json!({"start": 0, "end": 5, "library": library.0, "key": "Apfel2.png"}))?;
        s.execute(HIDE, &json!({"start": 0, "end": 5}))?;
        s.execute(SET, &json!({"text": "Ein Apfel", "library": library.0}))?;
        assert_eq!(shown(&s)?, [("Apfel".to_owned(), None)]);
        s.execute(HIDE, &json!({"start": 4, "end": 9, "hidden": false}))?;
        assert_eq!(shown(&s)?, [word("Apfel", "Apfel2.png")]);
        Ok(())
    }

    #[test]
    fn sign_text_becomes_a_plain_text_box_with_its_formatting() -> Result<()> {
        let mut s = Session::with_new();
        let made = s.execute(CREATE, &json!({"text": "Apfel\nBrot"}))?;
        s.execute("format.size", &json!({"size": 30}))?;
        s.execute(TO_TEXT, &json!({}))?;
        let id = id_param(&made, "id", CREATE)?.ok_or_else(|| bad(CREATE, "no id"))?;
        let shape = s.doc()?.shape(id).ok_or_else(|| bad(CREATE, "no shape"))?;
        assert!(shape.sign_text.is_none());
        let body = shape.text.as_ref().ok_or_else(|| bad(CREATE, "no text"))?;
        assert_eq!(body.text(), "Apfel\nBrot");
        assert!(body.paragraphs.iter().flat_map(|p| &p.runs).all(|r| r.props.size == Some(30.0)));
        s.execute("edit.undo", &json!({}))?;
        assert_eq!(sign(&s)?.text, "Apfel\nBrot");
        Ok(())
    }

    #[test]
    fn find_and_replace_reaches_sign_text_and_keeps_other_pictures() -> Result<()> {
        let library = TestLibrary::new("replace", &[("Apfel.png", 1)])?;
        let mut s = Session::with_new();
        s.execute(CREATE, &json!({"text": "Tee Apfel Tee Apfel Tee"}))?;
        s.execute(SET, &json!({"library": library.0}))?;
        s.execute("text.replace", &json!({"text": "Tee", "with": "Milch", "all": true}))?;
        assert_eq!(sign(&s)?.text, "Milch Apfel Milch Apfel Milch");
        assert_eq!(shown(&s)?, [word("Apfel", "Apfel.png"), word("Apfel", "Apfel.png")]);
        Ok(())
    }

    #[test]
    fn sign_formatting_and_picture_controls_keep_text_and_images_together() -> Result<()> {
        let mut s = Session::with_new();
        let png = deckcraft_render::Image { width: 4, height: 4, pixels: [23, 88, 123, 255].repeat(16) }.to_png();
        let media = s.edit(|doc, _| doc.add_media("synthetic.png", "image/png", png).ok_or_else(|| bad(CREATE, "cannot add image")))?;
        let made = s.execute(
            CREATE,
            &json!({"text":"Apfel Brot", "width": 500,
            "annotations":[{"start":0,"end":5,"pictures":[{"signId":"apple","media":media}]}]}),
        )?;
        let id = id_param(&made, "id", CREATE)?.ok_or_else(|| bad(CREATE, "no sign text id"))?;
        let measurements = |s: &Session| -> Result<(f64, f64)> {
            let st = s.doc()?;
            let shape = st.shape(id).ok_or_else(|| bad(CREATE, "no shape"))?;
            let sign = shape.sign_text.as_ref().ok_or_else(|| bad(CREATE, "no sign text"))?;
            let ctx = st.current_slide().and_then(|slide| Ctx::for_slide(&st.doc, slide)).ok_or_else(|| bad(CREATE, "no slide context"))?;
            let layout = deckcraft_render::sign_text::layout(&ctx, sign);
            assert_eq!(layout.words.len(), 2);
            assert_eq!(sign.annotations[0].pictures[0].media, media);
            assert!(shape.text.is_none());
            Ok((layout.words[0].1.height(), layout.words[1].1.x0 - layout.words[0].1.x1))
        };
        let mut gaps = Vec::new();
        for size in [16.0, 32.0] {
            s.execute("format.size", &json!({"size":size}))?;
            s.execute(SET, &json!({"pictureGap":0.0}))?;
            let touching = measurements(&s)?.0;
            s.execute(SET, &json!({"pictureGap":0.25}))?;
            gaps.push(measurements(&s)?.0 - touching);
        }
        assert!(gaps[0] > 0.0 && (gaps[1] - 2.0 * gaps[0]).abs() < 1e-6);
        s.execute("format.size", &json!({"size":16.0}))?;
        let initial = measurements(&s)?;
        s.execute("format.size", &json!({"size": 28}))?;
        s.execute("format.bold", &json!({"on": true}))?;
        s.execute("format.alignRight", &json!({}))?;
        let format = s.execute("format.state", &json!({}))?;
        assert_eq!(format["size"], 28.0);
        assert_eq!(format["bold"], true);
        assert_eq!(format["align"], "r");
        let formatted = measurements(&s)?;
        assert!(formatted.0 > initial.0);
        s.execute(SET, &json!({"pictureScale": 0.6, "wordSpacing": 2.0}))?;
        let adjusted = measurements(&s)?;
        assert!(adjusted.0 < formatted.0 && adjusted.1 > formatted.1);
        assert_eq!(s.execute("format.state", &json!({}))?["size"], 28.0);
        Ok(())
    }

    #[test]
    fn converts_a_formatted_slide_text_box_using_local_sign_images() -> Result<()> {
        let library = TestLibrary::new("convert", &[])?;
        let png = deckcraft_render::Image { width: 4, height: 4, pixels: [190, 18, 88, 255].repeat(16) }.to_png();
        std::fs::write(library.0.join("Apfel.png"), png).map_err(|e| bad(CONVERT, e.to_string()))?;
        let variant = deckcraft_render::Image { width: 9, height: 4, pixels: [25, 30, 45, 255].repeat(36) }.to_png();
        let key = "Apfel (Umriss).png";
        std::fs::write(library.0.join(key), variant).map_err(|e| bad(CONVERT, e.to_string()))?;
        std::fs::write(library.0.join("gebaerden_config.txt"), "E:Äpfel|Apfel\n").map_err(|e| bad(CONVERT, e.to_string()))?;

        let mut s = Session::with_new();
        let inserted = s.execute("insert.textBox", &json!({"text":"Äpfel und Apfel", "rect":[90, 90, 300, 70]}))?;
        let id = id_param(&inserted, "id", CONVERT)?.ok_or_else(|| bad(CONVERT, "missing text box"))?;
        s.edit(|doc, sel| {
            let body = crate::shapes_mut(doc, sel)
                .and_then(|shapes| deckcraft_model::find_shape_mut(shapes, id))
                .and_then(|s| s.text.as_mut())
                .ok_or_else(|| bad(CONVERT, "missing source text"))?;
            let para = &mut body.paragraphs[0];
            para.props.align = Some(deckcraft_model::text::Align::Center);
            para.runs = vec![
                deckcraft_model::text::Run::with(
                    "Äpfel",
                    deckcraft_model::text::RunProps { font: Some("DejaVu Sans".into()), size: Some(33.0), bold: Some(true), ..Default::default() },
                ),
                deckcraft_model::text::Run::with(" und Apfel", deckcraft_model::text::RunProps { italic: Some(true), ..Default::default() }),
            ];
            Ok(())
        })?;
        let result = s.execute(CONVERT, &json!({"library": library.0}))?;
        let shape = s.doc()?.shape(id).ok_or_else(|| bad(CONVERT, "missing converted object"))?;
        let sign = shape.sign_text.as_ref().ok_or_else(|| bad(CONVERT, "expected native sign text"))?;
        assert_eq!(sign.text, "Äpfel und Apfel");
        assert_eq!(sign.annotations.len(), 2);
        assert_eq!(sign.annotations[0].pictures[0].media, sign.annotations[1].pictures[0].media);
        assert!(result["unresolved"].as_array().is_some_and(|spans| spans.len() == 1));
        assert_eq!(sign.styles[0].props.font.as_deref(), Some("DejaVu Sans"));
        assert_eq!(sign.styles[0].props.size, Some(33.0));
        assert_eq!(sign.styles[0].props.bold, Some(true));
        assert_eq!(sign.styles[1].props.italic, Some(true));
        assert_eq!(sign.styles[0].align, Some(deckcraft_model::text::Align::Center));
        let original = sign.clone();
        let start = sign.text.rfind("Apfel").ok_or_else(|| bad(CONVERT, "missing second word"))?;
        let mut target = json!({"id": id, "start": start, "end": sign.text.len(), "library": library.0});
        let choices = s.execute("signtext.alternatives", &target)?;
        assert!(choices.as_array().is_some_and(|choices| choices.iter().any(|choice| choice["key"] == key)));
        target["key"] = json!(key);
        s.execute("signtext.replaceSign", &target)?;
        let active = |s: &Session| -> Result<SignText> {
            s.doc()?.shape(id).and_then(|sh| sh.sign_text.clone()).ok_or_else(|| bad(CONVERT, "missing sign text"))
        };
        let changed = active(&s)?;
        assert_eq!(changed.annotations[0], original.annotations[0]);
        assert_eq!(changed.annotations[1].pictures[0].sign_id, key);
        assert_eq!(changed.styles, original.styles);
        s.execute("edit.undo", &json!({}))?;
        assert_eq!(active(&s)?, original);
        s.execute("edit.undo", &json!({}))?;
        let st = s.doc()?;
        assert!(st.shape(id).is_some_and(|sh| sh.text.is_some() && sh.sign_text.is_none()));
        assert!(st.doc.media.is_empty());
        Ok(())
    }

    #[test]
    fn persists_one_editable_object_with_sign_media_and_reflows() -> Result<()> {
        let mut s = Session::with_new();
        let color = [15, 182, 91, 255];
        let png = deckcraft_render::Image { width: 4, height: 4, pixels: color.repeat(16) }.to_png();
        let media = s.edit(|doc, _| doc.add_media("synthetic.png", "image/png", png).ok_or_else(|| bad(CREATE, "could not allocate test media")))?;
        let text = "Apfel und Brot\nNoch ein Apfel.";
        let created = s.execute(
            CREATE,
            &json!({
                "text": text, "framed": true, "width": 360,
                "dictionary": {"Apfel": ["apple"], "Brot": ["bread-1", "bread-2"]},
                "images": {"apple": media}
            }),
        )?;
        assert!(created["unresolved"].as_array().is_some_and(|spans| spans.iter().any(|span| span["candidates"] == json!(["bread-1", "bread-2"]))));
        let id = id_param(&created, "id", CREATE)?.ok_or_else(|| bad(CREATE, "missing ID"))?;
        let shape = |s: &Session| -> Result<Shape> { s.doc()?.shape(id).cloned().ok_or_else(|| bad(CREATE, "missing shape")) };
        let original_height = shape(&s)?.xfrm.map(|x| x.h);
        s.execute(SET, &json!({"lineSpacing":2.0,"pictureGap":0.75}))?;
        let taller = shape(&s)?.xfrm.map(|x| x.h);
        assert!(taller > original_height);
        s.execute(SET, &json!({"pictureGap":0.25}))?;
        let spaced = shape(&s)?.xfrm.map(|x| x.h);
        assert!(spaced > original_height && spaced < taller);
        assert!(s.execute(SET, &json!({"lineSpacing":-1.0})).is_err());
        let wide = shape(&s)?.xfrm.ok_or_else(|| bad(CREATE, "missing bounds"))?;
        assert!(matches!(s.hit_test(deckcraft_geom::Point::new(wide.x + wide.w / 2.0, wide.y + wide.h / 2.0), 1.0),
            Some(crate::tools::Hit::Shape { id: selected, text: false }) if selected == id));
        assert!(shape(&s)?.children().is_empty());
        s.execute(SET, &json!({"id": id, "width": 90}))?;
        let narrow = shape(&s)?.xfrm.ok_or_else(|| bad(CREATE, "missing bounds"))?;
        assert!(narrow.h > wide.h);
        assert!(
            s.execute(
                SET,
                &json!({
                    "id": id, "annotations": [{"start":1,"end":5,"pictures":[{"signId":"apple","media":media}]}]
                })
            )
            .is_err()
        );
        let new_text = format!("Neu! {text}");
        s.execute(SET, &json!({"id": id, "text": new_text}))?;
        let original = shape(&s)?.sign_text.ok_or_else(|| bad(CREATE, "missing native text"))?;
        assert_eq!(original.text, new_text);
        assert_eq!(original.annotations.len(), 2);
        assert!(original.annotations.iter().all(|a| original.text.get(a.start..a.end) == Some("Apfel")));
        let bytes = super::super::file::save_bytes(&s.doc()?.doc, "deckcraft")?;
        let loaded = deckcraft_format::load(&bytes).map_err(|e| bad(CREATE, e.to_string()))?;
        let restored = deckcraft_model::find_shape(&loaded.slides[0].shapes, id).and_then(|sh| sh.sign_text.as_ref());
        assert_eq!(restored, Some(&original));
        assert!(loaded.media(media).is_some_and(|item| !item.data.is_empty()));
        let img = deckcraft_render::render_slide(&loaded, 0, &Default::default());
        assert!(img.pixels.chunks_exact(4).any(|p| p == color));
        assert!(super::super::file::save_bytes(&loaded, "pdf")?.starts_with(b"%PDF-"));
        Ok(())
    }
}
