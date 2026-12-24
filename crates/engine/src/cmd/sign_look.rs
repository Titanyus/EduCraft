//! The look of sign text as one value: sizes, distances, frame and lettering without the words.
//! Applied to other sign text it makes both look the same; the interface keeps such looks as presets.

use deckcraft_model::text::{Align, RunProps};
use deckcraft_model::{Fill, Shape, ShapeId, ShapeKind, SignStyle, SignText};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::sign_text::{self, SignAt};
use super::{CommandSpec, bad, cmd, has_selection};
use crate::{Result, Session};

const LOOK: &str = "signtext.look";
const APPLY: &str = "signtext.applyLook";

/// The text properties of a look, as [`RunProps`] names them. The others belong to single words
/// (links, language, superscript) and stay as they are.
const TEXT: [&str; 11] = ["font", "fontEa", "fontCs", "size", "bold", "italic", "underline", "underlineColor", "strike", "fill", "highlight"];

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(query "signtext.look", "Aussehen des Gebärdentexts", [], None,
            "{id?} → {pictureScale, pictureGap, wordSpacing, lineSpacing, framed?, cornerRadius?, frameWidth?, frameFill?, background?, text: {font, size, bold, …}, align?} for signtext.applyLook. Text properties that differ between words are left out, except font and size, which are those of the first word",
            has_selection, look),
        cmd!(
            "signtext.applyLook",
            "Aussehen auf Gebärdentext anwenden",
            [],
            None,
            "{id?, look: from signtext.look (what it leaves out stays as it is; a table ignores the frame and background)} → {id}",
            has_selection,
            apply
        ),
    ]
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Look {
    #[serde(skip_serializing_if = "Option::is_none")]
    picture_scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    picture_gap: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    word_spacing: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line_spacing: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    framed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    corner_radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    frame_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    frame_fill: Option<Fill>,
    #[serde(skip_serializing_if = "Option::is_none")]
    background: Option<Fill>,
    /// Keys of [`TEXT`]; null is the automatic value.
    text: Map<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    align: Option<Align>,
}

/// The value all of `values` have, else `None`.
fn shared<T: PartialEq>(mut values: impl Iterator<Item = T>) -> Option<T> {
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

fn unusable(error: impl std::fmt::Display) -> crate::EngineError {
    bad(APPLY, format!("Das Preset ist nicht lesbar: {error}"))
}

/// A fill with a picture of its presentation, which no other one has.
fn is_picture(value: &Value) -> bool {
    value["kind"] == "picture"
}

fn portable(fill: &Fill) -> bool {
    !matches!(fill, Fill::Picture(_))
}

fn text_look(sign: &SignText) -> Result<Map<String, Value>> {
    let props: Vec<Value> =
        sign.styles.iter().map(|style| serde_json::to_value(&style.props)).collect::<std::result::Result<_, _>>().map_err(unusable)?;
    let mut text = Map::new();
    for key in TEXT {
        let mut values = props.iter().map(|props| &props[key]);
        let value = if matches!(key, "font" | "size") { values.next() } else { shared(values) };
        if let Some(value) = value.filter(|value| !is_picture(value)) {
            text.insert(key.into(), value.clone());
        }
    }
    // Sign text without a size of its own is drawn at the default one.
    if text.get("size").is_none_or(Value::is_null) {
        text.insert("size".into(), json!(super::sign_body::DEFAULT_SIZE));
    }
    Ok(text)
}

/// The first sign text of `shape`, whose values the interface shows for the whole object. The
/// fields of a cover have sizes of another kind, so it has no look.
fn first_sign(shape: &Shape) -> Option<&SignText> {
    match &shape.kind {
        ShapeKind::Table(table) if table.is_cover() => None,
        ShapeKind::Table(table) => table.sign_cells().next().map(|(_, sign)| sign),
        _ => shape.sign_text.as_ref(),
    }
}

fn no_look(command: &str) -> crate::EngineError {
    bad(command, "Wähle einen Gebärdentext oder eine Rezeptseite aus.")
}

fn look(s: &mut Session, p: &Value) -> Result<Value> {
    let id = sign_text::selected(s, p, LOOK)?;
    let shape = s.doc()?.shape(id).ok_or_else(|| no_look(LOOK))?;
    let sign = first_sign(shape).ok_or_else(|| no_look(LOOK))?;
    let own = shape.sign_text.is_some();
    let line = shape.line.as_ref().filter(|_| own && sign.framed);
    let look = Look {
        picture_scale: Some(sign.picture_scale),
        picture_gap: Some(sign.picture_gap),
        word_spacing: Some(sign.word_spacing),
        line_spacing: Some(sign.line_spacing),
        framed: own.then_some(sign.framed),
        corner_radius: own.then_some(sign.corner_radius),
        frame_width: line.map(|line| line.width.unwrap_or(1.0)),
        frame_fill: line.and_then(|line| line.fill.clone()).filter(portable),
        background: shape.fill.clone().filter(|_| own).filter(portable),
        text: text_look(sign)?,
        align: shared(sign.styles.iter().map(|style| style.align)).flatten(),
    };
    serde_json::to_value(look).map_err(unusable)
}

/// `props` with the text properties of a look.
fn dressed(props: &RunProps, text: &Map<String, Value>) -> Result<RunProps> {
    let mut value = serde_json::to_value(props).map_err(unusable)?;
    for key in TEXT {
        if let Some(new) = text.get(key) {
            value[key] = new.clone();
        }
    }
    serde_json::from_value(value).map_err(unusable)
}

fn apply(s: &mut Session, p: &Value) -> Result<Value> {
    let id = sign_text::selected(s, p, APPLY)?;
    let given = p.get("look").ok_or_else(|| bad(APPLY, "missing `look`"))?;
    let look: Look = serde_json::from_value(given.clone()).map_err(unusable)?;
    if let Some(size) = look.text.get("size")
        && !size.as_f64().is_some_and(|size| (1.0..=4000.0).contains(&size))
    {
        return Err(bad(APPLY, "Die Schriftgröße muss zwischen 1 und 4000 pt liegen."));
    }
    if ![&look.frame_fill, &look.background].into_iter().flatten().all(portable) {
        return Err(unusable("picture fill"));
    }
    if look.text.iter().any(|(key, value)| !TEXT.contains(&key.as_str()) || is_picture(value)) {
        return Err(unusable("unknown text property"));
    }
    dressed(&RunProps::default(), &look.text)?;
    if first_sign(s.doc()?.shape(id).ok_or_else(|| no_look(APPLY))?).is_none() {
        return Err(no_look(APPLY));
    }
    let restyle = |sign: &mut SignText| {
        sign_text::restyle(sign, |style: &mut SignStyle| {
            // Checked above on empty properties, and the keys do not depend on each other.
            if let Ok(props) = dressed(&style.props, &look.text) {
                style.props = props;
            }
            style.align = look.align.or(style.align);
        });
    };
    let mut sizes = json!({});
    for (key, value) in [
        ("pictureScale", look.picture_scale),
        ("pictureGap", look.picture_gap),
        ("wordSpacing", look.word_spacing),
        ("lineSpacing", look.line_spacing),
    ] {
        if let Some(value) = value {
            sizes[key] = json!(value);
        }
    }
    if matches!(s.doc()?.shape(id).map(|shape| &shape.kind), Some(ShapeKind::Table(_))) {
        sign_text::change_cells(s, id, APPLY, |doc, sign| {
            sign_text::options(doc, &sizes, sign, APPLY)?;
            restyle(sign);
            Ok(Vec::new())
        })?;
        return Ok(json!({"id": id}));
    }
    if let Some(framed) = look.framed {
        sizes["framed"] = json!(framed);
    }
    if let Some(radius) = look.corner_radius {
        sizes["cornerRadius"] = json!(radius);
    }
    if let Some(width) = look.frame_width {
        sizes["frameWidth"] = json!(width);
    }
    apply_to_object(s, id, &sizes, &look, restyle)?;
    Ok(json!({"id": id}))
}

fn apply_to_object(s: &mut Session, id: ShapeId, options: &Value, look: &Look, restyle: impl Fn(&mut SignText)) -> Result<()> {
    let (mut shape, mut sign) = sign_text::load(s, SignAt { shape: id, cell: None }, APPLY)?;
    sign_text::options(&s.doc()?.doc, options, &mut sign, APPLY)?;
    let frame_width = sign_text::frame_width(options, &sign, APPLY)?;
    restyle(&mut sign);
    sign_text::unscale(s, &shape, &mut sign, APPLY)?;
    sign_text::layout_shape(s, &mut shape, sign, APPLY, true)?;
    sign_text::set_frame_width(&mut shape, frame_width);
    if let Some(background) = &look.background {
        shape.fill = Some(background.clone());
    }
    if let (Some(fill), Some(line)) = (&look.frame_fill, shape.line.as_mut().filter(|_| look.framed == Some(true))) {
        line.fill = Some(fill.clone());
    }
    sign_text::replace(s, shape, APPLY)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(s: &Session, id: &Value) -> Shape {
        s.doc().unwrap().shapes().iter().find(|shape| json!(shape.id) == *id).unwrap().clone()
    }

    fn create(s: &mut Session, params: &Value) -> Value {
        s.execute("signtext.create", params).unwrap()["id"].clone()
    }

    #[test]
    fn a_look_makes_other_sign_text_the_same_in_one_undo_step() {
        let mut s = Session::with_new();
        let model = json!({"text": "Apfel Brot", "framed": true, "cornerRadius": 20, "frameWidth": 3, "pictureScale": 1.5, "wordSpacing": 0.5});
        let from = create(&mut s, &model);
        s.execute("format.size", &json!({"size": 24})).unwrap();
        s.execute("format.bold", &json!({})).unwrap();
        s.execute("format.alignCenter", &json!({})).unwrap();
        s.execute("shape.fill", &json!({"id": from, "color": "#FFEEAA"})).unwrap();
        s.execute("shape.line", &json!({"id": from, "color": "#336699"})).unwrap();
        let look = s.execute(LOOK, &json!({"id": from})).unwrap();
        let to = create(&mut s, &json!({"text": "Milch", "width": 200}));
        let (before, steps) = (sign(&s, &to), s.doc().unwrap().history.undo.len());
        s.execute(APPLY, &json!({"id": to, "look": look})).unwrap();
        assert_eq!(s.execute(LOOK, &json!({"id": to})).unwrap(), look);
        let (model, after) = (sign(&s, &from), sign(&s, &to));
        assert!(after.fill == model.fill && after.line == model.line);
        let after = after.sign_text.unwrap();
        assert_eq!((after.text.as_str(), after.width), ("Milch", 200.0), "words and width are the object's own");
        assert_eq!(s.doc().unwrap().history.undo.len(), steps + 1);
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(sign(&s, &to), before);
    }

    /// Emphasis on single words is neither part of a look nor lost to one that says nothing about it.
    #[test]
    fn what_differs_between_words_stays() {
        let mut s = Session::with_new();
        let id = create(&mut s, &json!({"text": "Apfel Brot"}));
        s.execute("text.edit", &json!({"id": id})).unwrap();
        s.execute("text.select", &json!({"anchor": [0, 0], "caret": [0, 5]})).unwrap();
        s.execute("format.bold", &json!({})).unwrap();
        s.execute("text.exit", &json!({})).unwrap();
        let bold = |s: &Session| sign(s, &id).sign_text.unwrap().styles.iter().map(|style| style.props.bold).collect::<Vec<_>>();
        let words = bold(&s);
        assert!(words.len() > 1, "{words:?}");
        let mut look = s.execute(LOOK, &json!({"id": id})).unwrap();
        assert!(look["text"].get("bold").is_none(), "{look}");
        look["text"]["size"] = json!(30);
        s.execute(APPLY, &json!({"id": id, "look": look})).unwrap();
        assert_eq!(bold(&s), words);
    }

    #[test]
    fn a_table_takes_the_sizes_and_unusable_looks_change_nothing() {
        let mut s = Session::with_new();
        let from = create(&mut s, &json!({"text": "Apfel", "framed": true, "pictureScale": 2.0}));
        let look = s.execute(LOOK, &json!({"id": from})).unwrap();
        let table = s.execute("signtable.create", &json!({"rows": 2})).unwrap()["id"].clone();
        s.execute(APPLY, &json!({"id": table, "look": look})).unwrap();
        let ShapeKind::Table(cells) = sign(&s, &table).kind else { panic!("a table") };
        assert!(cells.sign_cells().all(|(_, sign)| sign.picture_scale == 2.0 && !sign.framed));
        let cover = s.execute("signcover.create", &json!({})).unwrap()["id"].clone();
        let before = sign(&s, &from);
        assert!(s.execute(APPLY, &json!({"id": cover, "look": look})).is_err());
        for bad in [
            json!({"pictureScale": 99}),
            json!({"text": {"size": 0}}),
            json!({"text": {"bold": "x"}}),
            json!({"shape": 1}),
            json!({"text": {"link": null}}),
            json!(3),
        ] {
            assert!(s.execute(APPLY, &json!({"id": from, "look": bad})).is_err(), "{bad}");
        }
        assert_eq!(sign(&s, &from), before);
    }
}
