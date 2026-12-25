//! Tables with sign text: a picture in the left column, a sentence with its signs in the right one.
//!
//! The table is an ordinary [`Table`]; only its cells differ ([`Cell::sign_text`],
//! [`Cell::picture`]), so rows, borders and widths are edited with the `table.*` commands.

use deckcraft_geom::Xfrm;
use deckcraft_model::text::RunProps;
use deckcraft_model::{Cell, CellPicture, Line, MediaId, Shape, ShapeKind, SignText, Table};
use serde_json::{Value, json};

use super::{CommandSpec, NO_ID_SPACE, bad, bool_or, cmd, f64_param, has_selection, has_slide, str_param, usize_param};
use crate::{Result, Session, Target};

const CREATE: &str = "signtable.create";
const PICTURE: &str = "signtable.picture";
const LINE_COLOR: &str = "signtable.lineColor";
const MAX_ROWS: usize = 75;
const ROW_HEIGHT: f64 = 120.0;
const TEXT_SIZE: f64 = 20.0;
/// The lines the `grid` table style draws where a cell has none of its own.
const GRID_WIDTH: f64 = 0.75;

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "signtable.create",
            "Rezeptseite einfügen",
            [],
            None,
            "{rows?: 1-75 (default 3), x?, y?, width?, look?: from signtext.look} → {id}: a table with a picture cell on the left and sign text on the right of every row",
            has_slide,
            create
        ),
        cmd!(
            "signtable.picture",
            "Bild im Tabellenfeld",
            [],
            None,
            "{id?, cell: [r, c] of a picture cell, path?, data?: base64, name?, library?: local picture folder, key?: which picture of `library` from signtext.search, none?: bool (take the picture out)}",
            has_selection,
            picture
        ),
        cmd!(
            "signtable.lineColor",
            "Rahmenfarbe",
            [],
            None,
            "{id?, color}: colour every line of the table; widths stay, and so do places without a line",
            has_selection,
            line_color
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
        return Err(bad(CREATE, "Rezeptseiten sind auf Folien verfügbar."));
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
        row.cells =
            vec![Cell { picture: Some(CellPicture::default()), ..Cell::new("") }, Cell { sign_text: Some(Box::new(sign.clone())), ..Cell::new("") }];
    }
    let height = table.height();
    let x = f64_param(p, "x").unwrap_or((page.width - width) / 2.0);
    let y = f64_param(p, "y").unwrap_or(((page.height - height) / 2.0).max(0.0));
    let shape = Shape { name: "Rezeptseite".into(), xfrm: Some(Xfrm::new(x, y, width, height)), kind: ShapeKind::Table(table), ..Default::default() };
    let id = super::insert::add_shape(s, CREATE, shape, true)?;
    super::sign_look::dress_new(s, id, p)?;
    Ok(json!({"id": id}))
}

fn picture(s: &mut Session, p: &Value) -> Result<Value> {
    let (r, c) = super::table::cell_param(p, "cell", PICTURE)?.ok_or_else(|| bad(PICTURE, "missing `cell`"))?;
    let new = if bool_or(p, "none", false) {
        CellPicture::default()
    } else if let (Some(root), Some(key)) = (str_param(p, "library"), str_param(p, "key")) {
        let picture = s.edit(|doc, _| super::sign_library::replace_picture(doc, std::path::Path::new(root), key, Default::default()))?;
        CellPicture { media: Some(picture.media), aspect: picture.aspect, found_for: None }
    } else {
        let (name, bytes) = super::insert::media_bytes(p, PICTURE)?;
        let (w, h) = deckcraft_render::natural_size(&bytes).filter(|(w, h)| *w > 0.0 && *h > 0.0).ok_or_else(|| {
            let name = str_param(p, "name").unwrap_or(&name);
            bad(PICTURE, format!("„{name}“ ist kein lesbares Bild."))
        })?;
        let kind = super::insert::content_type(&name, &bytes);
        let media: MediaId = s.edit(|doc, _| doc.add_media(&name, kind, bytes).ok_or_else(|| bad(PICTURE, NO_ID_SPACE)))?;
        CellPicture { media: Some(media), aspect: w / h, found_for: None }
    };
    super::table::with_table(s, p, PICTURE, move |t| {
        let cell = t.cell_mut(r, c).filter(|cell| cell.picture.is_some()).ok_or_else(|| bad(PICTURE, "Dieses Feld ist kein Bildfeld."))?;
        // What was taken out stays out until the word changes.
        let settled = cell.sign_text.as_ref().filter(|_| new.media.is_none()).map(|sign| sign.text.clone());
        cell.picture = Some(CellPicture { found_for: settled, ..new.clone() });
        Ok(())
    })
}

fn line_color(s: &mut Session, p: &Value) -> Result<Value> {
    let color = super::color_param(p, "color").ok_or_else(|| bad(LINE_COLOR, "Gib eine gültige Farbe an."))?;
    super::table::with_table(s, p, LINE_COLOR, move |t| {
        color_lines(t, &color);
        Ok(())
    })
}

/// Draw all lines of `t` in `color`; those left out stay out.
pub(super) fn color_lines(t: &mut Table, color: &deckcraft_model::ColorRef) {
    for line in t.rows.iter_mut().flat_map(|row| &mut row.cells).flat_map(|cell| &mut cell.borders) {
        match line {
            Some(line) if line.fill.as_ref().is_some_and(deckcraft_model::Fill::is_none) => {}
            Some(line) => line.fill = Some(deckcraft_model::Fill::solid(color.clone())),
            None => *line = Some(Line::solid(color.clone(), GRID_WIDTH)),
        }
    }
}

#[cfg(test)]
mod tests {
    use deckcraft_render::{RenderOpts, render_slide};

    use super::*;
    use crate::cmd::base64_encode;

    fn png(shade: u8) -> Vec<u8> {
        deckcraft_render::Image { width: 6, height: 4, pixels: [shade, 140, 20, 255].repeat(24) }.to_png()
    }

    /// A folder of sign pictures that goes away with the test.
    struct Library(std::path::PathBuf);

    impl Library {
        fn new(name: &str, words: &[&str]) -> Self {
            let path = std::env::temp_dir().join(format!("educraft-table-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            for (i, word) in words.iter().enumerate() {
                std::fs::write(path.join(format!("{word}.png")), png(20 * i as u8)).unwrap();
            }
            Library(path)
        }
    }

    impl Drop for Library {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn table(s: &Session) -> &Table {
        let st = s.doc().unwrap();
        match &st.shape(st.selection.shapes[0]).unwrap().kind {
            ShapeKind::Table(t) => t,
            other => panic!("no table: {other:?}"),
        }
    }

    fn sign(s: &Session, row: usize) -> &SignText {
        table(s).cell(row, 1).unwrap().sign_text.as_deref().unwrap()
    }

    /// The words of a row that show a picture, with how many they show.
    fn signed(s: &Session, row: usize) -> Vec<(String, usize)> {
        let sign = sign(s, row);
        sign.annotations.iter().map(|a| (sign.text[a.start..a.end].to_owned(), a.pictures.len())).collect()
    }

    fn recipe(library: &Library) -> Session {
        let mut s = Session::with_new();
        s.execute("signtable.create", &json!({"rows": 2})).unwrap();
        for (row, text) in ["Alle Zutaten abwiegen.", "Nusscreme rühren."].iter().enumerate() {
            s.execute("text.edit", &json!({"cell": [row, 1]})).unwrap();
            s.type_text(text).unwrap();
        }
        s.execute("signtext.refresh", &json!({"library": library.0})).unwrap();
        s.execute("text.exit", &json!({})).unwrap();
        s
    }

    #[test]
    fn typing_in_the_cells_of_a_table_brings_their_signs() {
        let library = Library::new("typing", &["Zutaten", "abwiegen", "rühren"]);
        let s = recipe(&library);
        assert_eq!(sign(&s, 0).text, "Alle Zutaten abwiegen.");
        assert_eq!(signed(&s, 0), [("Zutaten".to_owned(), 1), ("abwiegen".to_owned(), 1)]);
        assert_eq!(signed(&s, 1), [("rühren".to_owned(), 1)]);
    }

    #[test]
    fn a_word_takes_several_signs_and_gives_them_back() {
        let library = Library::new("several", &["Nuss", "Creme", "rühren"]);
        let mut s = recipe(&library);
        let word = json!({"cell": [1, 1], "start": 0, "end": 9, "library": library.0});
        for (key, add) in [("Nuss.png", false), ("Creme.png", true)] {
            let mut p = word.clone();
            p["key"] = json!(key);
            p["add"] = json!(add);
            s.execute("signtext.replaceSign", &p).unwrap();
        }
        assert_eq!(signed(&s, 1)[0], ("Nusscreme".to_owned(), 2));
        s.execute("signtext.removeSign", &json!({"cell": [1, 1], "start": 0, "end": 9, "index": 0})).unwrap();
        assert_eq!(sign(&s, 1).annotations[0].pictures[0].sign_id, "Creme.png");
        assert!(s.execute("signtext.removeSign", &json!({"cell": [1, 1], "start": 0, "end": 9, "index": 0})).is_err());
    }

    #[test]
    fn a_new_row_works_like_its_neighbour_and_the_others_keep_theirs() {
        let library = Library::new("rows", &["Zutaten"]);
        let mut s = recipe(&library);
        s.execute("signtext.set", &json!({"pictureScale": 2.0})).unwrap();
        s.execute("table.insertRowBelow", &json!({"row": 0})).unwrap();
        assert_eq!(table(&s).n_rows(), 3);
        assert!(sign(&s, 1).text.is_empty());
        assert_eq!(sign(&s, 1).picture_scale, sign(&s, 0).picture_scale);
        assert_eq!(table(&s).cell(1, 0).unwrap().picture, Some(CellPicture::default()));
        assert_eq!(sign(&s, 2).text, "Nusscreme rühren.");
        s.execute("table.deleteRow", &json!({"row": 1})).unwrap();
        assert_eq!(sign(&s, 1).text, "Nusscreme rühren.");
        // A merge would throw one of the texts away.
        assert!(s.execute("table.merge", &json!({"from": [0, 1], "to": [1, 1]})).is_err());
    }

    #[test]
    fn a_row_grows_with_its_signs() {
        let library = Library::new("grow", &["Zutaten"]);
        let mut s = recipe(&library);
        let heights = |s: &Session| {
            let st = s.doc().unwrap();
            crate::cmd::table_drawn_heights(&st.doc, &st.selection, table(s))
        };
        let before = heights(&s);
        s.execute("signtext.set", &json!({"cell": [0, 1], "pictureScale": 4.0})).unwrap();
        let after = heights(&s);
        assert!(after[0] > before[0]);
        assert_eq!(after[1], before[1]);
    }

    #[test]
    fn formatting_find_and_delete_reach_the_sign_cells() {
        let library = Library::new("format", &["Zutaten", "Mehl"]);
        let mut s = recipe(&library);
        s.execute("format.size", &json!({"size": 30})).unwrap();
        assert!((0..2).all(|row| sign(&s, row).styles.iter().all(|style| style.props.size == Some(30.0))));
        s.execute("text.replace", &json!({"text": "Nusscreme", "with": "Mehl", "all": true})).unwrap();
        assert_eq!(sign(&s, 1).text, "Mehl rühren.");
        s.execute("table.selectCells", &json!({"from": [0, 0], "to": [0, 1]})).unwrap();
        s.execute("edit.delete", &json!({})).unwrap();
        assert!(sign(&s, 0).text.is_empty() && sign(&s, 0).annotations.is_empty());
        assert_eq!(sign(&s, 1).text, "Mehl rühren.");
    }

    #[test]
    fn a_saved_table_keeps_its_signs_and_pictures() {
        let library = Library::new("save", &["Zutaten"]);
        let mut s = recipe(&library);
        s.execute("signtable.picture", &json!({"cell": [0, 0], "name": "foto.png", "data": base64_encode(&png(200))})).unwrap();
        assert!(s.execute("signtable.picture", &json!({"cell": [0, 1], "data": base64_encode(&png(200))})).is_err());
        assert!(s.execute("text.edit", &json!({"cell": [0, 0]})).is_err());
        let before = table(&s).clone();
        let bytes = crate::cmd::file::save_bytes(&s.doc().unwrap().doc, "deckcraft").unwrap();
        s.execute("file.openBytes", &json!({"name": "rezept.deckcraft", "data": base64_encode(&bytes)})).unwrap();
        let doc = &s.doc().unwrap().doc;
        let shape = doc.slides[0].shapes.iter().find(|sh| sh.has_sign_content()).unwrap();
        let ShapeKind::Table(after) = &shape.kind else { panic!("no table") };
        assert_eq!(*after, before);
        let picture = after.cell(0, 0).unwrap().picture.as_ref().unwrap();
        assert!(doc.media(picture.media.unwrap()).is_some());
        assert!(doc.media(after.cell(0, 1).unwrap().sign_text.as_ref().unwrap().annotations[0].pictures[0].media).is_some());
    }

    #[test]
    fn the_powerpoint_file_shows_the_table_with_its_signs_on_top() {
        let library = Library::new("pptx", &["Zutaten", "abwiegen"]);
        let mut s = recipe(&library);
        s.execute("signtable.picture", &json!({"cell": [0, 0], "name": "foto.png", "data": base64_encode(&png(200))})).unwrap();
        let doc = s.doc().unwrap().doc.clone();
        let back = crate::cmd::file::open_presentation("rezept.pptx", &crate::cmd::file::save_bytes(&doc, "pptx").unwrap()).unwrap();
        let shapes = &back.slides[0].shapes;
        let at = shapes.iter().position(|sh| matches!(sh.kind, ShapeKind::Table(_))).unwrap();
        let mut counts = (0, 0);
        deckcraft_model::walk(&shapes[at + 1..], &mut |sh, _| {
            counts.0 += usize::from(matches!(sh.kind, ShapeKind::Picture { .. }));
            counts.1 += usize::from(sh.text.as_ref().is_some_and(|t| !t.is_empty()));
        });
        assert_eq!(counts, (3, 5), "three pictures and five words");
        let image = |p: &deckcraft_model::Presentation| render_slide(p, 0, &RenderOpts { scale: 1.0, ..Default::default() });
        let (a, b) = (image(&doc), image(&back));
        let differing = a.pixels.chunks(4).zip(b.pixels.chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 60)).count();
        assert!(differing * 100 < a.pixels.len() / 4, "{differing} pixels differ");
    }
}
