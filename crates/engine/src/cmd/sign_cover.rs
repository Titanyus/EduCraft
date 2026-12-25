//! The cover of a recipe: a heading with its signs, then fields of a picture, a sign and a word,
//! at most four in a row.
//!
//! It is a [`Table`] like the recipe page. Its fields ([`Cell::is_card`]) fill the rows one after
//! the other, so adding, removing and moving one lets the others follow.

use deckcraft_geom::Xfrm;
use deckcraft_model::text::{Align, RunProps};
use deckcraft_model::{Cell, CellPicture, Line, Shape, ShapeId, ShapeKind, SignArrangement, SignStyle, SignText, Table, table::Row};
use serde_json::{Value, json};

use super::{CommandSpec, bad, cmd, f64_param, has_selection, has_slide, id_param, str_param, usize_param};
use crate::{Result, Session, Target};

const CREATE: &str = "signcover.create";
const ADD: &str = "signcover.addField";
const REMOVE: &str = "signcover.removeField";
const MOVE: &str = "signcover.moveField";
const SET: &str = "signcover.set";
const FIND: &str = "signcover.findPictures";
const PER_ROW: usize = 4;
const MAX_FIELDS: usize = 100;
const FIELD_HEIGHT: f64 = 150.0;
const HEADING_HEIGHT: f64 = 60.0;
const NO_FIELD: &str = "Wähle ein Feld des Deckblatts aus.";

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "signcover.create",
            "Rezept-Deckblatt einfügen",
            [],
            None,
            "{fields?: 1-100 (default 4), heading?: text, x?, y?, width?, look?: from signtext.look} → {id}: a table with a heading and fields of a picture, a sign and a word, four in a row",
            has_slide,
            create
        ),
        cmd!(
            "signcover.addField",
            "Feld hinzufügen",
            [],
            None,
            "{id?, after?: [r, c] of a field (default the last)} → {id, cell: [r, c] of the new field}",
            has_selection,
            add
        ),
        cmd!("signcover.removeField", "Feld entfernen", [], None, "{id?, cell: [r, c]} → {id}", has_selection, remove),
        cmd!(
            "signcover.moveField",
            "Feld verschieben",
            [],
            None,
            "{id?, cell: [r, c], by: how many places forward (negative moves it back)} → {id, cell: [r, c] where it is now}",
            has_selection,
            move_field
        ),
        cmd!(
            "signcover.set",
            "Rezept-Deckblatt anpassen",
            [],
            None,
            "{id?, heading?: bool (true: only the heading, default only the fields), pictureScale?: 0.25-4, pictureGap?: 0-4, wordSpacing?: 0-4, lineSpacing?: 0-4, size?: font size in pt}",
            has_selection,
            set
        ),
        // Completes what was just typed, like signtext.refresh.
        CommandSpec {
            id: "signcover.findPictures",
            label: "Bilder ergänzen",
            menu: &[],
            shortcut: None,
            params: "{id?, library: local folder of pictures named after what they show} — put the matching picture into every field, except where one was chosen or taken out by hand; not an undo step → {id, missing: [[r, c]]}",
            enabled: has_selection,
            run: find_pictures,
            journal: false,
            undoable: false,
        },
    ]
}

fn sign_text(width: f64, arrangement: SignArrangement, size: f64, align: Option<Align>) -> SignText {
    let props = RunProps { size: Some(size), bold: (arrangement == SignArrangement::Behind).then_some(true), ..Default::default() };
    SignText { arrangement, styles: vec![SignStyle { start: 0, end: 0, props, align }], ..SignText::empty(width) }
}

fn field(sign: SignText) -> Cell {
    Cell { sign_text: Some(Box::new(sign)), picture: Some(CellPicture::default()), ..Cell::new("") }
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    let st = s.doc()?;
    if st.selection.target != Target::Slides {
        return Err(bad(CREATE, "Rezept-Deckblätter sind auf Folien verfügbar."));
    }
    let count = usize_param(p, "fields").unwrap_or(PER_ROW).clamp(1, MAX_FIELDS);
    let page = st.doc.slide_size;
    let width = f64_param(p, "width").unwrap_or(page.width * 0.86);
    if !(200.0..=4000.0).contains(&width) {
        return Err(bad(CREATE, "Die Breite muss zwischen 200 und 4000 pt liegen."));
    }
    let mut heading = sign_text(width, SignArrangement::Behind, 24.0, None);
    if let Some(text) = str_param(p, "heading") {
        super::sign_text::options(&st.doc, &json!({"text": text}), &mut heading, CREATE)?;
    }
    let typing = heading.text.is_empty();
    let mut table = Table::new(1, PER_ROW, width, HEADING_HEIGHT);
    table.style = "grid".into();
    table.first_row = false;
    table.band_row = false;
    table.merge(0, 0, 0, PER_ROW - 1);
    if let Some(row) = table.rows.first_mut() {
        for cell in &mut row.cells {
            // The heading stands above the grid, so only its lower line stays.
            cell.borders = [Some(Line::none()), Some(Line::none()), Some(Line::none()), None];
        }
        if let Some(cell) = row.cells.first_mut() {
            cell.sign_text = Some(Box::new(heading));
        }
    }
    let word = sign_text(width / PER_ROW as f64, SignArrangement::Card, 18.0, Some(Align::Center));
    fill(&mut table, 1, vec![field(word); count]);
    let height = table.height();
    let x = f64_param(p, "x").unwrap_or((page.width - width) / 2.0);
    let y = f64_param(p, "y").unwrap_or(((page.height - height) / 2.0).max(0.0));
    let shape =
        Shape { name: "Rezept-Deckblatt".into(), xfrm: Some(Xfrm::new(x, y, width, height)), kind: ShapeKind::Table(table), ..Default::default() };
    let id = super::insert::add_shape(s, CREATE, shape, true)?;
    super::sign_look::dress_new(s, id, p)?;
    if typing {
        s.select(|_, sel| sel.text = Some(crate::TextSel { shape: id, cell: Some((0, 0)), ..Default::default() }))?;
    }
    Ok(json!({"id": id}))
}

/// The first row with fields.
fn first_row(table: &Table) -> Option<usize> {
    table.rows.iter().position(|row| row.cells.iter().any(Cell::is_card))
}

/// Lay `fields` out from row `first` on; the places after the last stay free. Rows keep their height.
fn fill(table: &mut Table, first: usize, fields: Vec<Cell>) {
    let columns = table.n_cols().max(1);
    let heights: Vec<f64> = table.rows.iter().skip(first).map(|row| row.height).collect();
    table.rows.truncate(first);
    // Free places keep the lines of the grid.
    let borders = fields.first().map(|field| field.borders.clone()).unwrap_or_default();
    let mut fields = fields.into_iter().peekable();
    while fields.peek().is_some() {
        let height = heights.get(table.rows.len() - first).or(heights.last()).copied().unwrap_or(FIELD_HEIGHT);
        let mut cells: Vec<Cell> = fields.by_ref().take(columns).collect();
        cells.resize_with(columns, || Cell { borders: borders.clone(), ..Cell::new("") });
        table.rows.push(Row { height, cells });
    }
}

/// The cover a command names or that is selected.
fn cover<'a>(s: &'a Session, p: &Value, command: &str) -> Result<(ShapeId, &'a Table)> {
    let st = s.doc()?;
    let id = id_param(p, "id", command)?.or(st.selection.shapes.first().copied()).ok_or_else(|| bad(command, "Wähle ein Rezept-Deckblatt aus."))?;
    match st.shape(id).map(|shape| &shape.kind) {
        Some(ShapeKind::Table(table)) if table.is_cover() => Ok((id, table)),
        _ => Err(bad(command, "Wähle ein Rezept-Deckblatt aus.")),
    }
}

/// Change the fields of the cover in their order and lay them out anew. `change` gets the place of
/// the field that `key` names and returns the place to report.
fn rearrange(
    s: &mut Session,
    p: &Value,
    command: &str,
    key: &str,
    change: impl Fn(&mut Vec<Cell>, Option<usize>) -> Result<usize>,
) -> Result<(ShapeId, [usize; 2])> {
    let (id, table) = cover(s, p, command)?;
    let columns = table.n_cols().max(1);
    let first = first_row(table).unwrap_or(0);
    let mut fields = Vec::new();
    let named = super::table::cell_param(p, key, command)?;
    let mut place = None;
    for (r, row) in table.rows.iter().enumerate().skip(first) {
        for (c, cell) in row.cells.iter().enumerate().filter(|(_, cell)| cell.is_card()) {
            if named == Some((r, c)) {
                place = Some(fields.len());
            }
            fields.push(cell.clone());
        }
    }
    if named.is_some() && place.is_none() {
        return Err(bad(command, NO_FIELD));
    }
    let at = change(&mut fields, place)?;
    super::table::with_table(s, &json!({"id": id}), command, move |table| {
        fill(table, first, fields.clone());
        Ok(())
    })?;
    // The caret stood in a place that may hold another field now.
    s.select(|_, sel| {
        sel.text.take_if(|text| text.shape == id);
        sel.cells.take_if(|cells| cells.0 == id);
    })?;
    Ok((id, [first + at / columns, at % columns]))
}

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    let (id, cell) = rearrange(s, p, ADD, "after", |fields, after| {
        if fields.len() >= MAX_FIELDS {
            return Err(bad(ADD, "Ein Deckblatt kann höchstens 100 Felder haben."));
        }
        let at = after.map_or(fields.len(), |after| after + 1);
        let like = at.checked_sub(1).and_then(|before| fields.get(before)).ok_or_else(|| bad(ADD, NO_FIELD))?;
        let sign = like.sign_text.as_deref().map(super::sign_table::blank_like).ok_or_else(|| bad(ADD, NO_FIELD))?;
        let new = Cell { borders: like.borders.clone(), ..field(sign) };
        fields.insert(at, new);
        Ok(at)
    })?;
    Ok(json!({"id": id, "cell": cell}))
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    let (id, _) = rearrange(s, p, REMOVE, "cell", |fields, at| {
        let at = at.ok_or_else(|| bad(REMOVE, NO_FIELD))?;
        if fields.len() == 1 {
            return Err(bad(REMOVE, "Das letzte Feld bleibt stehen. Lösche stattdessen das ganze Deckblatt."));
        }
        fields.remove(at);
        Ok(0)
    })?;
    Ok(json!({"id": id}))
}

fn move_field(s: &mut Session, p: &Value) -> Result<Value> {
    let by = p.get("by").and_then(Value::as_i64).and_then(|by| isize::try_from(by).ok()).ok_or_else(|| bad(MOVE, "missing `by`"))?;
    let (id, cell) = rearrange(s, p, MOVE, "cell", |fields, at| {
        let from = at.ok_or_else(|| bad(MOVE, NO_FIELD))?;
        let to = from.saturating_add_signed(by).min(fields.len() - 1);
        let moved = fields.remove(from);
        fields.insert(to, moved);
        Ok(to)
    })?;
    Ok(json!({"id": id, "cell": cell}))
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let (id, table) = cover(s, p, SET)?;
    let heading = super::bool_or(p, "heading", false);
    let size = match p.get("size") {
        Some(size) => Some(
            size.as_f64()
                .filter(|size| (1.0..=4000.0).contains(size))
                .ok_or_else(|| bad(SET, "Die Schriftgröße muss zwischen 1 und 4000 pt liegen."))?,
        ),
        None => None,
    };
    let mut look = json!({});
    for key in ["pictureScale", "pictureGap", "wordSpacing", "lineSpacing"] {
        if let Some(value) = p.get(key) {
            look[key] = value.clone();
        }
    }
    let mut changed = Vec::new();
    for ((r, c), sign) in table.sign_cells().filter(|((r, c), _)| table.cell(*r, *c).is_some_and(|cell| cell.is_card() != heading)) {
        let mut sign = sign.clone();
        super::sign_text::options(&s.doc()?.doc, &look, &mut sign, SET)?;
        if let Some(size) = size {
            super::sign_text::restyle(&mut sign, |style| style.props.size = Some(size));
        }
        changed.push((r, c, sign));
    }
    super::table::with_table(s, &json!({"id": id}), SET, move |table| {
        for (r, c, sign) in &changed {
            if let Some(slot) = table.cell_mut(*r, *c).and_then(|cell| cell.sign_text.as_mut()) {
                **slot = sign.clone();
            }
        }
        Ok(())
    })
}

fn find_pictures(s: &mut Session, p: &Value) -> Result<Value> {
    let (id, table) = cover(s, p, FIND)?;
    let folder = str_param(p, "library").ok_or_else(|| bad(FIND, "Wähle einen Bilder-Ordner aus."))?;
    if s.doc()?.shape(id).is_some_and(|shape| shape.locked) {
        return Err(bad(FIND, "Das Deckblatt ist gesperrt."));
    }
    let mut open = Vec::new();
    for ((r, c), sign) in table.sign_cells() {
        let Some(picture) = table.cell(r, c).filter(|cell| cell.is_card()).and_then(|cell| cell.picture.as_ref()) else { continue };
        let by_hand = picture.media.is_some() && picture.found_for.is_none();
        if !by_hand && picture.found_for.as_deref() != Some(sign.text.as_str()) {
            open.push(((r, c), sign.text.clone(), picture.clone()));
        }
    }
    let mut missing = Vec::new();
    if open.is_empty() {
        return Ok(json!({"id": id, "missing": missing}));
    }
    let mut finder = super::sign_library::PictureFinder::open(std::path::Path::new(folder))?;
    s.edit(|doc, sel| {
        for ((r, c), text, before) in open {
            let found = finder.find(doc, &text)?;
            if found.is_none() && !text.trim().is_empty() {
                missing.push([r, c]);
            }
            let new = found.map_or_else(CellPicture::default, |found| CellPicture {
                media: Some(found.media),
                aspect: found.aspect,
                found_for: Some(text),
            });
            if new == before {
                continue;
            }
            let shape = crate::shapes_mut(doc, sel).and_then(|shapes| deckcraft_model::find_shape_mut(shapes, id));
            if let Some(ShapeKind::Table(table)) = shape.map(|shape| &mut shape.kind)
                && let Some(cell) = table.cell_mut(r, c)
            {
                cell.picture = Some(new);
            }
        }
        Ok(())
    })?;
    Ok(json!({"id": id, "missing": missing}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd::base64_encode;

    fn png(shade: u8) -> Vec<u8> {
        deckcraft_render::Image { width: 6, height: 4, pixels: [shade, 140, 20, 255].repeat(24) }.to_png()
    }

    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(name: &str, words: &[&str]) -> Self {
            let path = std::env::temp_dir().join(format!("educraft-cover-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            for (i, word) in words.iter().enumerate() {
                std::fs::write(path.join(format!("{word}.png")), png(20 * i as u8)).unwrap();
            }
            Folder(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn table(s: &Session) -> &Table {
        let st = s.doc().unwrap();
        let ShapeKind::Table(table) = &st.shape(st.selection.shapes[0]).unwrap().kind else { panic!("no table") };
        table
    }

    /// The words of the fields, row by row.
    fn words(s: &Session) -> Vec<Vec<String>> {
        table(s).rows[1..].iter().map(|row| row.cells.iter().filter(|cell| cell.is_card()).map(Cell::plain_text).collect()).collect()
    }

    fn type_in(s: &mut Session, cell: [usize; 2], text: &str) {
        s.execute("text.edit", &json!({"cell": cell})).unwrap();
        s.execute("text.selectAll", &json!({})).unwrap();
        s.type_text(text).unwrap();
        s.execute("text.exit", &json!({})).unwrap();
    }

    fn cover_of(texts: &[&str]) -> Session {
        let mut s = Session::with_new();
        s.execute(CREATE, &json!({"fields": texts.len(), "heading": "Zutaten:"})).unwrap();
        for (i, text) in texts.iter().enumerate() {
            type_in(&mut s, [1 + i / PER_ROW, i % PER_ROW], text);
        }
        s
    }

    #[test]
    fn fields_flow_through_the_rows_when_one_comes_goes_or_moves() {
        let mut s = cover_of(&["a", "b", "c", "d"]);
        let new = s.execute(ADD, &json!({"after": [1, 0]})).unwrap();
        assert_eq!(new["cell"], json!([1, 1]));
        assert_eq!(words(&s), [vec!["a", "", "b", "c"], vec!["d"]]);
        let moved = s.execute(MOVE, &json!({"cell": [2, 0], "by": -1})).unwrap();
        assert_eq!(moved["cell"], json!([1, 3]));
        assert_eq!(words(&s), [vec!["a", "", "b", "d"], vec!["c"]]);
        s.execute(REMOVE, &json!({"cell": [1, 1]})).unwrap();
        assert_eq!(words(&s), [["a", "b", "d", "c"]]);
        assert!(s.execute(REMOVE, &json!({"cell": [0, 0]})).is_err(), "the heading is no field");
        assert_eq!(table(&s).cell(0, 0).unwrap().plain_text(), "Zutaten:");
    }

    #[test]
    fn coloured_lines_stay_whole_when_fields_come_and_the_heading_stays_open() {
        let mut s = cover_of(&["a", "b", "c", "d"]);
        s.execute("signtable.lineColor", &json!({"color": "#0000ff"})).unwrap();
        s.execute(ADD, &json!({})).unwrap();
        let table = table(&s);
        let field = &table.cell(1, 0).unwrap().borders;
        assert!(field.iter().all(Option::is_some));
        for c in 0..PER_ROW {
            assert_eq!(&table.cell(2, c).unwrap().borders, field, "column {c}");
        }
        let heading = &table.cell(0, 0).unwrap().borders;
        assert!(heading[..3].iter().all(|line| line == &Some(Line::none())));
        assert_eq!(heading[3], field[2]);
        assert!(s.execute("signtable.lineColor", &json!({"color": "nix"})).is_err());
    }

    #[test]
    fn tab_in_the_last_field_brings_the_next_and_free_places_take_no_text() {
        let mut s = cover_of(&["a", "b", "c", "d"]);
        s.execute("text.edit", &json!({"cell": [1, 3]})).unwrap();
        s.key("Tab", crate::Mods::default()).unwrap();
        s.type_text("e").unwrap();
        assert_eq!(words(&s)[1], ["e"]);
        assert!(s.execute("text.edit", &json!({"cell": [2, 1]})).is_err());
        assert!(s.execute("text.set", &json!({"cell": [2, 1], "text": "x"})).is_err());
        assert!(s.execute("table.insertRowBelow", &json!({"row": 1})).is_err());
    }

    #[test]
    fn pictures_follow_the_word_until_one_is_chosen_or_taken_out_by_hand() {
        let folder = Folder::new("pictures", &["Mehl", "Haselnuss Mus", "Löffel"]);
        let mut s = cover_of(&["170g Haselnuss Mus", "Löffel", "Kochlöffel", "Mehl"]);
        let find = |s: &mut Session| s.execute(FIND, &json!({"library": folder.0})).unwrap()["missing"].clone();
        let picture = |s: &Session, c: usize| table(s).cell(1, c).unwrap().picture.clone().unwrap();
        assert_eq!(find(&mut s), json!([[1, 2]]));
        assert_eq!([0, 1, 2, 3].map(|c| picture(&s, c).media.is_some()), [true, true, false, true]);
        let spoon = picture(&s, 1).media;
        // Another word takes another picture.
        type_in(&mut s, [1, 1], "Mehl");
        find(&mut s);
        assert_ne!(picture(&s, 1).media, spoon);
        s.execute("signtable.picture", &json!({"cell": [1, 2], "name": "eigenes.png", "data": base64_encode(&png(200))})).unwrap();
        s.execute("signtable.picture", &json!({"cell": [1, 3], "none": true})).unwrap();
        let own = picture(&s, 2);
        type_in(&mut s, [1, 2], "Löffel");
        find(&mut s);
        assert_eq!(picture(&s, 2), own);
        assert!(picture(&s, 3).media.is_none());
        let steps = s.doc().unwrap().history.undo.len();
        find(&mut s);
        assert_eq!(s.doc().unwrap().history.undo.len(), steps);
        s.execute("signtable.picture", &json!({"cell": [1, 3], "library": folder.0, "key": "Löffel.png"})).unwrap();
        assert!(picture(&s, 3).media.is_some());
    }

    #[test]
    fn a_field_shows_one_sign_and_the_heading_all_of_them() {
        let signs = Folder::new("signs", &["Küche", "Geräte", "rot", "Paprika"]);
        let mut s = cover_of(&["rote Paprika"]);
        type_in(&mut s, [0, 0], "Küche Geräte");
        s.execute("signtext.refresh", &json!({"library": signs.0})).unwrap();
        let layout = |s: &Session, r: usize| {
            let st = s.doc().unwrap();
            let ctx = deckcraft_model::resolve::Ctx::for_slide(&st.doc, st.current_slide().unwrap()).unwrap();
            let mut all = deckcraft_render::table_sign_layouts(&ctx, table(s));
            let at = all.iter().position(|(cell, ..)| cell.0 == r).unwrap();
            let (_, rect, _, layout) = all.swap_remove(at);
            (rect, layout)
        };
        let (_, heading) = layout(&s, 0);
        assert_eq!(heading.pictures.len(), 2);
        assert!(heading.words.iter().all(|(_, word)| word.x1 < heading.pictures[0].1.x0), "the signs stand behind the text");
        let shown = |s: &Session| table(s).cell(1, 0).unwrap().sign_text.as_ref().unwrap().card_sign().unwrap().pictures[0].sign_id.clone();
        assert_eq!(shown(&s), "Paprika.png");
        let (cell, field) = layout(&s, 1);
        let [(_, sign)] = field.pictures[..] else { panic!("{} signs", field.pictures.len()) };
        let label = field.words[0].1;
        assert!(sign.y1 <= label.y1 && sign.x0 > cell.width() / 2.0 && sign.x1 <= cell.width());
        assert!(field.picture_box.unwrap().x0 < sign.x0);
        // Choosing a sign for the other word shows that one instead.
        s.execute("signtext.replaceSign", &json!({"cell": [1, 0], "start": 0, "end": 4, "library": signs.0, "key": "rot.png"})).unwrap();
        assert_eq!(shown(&s), "rot.png");
    }

    #[test]
    fn a_long_text_makes_room_and_the_saved_and_exported_cover_look_the_same() {
        let signs = Folder::new("export", &["Zutaten", "Mehl"]);
        let mut s = cover_of(&["Mehl", "Salz", "Zucker", "Butter", "sehr viele gemahlene Haselnüsse ohne Schale und ohne Haut"]);
        s.execute("signtext.refresh", &json!({"library": signs.0})).unwrap();
        s.execute(FIND, &json!({"library": signs.0})).unwrap();
        s.execute(SET, &json!({"size": 30})).unwrap();
        let heights = {
            let st = s.doc().unwrap();
            crate::cmd::table_drawn_heights(&st.doc, &st.selection, table(&s))
        };
        assert!(heights[2] > heights[1]);
        let doc = s.doc().unwrap().doc.clone();
        let image = |p: &deckcraft_model::Presentation| {
            deckcraft_render::render_slide(p, 0, &deckcraft_render::RenderOpts { scale: 1.0, ..Default::default() }).pixels
        };
        for format in ["deckcraft", "pptx"] {
            let bytes = crate::cmd::file::save_bytes(&doc, format).unwrap();
            let back = crate::cmd::file::open_presentation(&format!("deckblatt.{format}"), &bytes).unwrap();
            let (a, b) = (image(&doc), image(&back));
            let differing = a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 60)).count();
            assert!(differing * 100 < a.len() / 4, "{format}: {differing} pixels differ");
        }
    }
}
