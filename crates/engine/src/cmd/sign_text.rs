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

use super::{CommandSpec, bad, cmd, has_selection, has_slide, id_param, xfrm_of};
use crate::{Result, Session, Target};

const CREATE: &str = "signtext.create";
const CONVERT: &str = "signtext.convert";
const SET: &str = "signtext.set";
const INSPECT: &str = "signtext.inspect";

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "signtext.create",
            "Insert Sign Text",
            [],
            None,
            "{text, x?, y?, width?, framed?, annotations?: [{start,end,pictures:[{signId,media}]}], dictionary?, images?: object mapping sign IDs to embedded media IDs, assign?: {phrase,media}} → {id, unresolved}",
            has_slide,
            create
        ),
        cmd!(
            "signtext.convert",
            "Convert to Sign Text",
            [],
            None,
            "{id?, framed?, library?: local image folder, annotations?, dictionary?, images?} → {id, unresolved}",
            has_selection,
            convert
        ),
        cmd!(
            "signtext.set",
            "Edit Sign Text",
            [],
            None,
            "{id?, text?, width?, framed?, annotations?, dictionary?, images?, assign?: {phrase,media}} → {id, unresolved}",
            has_selection,
            set
        ),
        cmd!(query "signtext.inspect", "Inspect Sign Text", [], None, "{id?} → original text, picture annotations and layout options", has_selection, inspect),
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
        return Err(bad(command, "a sign ID must not be empty"));
    }
    let item =
        doc.media(p.media).filter(|m| m.link.is_none()).ok_or_else(|| bad(command, "sign image media must be embedded in the presentation"))?;
    let (w, h) = deckcraft_render::natural_size(&item.data).ok_or_else(|| bad(command, "sign image must be a readable raster picture"))?;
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
            sign.annotations.push(SignAnnotation { start: entry.start, end: entry.start + surface.len(), pictures: images });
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
                assigned.push(SignAnnotation { start: span.start, end: span.end, pictures: vec![image] });
                continue;
            }
            unresolved.push(json!({"start": span.start, "end": span.end, "candidates": span.candidates}));
        }
        sign.annotations.extend(assigned);
        sign.annotations.sort_by_key(|a| a.start);
    }
    Ok(unresolved)
}

/// Keep ranges on unchanged words before and after the edit. The changed middle is reassigned
/// explicitly or on the next catalog lookup, so an old sign cannot land on a changed word.
fn update_text(sign: &mut SignText, text: &str) {
    if text == sign.text {
        return;
    }
    let prefix = sign.text.chars().zip(text.chars()).take_while(|(a, b)| a == b).map(|(ch, _)| ch.len_utf8()).sum::<usize>();
    let suffix =
        sign.text[prefix..].chars().rev().zip(text[prefix..].chars().rev()).take_while(|(a, b)| a == b).map(|(ch, _)| ch.len_utf8()).sum::<usize>();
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
    let starts: std::collections::HashSet<_> = text.unicode_word_indices().map(|(i, _)| i).collect();
    let ends: std::collections::HashSet<_> = text.unicode_word_indices().map(|(i, w)| i + w.len()).collect();
    let old_len = sign.text.len();
    sign.annotations.retain_mut(|a| {
        if a.start >= a.end || a.end > old_len {
            return false;
        }
        if a.end <= prefix {
            return starts.contains(&a.start) && ends.contains(&a.end);
        }
        if a.start < old_tail {
            return false;
        }
        a.start = new_tail + a.start - old_tail;
        a.end = new_tail + a.end - old_tail;
        starts.contains(&a.start) && ends.contains(&a.end)
    });
    sign.text = text.to_owned();
}

fn options(doc: &Presentation, p: &Value, sign: &mut SignText, command: &str) -> Result<Vec<Value>> {
    if let Some(value) = p.get("text") {
        let text =
            value.as_str().filter(|s| s.len() <= MAX_TEXT_BYTES).ok_or_else(|| bad(command, "text must be a string of at most 8192 UTF-8 bytes"))?;
        update_text(sign, text);
    }
    if sign.text.len() > MAX_TEXT_BYTES {
        return Err(bad(command, "text exceeds 8192 UTF-8 bytes"));
    }
    if let Some(value) = p.get("width") {
        sign.width =
            value.as_f64().filter(|w| (60.0..=4000.0).contains(w)).ok_or_else(|| bad(command, "width must be between 60 and 4000 points"))?;
    }
    if let Some(value) = p.get("framed") {
        sign.framed = value.as_bool().ok_or_else(|| bad(command, "framed must be a boolean"))?;
    }
    let unresolved = pictures(doc, p, sign, command)?;
    if let Some(value) = p.get("assign") {
        let phrase = value
            .get("phrase")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.contains(['\n', '\r']))
            .ok_or_else(|| bad(command, "enter a word or phrase on one line"))?;
        let starts: std::collections::HashSet<_> = sign.text.unicode_word_indices().map(|(i, _)| i).collect();
        let ends: std::collections::HashSet<_> = sign.text.unicode_word_indices().map(|(i, w)| i + w.len()).collect();
        let mut matches = sign.text.match_indices(phrase).map(|(i, _)| i).filter(|i| starts.contains(i) && ends.contains(&(i + phrase.len())));
        let start = matches.next().ok_or_else(|| bad(command, "the phrase does not occur as whole words in this text"))?;
        if matches.next().is_some() {
            return Err(bad(command, "the phrase occurs more than once; use a unique phrase or an explicit annotation range"));
        }
        let end = start + phrase.len();
        let media = value
            .get("media")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .map(MediaId)
            .ok_or_else(|| bad(command, "choose an embedded sign image"))?;
        let image = picture(doc, PictureInput { media, sign_id: phrase.into() }, command)?;
        sign.annotations.retain(|a| a.end <= start || a.start >= end);
        sign.annotations.push(SignAnnotation { start, end, pictures: vec![image] });
        sign.annotations.sort_by_key(|a| a.start);
    }
    Ok(unresolved)
}

fn layout_shape(s: &Session, shape: &mut Shape, sign: SignText, command: &str, reflow: bool) -> Result<()> {
    let st = s.doc()?;
    let ctx = st.current_slide().and_then(|slide| Ctx::for_slide(&st.doc, slide)).ok_or_else(|| bad(command, "no slide layout"))?;
    let bounds = deckcraft_render::sign_text::layout(&ctx, &sign);
    let mut x = shape.xfrm.unwrap_or_default();
    let (sx, sy) = if let Some(prior) = shape.sign_text.as_ref().filter(|_| !reflow) {
        let metrics = deckcraft_render::sign_text::layout(&ctx, prior);
        (x.w / metrics.width, x.h / metrics.height)
    } else {
        (1.0, 1.0)
    };
    x.w = bounds.width * sx;
    x.h = bounds.height * sy;
    shape.xfrm = Some(x);
    shape.geom = Geom::preset(if sign.framed { "roundRect" } else { "rect" });
    shape.line = Some(if sign.framed { Line::solid(ColorRef::scheme(SchemeSlot::Tx1), 1.0) } else { Line::none() });
    shape.text = None;
    shape.text_box = false;
    shape.ph = None;
    shape.fill = Some(Fill::None);
    shape.descr.clone_from(&sign.text);
    shape.sign_text = Some(sign);
    Ok(())
}

fn selected(s: &Session, p: &Value, command: &str) -> Result<ShapeId> {
    let selection = &s.doc()?.selection;
    if selection.target != Target::Slides {
        return Err(bad(command, "sign text is available on slides"));
    }
    if let Some(id) = id_param(p, "id", command)? {
        return Ok(id);
    }
    match selection.shapes.as_slice() {
        [id] => Ok(*id),
        _ => Err(bad(command, "select one object")),
    }
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    let st = s.doc()?;
    if st.selection.target != Target::Slides || p.get("text").is_none() {
        return Err(bad(CREATE, "sign text needs a slide and text"));
    }
    let mut sign = SignText { text: String::new(), annotations: Vec::new(), styles: Vec::new(), width: 360.0, framed: false };
    let unresolved = options(&st.doc, p, &mut sign, CREATE)?;
    let mut shape = Shape {
        name: "Sign Text".into(),
        xfrm: Some(Xfrm::new(super::f64_param(p, "x").unwrap_or(60.0), super::f64_param(p, "y").unwrap_or(60.0), 0.0, 0.0)),
        ..Default::default()
    };
    layout_shape(s, &mut shape, sign, CREATE, true)?;
    let id = super::insert::add_shape(s, CREATE, shape, true)?;
    Ok(json!({"id": id, "unresolved": unresolved}))
}

fn convert(s: &mut Session, p: &Value) -> Result<Value> {
    let id = selected(s, p, CONVERT)?;
    let st = s.doc()?;
    let mut shape = st
        .shape(id)
        .filter(|sh| matches!(sh.kind, ShapeKind::Shape) && !sh.locked && sh.sign_text.is_none())
        .cloned()
        .ok_or_else(|| bad(CONVERT, "select an unlocked text shape"))?;
    if shape.ph.is_some() {
        super::edit::detach_on_slide(&st.doc, &st.selection, std::slice::from_mut(&mut shape));
    }
    let body = shape.text.as_ref().filter(|body| !body.is_empty()).ok_or_else(|| bad(CONVERT, "select a shape with text"))?;
    let ctx = st.current_slide().and_then(|slide| Ctx::for_slide(&st.doc, slide)).ok_or_else(|| bad(CONVERT, "no slide layout"))?;
    let mut text = String::new();
    let mut styles = Vec::new();
    for (index, para) in body.paragraphs.iter().enumerate() {
        if index > 0 {
            text.push('\n');
        }
        let align = resolve::para(&ctx, &shape, para).align;
        for r in &para.runs {
            let start = text.len();
            if matches!(r.kind, deckcraft_model::text::RunKind::Break) {
                text.push('\n');
            } else {
                text.push_str(&r.text);
            }
            if start < text.len() {
                let mut props = resolve::run(&ctx, &shape, para, &r.props);
                props.font = Some(resolve::font_family(&ctx, &props));
                props.size = props.size.or(Some(18.0));
                styles.push(SignStyle { start, end: text.len(), props, align });
            }
        }
    }
    let x = xfrm_of(&st.doc, &st.selection, &shape);
    shape.xfrm = Some(x);
    let mut sign = SignText { text, annotations: Vec::new(), styles, width: x.w.clamp(60.0, 4000.0), framed: false };
    let mut unresolved = options(&st.doc, p, &mut sign, CONVERT)?;
    if let Some(library) = p.get("library") {
        let path = library.as_str().filter(|p| !p.trim().is_empty()).ok_or_else(|| bad(CONVERT, "specify a local sign-image folder"))?;
        if !sign.annotations.is_empty() || p.get("dictionary").is_some() || p.get("annotations").is_some() {
            return Err(bad(CONVERT, "supply either a library folder or explicit image mappings"));
        }
        unresolved = s.edit(|doc, _| super::sign_library::attach(doc, &mut sign, path))?;
    }
    layout_shape(s, &mut shape, sign, CONVERT, true)?;
    replace(s, shape, CONVERT)?;
    Ok(json!({"id": id, "unresolved": unresolved}))
}

fn replace(s: &mut Session, shape: Shape, command: &str) -> Result<()> {
    s.edit(|doc, sel| {
        let target = crate::shapes_mut(doc, sel)
            .and_then(|tree| deckcraft_model::find_shape_mut(tree, shape.id))
            .ok_or_else(|| bad(command, "object is no longer on the slide"))?;
        if sel.text.as_ref().is_some_and(|t| t.shape == shape.id) {
            sel.text = None;
        }
        *target = shape;
        Ok(())
    })
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let id = selected(s, p, SET)?;
    let st = s.doc()?;
    let mut shape = st.shape(id).filter(|sh| !sh.locked).cloned().ok_or_else(|| bad(SET, "select an unlocked sign-text object"))?;
    let mut sign = shape.sign_text.clone().ok_or_else(|| bad(SET, "select a sign-text object"))?;
    let unresolved = options(&st.doc, p, &mut sign, SET)?;
    layout_shape(s, &mut shape, sign, SET, p.get("width").is_some())?;
    replace(s, shape, SET)?;
    Ok(json!({"id": id, "unresolved": unresolved}))
}

fn inspect(s: &mut Session, p: &Value) -> Result<Value> {
    let id = selected(s, p, INSPECT)?;
    let sign = s.doc()?.shape(id).and_then(|sh| sh.sign_text.as_ref()).ok_or_else(|| bad(INSPECT, "select a sign-text object"))?;
    Ok(json!(sign))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_a_formatted_slide_text_box_using_local_sign_images() -> Result<()> {
        let directory = std::env::temp_dir().join(format!("educraft-sign-library-{}", std::process::id()));
        std::fs::create_dir(&directory).map_err(|e| bad(CONVERT, e.to_string()))?;
        struct TestLibrary(std::path::PathBuf);
        impl Drop for TestLibrary {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let library = TestLibrary(directory);
        let png = deckcraft_render::Image { width: 4, height: 4, pixels: [190, 18, 88, 255].repeat(16) }.to_png();
        std::fs::write(library.0.join("Apfel.png"), png).map_err(|e| bad(CONVERT, e.to_string()))?;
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
        assert!(super::super::file::save_bytes(&loaded, "pptx").is_err());
        assert!(super::super::file::save_bytes(&loaded, "pdf")?.starts_with(b"%PDF-"));
        Ok(())
    }
}
