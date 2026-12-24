//! Sign text for PowerPoint, which has no such object: every sign text becomes a group of ordinary
//! pictures and text boxes that stands where the sign text stood.
//!
//! A table keeps its rows and lines as an ordinary table; its signs, words and cell pictures lie on
//! top of it in one group, because PowerPoint takes no pictures into cells.
//!
//! The split is one-way and works on a copy, so the open presentation keeps its sign text.

use std::sync::Arc;

use deckcraft_geom::{Rect, Xfrm};
use deckcraft_model::resolve::Ctx;
use deckcraft_model::style::PictureFill;
use deckcraft_model::text::{Align, TextBody};
use deckcraft_model::{Fill, Geom, Line, MediaId, Presentation, Shape, ShapeId, ShapeKind, SignText, walk};
use deckcraft_render::sign_text::Layout;

use crate::cmd::NO_ID_SPACE;
use crate::cmd::reuse::scale_text;
use crate::{EngineError, Result};

/// What a save to PowerPoint tells callers that see no dialog (command line, automation).
pub const WARNING: &str =
    "Sign text was split into ordinary pictures and text boxes. It can't be edited as sign text in the PowerPoint file; keep a .deckcraft copy.";

/// The deepest group nesting that is followed, as in [`walk`].
const MAX_DEPTH: usize = 64;

/// Whether a file written as `format` can only hold sign text split into pictures and text boxes.
pub fn splits_sign_text(format: &str) -> bool {
    matches!(format, "pptx" | "potx" | "ppsx")
}

/// How many sign texts and tables with signs or picture cells `doc` holds, on slides, layouts and masters.
pub fn count(doc: &Presentation) -> usize {
    let mut n = 0;
    let mut add = |shapes| walk(shapes, &mut |shape, _| n += usize::from(shape.has_sign_content()));
    for slide in &doc.slides {
        add(&slide.shapes);
    }
    for master in doc.masters.iter().chain(&doc.notes_master).chain(&doc.handout_master) {
        add(&master.shapes);
        for layout in &master.layouts {
            add(&layout.shapes);
        }
    }
    n
}

/// A copy of `doc` with every sign text split up, or `None` when it has none.
pub fn split(doc: &Presentation) -> Result<Option<Presentation>> {
    if count(doc) == 0 {
        return Ok(None);
    }
    let mut out = doc.clone();
    let mut next_id = || out.alloc_id().map(ShapeId).ok_or_else(|| EngineError::Other(NO_ID_SPACE.into()));
    let mut slides = Vec::new();
    for (i, slide) in doc.slides.iter().enumerate() {
        if has_sign_text(&slide.shapes) {
            let ctx = Ctx::for_slide(doc, slide).ok_or_else(|| EngineError::Other("Kein Folienlayout vorhanden.".into()))?;
            slides.push((i, split_shapes(&ctx, &slide.shapes, &all_signs(&slide.shapes), &mut next_id)?));
        }
    }
    let mut masters = Vec::new();
    for master in doc.masters.iter().chain(&doc.notes_master).chain(&doc.handout_master) {
        let mut changed = Arc::clone(master);
        if has_sign_text(&master.shapes) {
            Arc::make_mut(&mut changed).shapes =
                split_shapes(&Ctx::for_master(doc, master), &master.shapes, &all_signs(&master.shapes), &mut next_id)?;
        }
        for (i, layout) in master.layouts.iter().enumerate() {
            if has_sign_text(&layout.shapes) {
                let shapes = split_shapes(&Ctx::for_layout(doc, master, layout), &layout.shapes, &all_signs(&layout.shapes), &mut next_id)?;
                if let Some(layout) = Arc::make_mut(&mut changed).layouts.get_mut(i) {
                    layout.shapes = shapes;
                }
            }
        }
        masters.push(changed);
    }
    for (i, shapes) in slides {
        if let Some(slide) = out.slides.get_mut(i) {
            Arc::make_mut(slide).shapes = shapes;
        }
    }
    let targets = out.masters.iter_mut().chain(&mut out.notes_master).chain(&mut out.handout_master);
    for (target, master) in targets.zip(masters) {
        *target = master;
    }
    Ok(Some(out))
}

fn has_sign_text(shapes: &[Shape]) -> bool {
    let mut found = false;
    walk(shapes, &mut |shape, _| found |= shape.has_sign_content());
    found
}

/// Every sign text and table with signs among `shapes`.
fn all_signs(shapes: &[Shape]) -> Vec<ShapeId> {
    let mut signs = Vec::new();
    walk(shapes, &mut |shape, _| {
        if shape.has_sign_content() {
            signs.push(shape.id);
        }
    });
    signs
}

/// `shapes` with the sign objects in `split` split up: a sign text becomes a group with its id, a
/// table gets a group right above it.
pub(crate) fn split_shapes(ctx: &Ctx, shapes: &[Shape], split: &[ShapeId], next_id: &mut dyn FnMut() -> Result<ShapeId>) -> Result<Vec<Shape>> {
    let mut out = shapes.to_vec();
    split_in(ctx, &mut out, (1.0, 1.0), 0, split, next_id)?;
    Ok(out)
}

/// `scale` is what the groups around `shapes` scale them by. PowerPoint scales the boxes in a group
/// but not their font sizes, so the text sizes take it on here.
fn split_in(
    ctx: &Ctx,
    shapes: &mut Vec<Shape>,
    scale: (f64, f64),
    depth: usize,
    split: &[ShapeId],
    next_id: &mut dyn FnMut() -> Result<ShapeId>,
) -> Result<()> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    let mut overlays = Vec::new();
    for (i, shape) in shapes.iter_mut().enumerate() {
        let chosen = split.contains(&shape.id);
        if chosen && shape.sign_text.is_some() {
            *shape = group(ctx, shape, scale, next_id)?;
            continue;
        }
        if chosen && shape.has_sign_content() {
            overlays.push((i + 1, table_overlay(ctx, shape, scale, next_id)?));
            continue;
        }
        let frame = shape.xfrm;
        match &mut shape.kind {
            // A connector can't hold on to a group; it keeps its place.
            ShapeKind::Connector { start, end } => {
                for site in [start, end] {
                    if site.is_some_and(|(id, _)| split.contains(&id)) {
                        *site = None;
                    }
                }
            }
            ShapeKind::Group { children, child } => {
                let inner = frame.map_or(scale, |x| (scale.0 * ratio(x.w, child.w), scale.1 * ratio(x.h, child.h)));
                split_in(ctx, children, inner, depth + 1, split, next_id)?;
            }
            _ => {}
        }
    }
    for (at, overlay) in overlays.into_iter().rev() {
        shapes.insert(at, overlay);
    }
    Ok(())
}

/// Turn the table `shape` into an ordinary one and return the group that shows its signs, words
/// and pictures on top. The rows keep the height they are drawn at.
fn table_overlay(ctx: &Ctx, shape: &mut Shape, scale: (f64, f64), next_id: &mut dyn FnMut() -> Result<ShapeId>) -> Result<Shape> {
    let ShapeKind::Table(table) = &mut shape.kind else { return Ok(Shape::default()) };
    let heights = deckcraft_render::table_row_heights(ctx, table, &deckcraft_text::NoFields);
    let mut children = Vec::new();
    for (media, rect) in deckcraft_render::table_cell_pictures(ctx, table) {
        children.push(picture_shape(next_id()?, "Bild", "", media, rect));
    }
    for (_, cell, sign, layout) in deckcraft_render::table_sign_layouts(ctx, table) {
        let place = |r: Rect| r + cell.origin().to_vec2();
        children.extend(pieces(sign, &layout, place, scale, next_id)?);
    }
    for (row, height) in table.rows.iter_mut().zip(&heights) {
        row.height = *height;
        for cell in &mut row.cells {
            cell.sign_text = None;
            cell.picture = None;
        }
    }
    let (w, h) = (table.width(), heights.iter().sum());
    let old = shape.xfrm.unwrap_or_default();
    let frame = Xfrm { w, h, ..old };
    shape.xfrm = Some(frame);
    Ok(Shape {
        id: next_id()?,
        name: "Gebärden".into(),
        xfrm: Some(frame),
        kind: ShapeKind::Group { children, child: Xfrm::new(0.0, 0.0, w, h) },
        hidden: shape.hidden,
        locked: shape.locked,
        ..Default::default()
    })
}

fn ratio(a: f64, b: f64) -> f64 {
    let r = a / b;
    if r.is_finite() && r > 0.0 { r } else { 1.0 }
}

/// The group that shows what the sign text `shape` shows. It keeps the shape's id, so animations
/// still find it.
fn group(ctx: &Ctx, shape: &Shape, scale: (f64, f64), next_id: &mut dyn FnMut() -> Result<ShapeId>) -> Result<Shape> {
    let Some(sign) = &shape.sign_text else { return Ok(shape.clone()) };
    let layout = deckcraft_render::sign_text::layout(ctx, sign);
    let frame = shape.xfrm.unwrap_or_else(|| Xfrm::new(0.0, 0.0, layout.width, layout.height));
    let (sx, sy) = (ratio(frame.w, layout.width), ratio(frame.h, layout.height));
    let place = |r: Rect| Rect::new(r.x0 * sx, r.y0 * sy, r.x1 * sx, r.y1 * sy);

    let mut children = Vec::new();
    let bare = matches!(shape.fill, Some(Fill::None)) && shape.line == Some(Line::none()) && shape.effects.is_none();
    if !bare {
        children.push(Shape {
            id: next_id()?,
            name: "Rahmen".into(),
            xfrm: Some(Xfrm::new(0.0, 0.0, frame.w, frame.h)),
            geom: shape.geom.clone(),
            fill: shape.fill.clone(),
            line: shape.line.clone(),
            effects: shape.effects.clone(),
            style: shape.style.clone(),
            decorative: true,
            ..Default::default()
        });
    }
    children.extend(pieces(sign, &layout, place, (sx * scale.0, sy * scale.1), next_id)?);
    Ok(Shape {
        id: shape.id,
        name: shape.name.clone(),
        xfrm: Some(frame),
        kind: ShapeKind::Group { children, child: Xfrm::new(0.0, 0.0, frame.w, frame.h) },
        hidden: shape.hidden,
        locked: shape.locked,
        descr: shape.descr.clone(),
        title: shape.title.clone(),
        decorative: shape.decorative,
        click: shape.click.clone(),
        hover: shape.hover.clone(),
        tags: shape.tags.clone(),
        ..Default::default()
    })
}

fn boxed(r: Rect) -> Xfrm {
    Xfrm::new(r.x0, r.y0, r.width(), r.height())
}

fn picture_shape(id: ShapeId, name: &str, descr: &str, media: MediaId, rect: Rect) -> Shape {
    Shape {
        id,
        name: name.into(),
        descr: descr.into(),
        xfrm: Some(boxed(rect)),
        kind: ShapeKind::Picture { fill: PictureFill { media, ..Default::default() } },
        geom: Geom::preset("rect"),
        ..Default::default()
    }
}

/// The pictures and words of a laid out sign text as shapes of their own. `place` maps the layout to
/// the group they go in, `scale` is what text sizes are scaled by.
fn pieces(
    sign: &SignText,
    layout: &Layout,
    place: impl Fn(Rect) -> Rect,
    scale: (f64, f64),
    next_id: &mut dyn FnMut() -> Result<ShapeId>,
) -> Result<Vec<Shape>> {
    let mut out = Vec::new();
    for (media, rect) in &layout.pictures {
        let word = layout
            .signs
            .iter()
            .chain(&layout.words)
            .find(|(_, word)| word.contains(rect.center()))
            .and_then(|(range, _)| sign.text.get(range.clone()));
        out.push(picture_shape(next_id()?, "Gebärde", word.unwrap_or_default(), *media, place(*rect)));
    }
    for label in &layout.labels {
        // Where the word is drawn, which its own box need not start with.
        let Some(line) = label.text.lines.first() else { continue };
        let rect = Rect::new(label.x + line.extent.0, label.y + line.top, label.x + line.extent.1, label.y + line.bottom);
        out.push(Shape {
            id: next_id()?,
            name: "Wort".into(),
            xfrm: Some(boxed(place(rect))),
            geom: Geom::preset("rect"),
            text_box: true,
            fill: Some(Fill::None),
            line: Some(Line::none()),
            text: Some(label_body(&label.body, scale)),
            ..Default::default()
        });
    }
    Ok(out)
}

/// The label's text for its own text box. It is centred, so a word that comes out wider or
/// narrower in PowerPoint stays under its sign.
fn label_body(body: &TextBody, scale: (f64, f64)) -> TextBody {
    let mut body = body.clone();
    for para in &mut body.paragraphs {
        para.props.align = Some(Align::Center);
        // The file does not store a paragraph's default size, so every run names its own.
        let size = para.def_props.size.take();
        for props in para.runs.iter_mut().map(|run| &mut run.props).chain([&mut para.end_props]) {
            props.size = props.size.or(size);
        }
    }
    scale_text(&mut body, scale.0, scale.1);
    body
}

#[cfg(test)]
mod tests {
    use deckcraft_render::{RenderOpts, render_slide};
    use serde_json::{Value, json};

    use super::*;
    use crate::Session;

    /// A slide with one framed sign text: a word with two signs, a phrase with one, and plain words.
    fn session() -> Result<(Session, ShapeId)> {
        let mut s = Session::with_new();
        s.execute("slide.layout", &json!({"layout": "Blank"}))?;
        let mut picture = |name: &str, color: [u8; 4], width: usize| {
            let png = deckcraft_render::Image { width: width as u32, height: 20, pixels: color.repeat(width * 20) }.to_png();
            s.edit(|doc, _| doc.add_media(name, "image/png", png).ok_or_else(|| EngineError::Other("no media id".into())))
        };
        let (red, blue) = (picture("red.png", [200, 20, 20, 255], 20)?, picture("blue.png", [20, 20, 200, 255], 30)?);
        let text = "Heute essen wir\nguten Kuchen im Garten.";
        let sign = |word: &str, media: &[deckcraft_model::MediaId]| {
            let start = text.find(word).unwrap_or_default();
            let pictures: Vec<Value> = media.iter().map(|m| json!({"signId": word, "media": m})).collect();
            json!({"start": start, "end": start + word.len(), "pictures": pictures})
        };
        let made = s.execute("signtext.create", &json!({"text": text, "framed": true, "width": 400}))?;
        let id = ShapeId(made["id"].as_u64().and_then(|id| u32::try_from(id).ok()).unwrap_or_default());
        s.execute(
            "signtext.set",
            &json!({"id": id, "annotations": [sign("essen", &[red, blue]), sign("guten Kuchen", &[blue]), sign("Garten", &[red])]}),
        )?;
        Ok((s, id))
    }

    fn reopened(doc: &Presentation) -> Result<Presentation> {
        crate::cmd::file::open_presentation("deck.pptx", &crate::cmd::file::save_bytes(doc, "pptx")?)
    }

    /// The share of the inked pixels that differ clearly between the two slides.
    fn difference(a: &Presentation, b: &Presentation) -> f64 {
        let [a, b] = [a, b].map(|doc| render_slide(doc, 0, &RenderOpts { scale: 1.0, ..Default::default() }).pixels);
        let (mut inked, mut differ) = (0.0, 0.0);
        for (a, b) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
            inked += f64::from(u8::from(a != [255; 4]));
            differ += f64::from(u8::from(a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 96)));
        }
        differ / inked.max(1.0)
    }

    #[test]
    fn the_powerpoint_file_shows_the_sign_text_as_pictures_and_text_boxes() -> Result<()> {
        let (s, id) = session()?;
        let doc = &s.doc()?.doc;
        let back = reopened(doc)?;
        assert!(difference(doc, &back) < 0.02, "{}", difference(doc, &back));

        assert_eq!((count(doc), count(&back)), (1, 0), "only the file loses the sign text");
        let split = split(doc)?.ok_or_else(|| EngineError::Other("nothing was split".into()))?;
        assert!(split.validate().is_empty(), "{:?}", split.validate());
        let group = deckcraft_model::find_shape(&split.slides[0].shapes, id).ok_or_else(|| EngineError::Other("the id is gone".into()))?;
        let described: Vec<&str> =
            group.children().iter().filter(|s| matches!(s.kind, ShapeKind::Picture { .. })).map(|s| s.descr.as_str()).collect();
        assert_eq!(described, ["essen", "essen", "guten Kuchen", "Garten."]);
        Ok(())
    }

    /// PowerPoint scales the boxes in a group, not their font sizes.
    #[test]
    fn a_resized_sign_text_in_a_resized_group_keeps_its_look() -> Result<()> {
        let (mut s, id) = session()?;
        let doc = Arc::make_mut(&mut s.doc_mut()?.doc);
        let outer = doc.alloc_id().map(ShapeId).unwrap_or_default();
        let slide = Arc::make_mut(&mut doc.slides[0]);
        slide.shapes.retain(|shape| shape.id == id);
        let mut sign = slide.shapes.remove(0);
        let frame = sign.xfrm.unwrap_or_default();
        sign.xfrm = Some(Xfrm::new(0.0, 0.0, frame.w * 0.5, frame.h * 0.5));
        sign.fill = Some(Fill::solid(deckcraft_model::ColorRef::rgb(deckcraft_color::Rgba::rgb(250, 240, 200))));
        slide.shapes.push(Shape {
            id: outer,
            xfrm: Some(Xfrm::new(100.0, 80.0, frame.w * 1.5, frame.h * 1.5)),
            kind: ShapeKind::Group { children: vec![sign], child: Xfrm::new(0.0, 0.0, frame.w * 0.5, frame.h * 0.5) },
            ..Default::default()
        });
        let doc = &s.doc()?.doc;
        let difference = difference(doc, &reopened(doc)?);
        assert!(difference < 0.02, "{difference}");
        Ok(())
    }

    /// Taking an object apart on the slide leaves only ordinary objects that look the same, and
    /// one step back brings it together again.
    #[test]
    fn a_sign_object_taken_apart_on_the_slide_looks_the_same() -> Result<()> {
        for kind in ["text", "page", "cover"] {
            let (mut s, sign) = session()?;
            let id = match kind {
                "text" => json!(sign),
                "page" => s.execute("signtable.create", &json!({"rows": 2, "y": 200}))?["id"].clone(),
                _ => s.execute("signcover.create", &json!({"heading": "Zutaten", "y": 200}))?["id"].clone(),
            };
            if kind != "text" {
                for (row, text) in [(0, "Mehl und Brot"), (1, "Salz")] {
                    let cell = if kind == "page" { [row, 1] } else { [1, row] };
                    s.execute("text.edit", &json!({"id": id, "cell": cell}))?;
                    s.type_text(text)?;
                }
                s.execute("text.exit", &json!({}))?;
            }
            s.execute("edit.select", &json!({"ids": [id]}))?;
            s.execute("shape.rotate", &json!({"deg": 20}))?;
            let (before, steps) = (s.doc()?.doc.clone(), s.doc()?.history.undo.len());
            let ids = s.execute("signtext.split", &json!({}))?["ids"].clone();
            let st = s.doc()?;
            assert_eq!(st.history.undo.len(), steps + 1, "{kind}");
            assert_eq!(json!(st.selection.shapes), ids, "{kind}");
            assert_eq!(count(&st.doc), usize::from(kind != "text"), "{kind}: the other sign text stays");
            let kinds: Vec<_> = st.selection.shapes.iter().filter_map(|id| st.shape(*id)).collect();
            assert!(kinds.iter().all(|shape| !matches!(shape.kind, ShapeKind::Group { .. })), "{kind}");
            assert_eq!(kinds.iter().filter(|shape| matches!(shape.kind, ShapeKind::Table(_))).count(), usize::from(kind != "text"));
            assert!(kinds.iter().filter(|shape| shape.text_box).count() >= 4, "{kind}");
            assert!(st.doc.validate().is_empty(), "{:?}", st.doc.validate());
            let difference = difference(&before, &st.doc);
            assert!(difference < 0.02, "{kind}: {difference}");
            s.execute("edit.undo", &json!({}))?;
            assert_eq!(s.doc()?.doc.slides, before.slides, "{kind}");
        }
        Ok(())
    }
}
