//! Takes a sign object on the slide apart into the ordinary objects a PowerPoint file would hold:
//! pictures, text boxes and, for a recipe, a table.

use deckcraft_model::{ShapeKind, find_shape, sibling_list_mut};
use serde_json::{Value, json};

use super::{CommandSpec, NO_ID_SPACE, bad, cmd, has_selection, sign_text};
use crate::{EngineError, Result, Session, ShapeId};

const SPLIT: &str = "signtext.split";

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "signtext.split",
        "In Einzelteile auflösen",
        [],
        None,
        "{id? (of a sign text, recipe page or cover)} → {ids} of the ordinary pictures, text boxes (one per word) and table that take its place, all selected",
        has_selection,
        split
    )]
}

fn split(s: &mut Session, p: &Value) -> Result<Value> {
    let id = sign_text::selected(s, p, SPLIT)?;
    let shape = s.doc()?.shape(id).filter(|shape| !shape.locked && shape.has_sign_content());
    let shape = shape.ok_or_else(|| bad(SPLIT, "Wähle ein entsperrtes Gebärdenobjekt aus."))?;
    let table = matches!(shape.kind, ShapeKind::Table(_));
    if shape.sign_text.as_ref().is_some_and(|sign| sign.text.trim().is_empty()) {
        return Err(bad(SPLIT, "Der Gebärdentext ist noch leer."));
    }
    let group = s.edit(|doc, sel| {
        let shapes = super::current_shapes(doc, sel).cloned().ok_or_else(|| bad(SPLIT, "no slide"))?;
        // The new objects take their numbers from the open document, the layout is read from a copy.
        let before = doc.clone();
        let ctx = super::text::ctx_for(&before, sel).ok_or_else(|| bad(SPLIT, "no slide"))?;
        let mut next_id = || doc.alloc_id().map(ShapeId).ok_or_else(|| EngineError::Other(NO_ID_SPACE.into()));
        let mut shapes = crate::sign_export::split_shapes(&ctx, &shapes, &[id], &mut next_id)?;
        // The signs and words of a table lie in a group of their own right above it.
        let group = if table {
            let siblings = sibling_list_mut(&mut shapes, id);
            siblings.and_then(|list| list.get(list.iter().position(|shape| shape.id == id)? + 1)).map(|shape| shape.id)
        } else {
            find_shape(&shapes, id).map(|shape| shape.id)
        };
        if let Some(list) = crate::shapes_mut(doc, sel) {
            *list = shapes;
        }
        group.ok_or_else(|| bad(SPLIT, "no such shape"))
    })?;
    super::arrange::ungroup(s, &json!({"ids": [group]}))?;
    if table {
        s.select(|_, sel| {
            sel.shapes.insert(0, id);
            sel.text = None;
            sel.cells = None;
        })?;
    }
    Ok(json!({"ids": s.doc()?.selection.shapes}))
}
