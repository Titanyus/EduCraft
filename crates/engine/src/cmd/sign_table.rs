//! Tables with sign text: a picture in the left column, a sentence with its signs in the right one.
//!
//! The table is an ordinary [`Table`]; only its cells differ ([`Cell::sign_text`],
//! [`Cell::picture`]), so rows, borders and widths are edited with the `table.*` commands.

use deckcraft_geom::Xfrm;
use deckcraft_model::text::RunProps;
use deckcraft_model::{Cell, CellPicture, MediaId, Shape, ShapeKind, SignText, Table};
use serde_json::{Value, json};

use super::{CommandSpec, NO_ID_SPACE, bad, bool_or, cmd, f64_param, has_selection, has_slide, str_param, usize_param};
use crate::{Result, Session, Target};

const CREATE: &str = "signtable.create";
const PICTURE: &str = "signtable.picture";
const MAX_ROWS: usize = 75;
const ROW_HEIGHT: f64 = 120.0;
const TEXT_SIZE: f64 = 20.0;

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "signtable.create",
            "Gebärdentabelle einfügen",
            [],
            None,
            "{rows?: 1-75 (default 3), x?, y?, width?} → {id}: a table with a picture cell on the left and sign text on the right of every row",
            has_slide,
            create
        ),
        cmd!(
            "signtable.picture",
            "Bild im Tabellenfeld",
            [],
            None,
            "{id?, cell: [r, c] of a picture cell, path?, data?: base64, name?, none?: bool (take the picture out)}",
            has_selection,
            picture
        ),
    ]
}

/// The empty sign text of a new cell that goes with `like`: its look and sizes without its words.
pub(super) fn blank_like(like: &SignText) -> SignText {
    let styles = like.styles.first().map(|style| deckcraft_model::SignStyle { start: 0, end: 0, ..style.clone() });
    SignText { text: String::new(), annotations: Vec::new(), styles: styles.into_iter().collect(), ..like.clone() }
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    let st = s.doc()?;
    if st.selection.target != Target::Slides {
        return Err(bad(CREATE, "Gebärdentabellen sind auf Folien verfügbar."));
    }
    let rows = usize_param(p, "rows").unwrap_or(3).clamp(1, MAX_ROWS);
    let page = st.doc.slide_size;
    let width = f64_param(p, "width").unwrap_or(page.width * 0.86);
    if !(200.0..=4000.0).contains(&width) {
        return Err(bad(CREATE, "Die Breite muss zwischen 200 und 4000 pt liegen."));
    }
    let props = RunProps { size: Some(TEXT_SIZE), ..Default::default() };
    let mut sign = SignText::empty(width);
    sign.styles.push(deckcraft_model::SignStyle { start: 0, end: 0, props, align: None });
    sign.picture_scale = 1.4;
    let mut table = Table::new(rows, 2, width, ROW_HEIGHT);
    table.style = "grid".into();
    table.first_row = false;
    table.band_row = false;
    table.cols = vec![width * 0.25, width * 0.75];
    for row in &mut table.rows {
        row.cells = vec![
            Cell { picture: Some(CellPicture::default()), ..Cell::new("") },
            Cell { sign_text: Some(Box::new(sign.clone())), ..Cell::new("") },
        ];
    }
    let height = table.height();
    let x = f64_param(p, "x").unwrap_or((page.width - width) / 2.0);
    let y = f64_param(p, "y").unwrap_or(((page.height - height) / 2.0).max(0.0));
    let shape = Shape {
        name: "Gebärdentabelle".into(),
        xfrm: Some(Xfrm::new(x, y, width, height)),
        kind: ShapeKind::Table(table),
        ..Default::default()
    };
    let id = super::insert::add_shape(s, CREATE, shape, true)?;
    Ok(json!({"id": id}))
}

fn picture(s: &mut Session, p: &Value) -> Result<Value> {
    let (r, c) = super::table::cell_param(p, "cell", PICTURE)?.ok_or_else(|| bad(PICTURE, "missing `cell`"))?;
    let new = if bool_or(p, "none", false) {
        CellPicture::default()
    } else {
        let (name, bytes) = super::insert::media_bytes(p, PICTURE)?;
        let (w, h) = deckcraft_render::natural_size(&bytes).filter(|(w, h)| *w > 0.0 && *h > 0.0).ok_or_else(|| {
            let name = str_param(p, "name").unwrap_or(&name);
            bad(PICTURE, format!("„{name}“ ist kein lesbares Bild."))
        })?;
        let kind = super::insert::content_type(&name, &bytes);
        let media: MediaId = s.edit(|doc, _| doc.add_media(&name, kind, bytes).ok_or_else(|| bad(PICTURE, NO_ID_SPACE)))?;
        CellPicture { media: Some(media), aspect: w / h }
    };
    super::table::with_table(s, p, PICTURE, move |t| {
        let slot = t.cell_mut(r, c).and_then(|cell| cell.picture.as_mut()).ok_or_else(|| bad(PICTURE, "Dieses Feld ist kein Bildfeld."))?;
        *slot = new.clone();
        Ok(())
    })
}
