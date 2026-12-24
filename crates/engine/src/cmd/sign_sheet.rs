//! A worksheet made in one step: a heading, short texts with their signs, and tasks about them.
//!
//! Its parts flow down the page and on to further ones. Everything on it is an ordinary object
//! that is edited like one made by hand.

use std::path::Path;

use deckcraft_geom::{Size, Xfrm};
use deckcraft_model::resolve::Ctx;
use deckcraft_model::style::PictureFill;
use deckcraft_model::text::{Align, RunProps};
use deckcraft_model::{
    ColorRef, Fill, Geom, LayoutType, Line, Presentation, SchemeSlot, Shape, ShapeId, ShapeKind, SignPicture, SignStyle, SignText, defaults,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::insert::new_text_box;
use super::sign_library::{PictureFinder, SignFinder};
use super::{CommandSpec, NO_ID_SPACE, bad, cmd, has_doc, sign_text, str_param};
use crate::{Result, Session, Target};

const CREATE: &str = "signsheet.create";
const MARGIN: f64 = 36.0;
const GAP: f64 = 14.0;
/// Between an instruction and its task.
const NEAR: f64 = 6.0;
const NAME_HEIGHT: f64 = 24.0;
const TITLE_PICTURE: f64 = 90.0;
const PAIR_HEIGHT: std::ops::RangeInclusive<f64> = 40.0..=64.0;
const WRITE_PICTURE: f64 = 72.0;
/// Room to write by hand on the line under a sign.
const WRITE_ROOM: f64 = 36.0;
const WRITE_PER_ROW: usize = 3;
const DOT: f64 = 7.0;
const TICK: f64 = 14.0;
const ANSWER_WIDTH: f64 = 84.0;
const MAX_PARTS: usize = 40;
const PAIRS: std::ops::RangeInclusive<usize> = 2..=6;
const MAX_WORDS: usize = 12;
const MAX_STATEMENTS: usize = 12;

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "signsheet.create",
        "Arbeitsblatt erstellen",
        [],
        None,
        "{title: text, parts: [{kind: text, text} or {kind: match, words: 2-6} or {kind: write, words: 1-12} or {kind: check, statements: 1-12}; a task also takes instruction?], library: local sign folder, alphabet?: pms|fingeralphabet, picture?: word for a picture beside the title, pictureLibrary?: local folder of pictures, fontSize?: 12-40 pt (default 18), pictureScale?: 0.25-4 (default 1.6)} — new pages at the end, A4 portrait in an empty presentation → {slides: [index], texts: [{slide, id, text}], noSign: [word], severalSigns: [word], pictureFound?}",
        has_doc,
        create
    )]
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Part {
    /// Sentences to read.
    Text { text: String },
    /// Signs on the left, their words in another order on the right, to be joined by a line.
    Match { words: Vec<String>, instruction: Option<String> },
    /// Signs with a line under each to write the word on.
    Write { words: Vec<String>, instruction: Option<String> },
    /// Sentences to tick as right or wrong.
    Check { statements: Vec<String>, instruction: Option<String> },
}

/// Shapes that stay together on a page, measured from their own top.
struct Block {
    shapes: Vec<Shape>,
    height: f64,
    /// The room to the block before it.
    gap: f64,
    /// Stays on the page of the block after it.
    leads: bool,
}

struct Sheet<'a> {
    doc: &'a mut Presentation,
    signs: SignFinder,
    /// The empty page everything is measured on.
    page: deckcraft_model::Slide,
    options: Value,
    font_size: f64,
    width: f64,
    no_sign: Vec<String>,
    several_signs: Vec<String>,
    blocks: Vec<Block>,
}

fn note(list: &mut Vec<String>, word: &str) {
    if !list.iter().any(|known| known.eq_ignore_ascii_case(word)) {
        list.push(word.to_owned());
    }
}

fn ink() -> ColorRef {
    ColorRef::scheme(SchemeSlot::Tx1)
}

fn outlined(name: &str, preset: &str, at: Xfrm) -> Shape {
    Shape { name: name.into(), xfrm: Some(at), geom: Geom::preset(preset), line: Some(Line::solid(ink(), 1.0)), ..Default::default() }
}

fn picture(name: &str, word: &str, sign: &SignPicture, room: Xfrm) -> Shape {
    let h = room.h.min(room.w / sign.aspect);
    let w = h * sign.aspect;
    Shape {
        name: name.into(),
        descr: word.into(),
        xfrm: Some(Xfrm::new(room.x + (room.w - w) / 2.0, room.y + (room.h - h) / 2.0, w, h)),
        kind: ShapeKind::Picture { fill: PictureFill { media: sign.media, ..Default::default() } },
        geom: Geom::preset("rect"),
        ..Default::default()
    }
}

fn label(text: &str, at: Xfrm, size: f64, align: Align) -> Shape {
    let mut shape = new_text_box(at, text);
    shape.name = "Text".into();
    shape.fill = Some(Fill::None);
    if let Some(body) = &mut shape.text {
        body.body.autofit = None;
        body.body.anchor = Some(deckcraft_model::text::Anchor::Middle);
        for para in &mut body.paragraphs {
            para.props.align = Some(align);
            for run in &mut para.runs {
                run.props.size = Some(size);
            }
        }
    }
    shape
}

/// Another order of `n` things in which none keeps its place.
fn shuffled(n: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..n).map(|i| (i + n / 2) % n).collect();
    if n >= 4 {
        order.swap(0, 1);
    }
    order
}

impl Sheet<'_> {
    /// Sign text of `size`, `width` wide, with the height it takes.
    fn sign_text(&mut self, text: &str, width: f64, size: f64, bold: bool, framed: bool) -> Result<(Shape, f64)> {
        if text.trim().is_empty() {
            return Err(bad(CREATE, "Ein Text des Arbeitsblatts ist leer."));
        }
        let props = RunProps { size: Some(size), bold: bold.then_some(true), ..Default::default() };
        let mut sign = SignText { framed, styles: vec![SignStyle { start: 0, end: 0, props, align: None }], ..SignText::empty(width) };
        let mut options = self.options.clone();
        if let Some(options) = options.as_object_mut() {
            options.insert("text".into(), json!(text));
        }
        sign_text::options(self.doc, &options, &mut sign, CREATE)?;
        for open in self.signs.attach(self.doc, &mut sign)? {
            let Some(word) = open.get("word").and_then(Value::as_str) else { continue };
            let several = open.get("ambiguous").and_then(Value::as_bool) == Some(true);
            note(if several { &mut self.several_signs } else { &mut self.no_sign }, word);
        }
        let ctx = Ctx::for_slide(self.doc, &self.page).ok_or_else(|| bad(CREATE, "Kein Folienlayout vorhanden."))?;
        let mut shape = Shape { name: "Gebärdentext".into(), fill: Some(Fill::None), ..Default::default() };
        sign_text::place(&ctx, &mut shape, sign, true);
        let height = shape.xfrm.map_or(0.0, |x| x.h);
        Ok((shape, height))
    }

    /// The signs of `words`, which a task can't do without.
    fn task_signs(&mut self, words: &[String]) -> Result<Vec<SignPicture>> {
        let mut found = Vec::new();
        let mut missing = Vec::new();
        for word in words {
            let mut sign = SignText { text: word.trim().to_owned(), ..SignText::empty(self.width) };
            self.signs.attach(self.doc, &mut sign)?;
            match sign.card_sign().and_then(|a| Some((a.ambiguous, a.pictures.first()?.clone()))) {
                Some((ambiguous, picture)) => {
                    if ambiguous {
                        note(&mut self.several_signs, word.trim());
                    }
                    found.push(picture);
                }
                None => missing.push(word.trim()),
            }
        }
        if !missing.is_empty() {
            return Err(bad(
                CREATE,
                format!("Für diese Wörter einer Aufgabe gibt es keine Gebärde: {}. Nimm dort andere Wörter.", missing.join(", ")),
            ));
        }
        Ok(found)
    }

    fn block(&mut self, shapes: Vec<Shape>, height: f64, gap: f64) {
        self.blocks.push(Block { shapes, height, gap, leads: false });
    }

    fn heading(&mut self, title: &str, picture_of: Option<(&str, SignPicture)>) -> Result<()> {
        let line = Xfrm::new(48.0, NAME_HEIGHT - 4.0, self.width * 0.55 - 48.0, 0.0);
        let date = self.width * 0.6;
        let small = |text: &str, x: f64| label(text, Xfrm::new(x, 0.0, 60.0, NAME_HEIGHT), 12.0, Align::Left);
        let shapes = vec![
            small("Name:", -7.0),
            outlined("Linie", "line", line),
            small("Datum:", date),
            outlined("Linie", "line", Xfrm::new(date + 55.0, line.y, self.width - date - 55.0, 0.0)),
        ];
        self.block(shapes, NAME_HEIGHT, 0.0);
        let room = if picture_of.is_some() { TITLE_PICTURE * 1.4 } else { 0.0 };
        let (shape, mut height) = self.sign_text(title, self.width - room, (self.font_size * 1.4).min(48.0), true, false)?;
        let mut shapes = vec![shape];
        if let Some((word, found)) = picture_of {
            height = height.max(TITLE_PICTURE);
            shapes.push(picture("Bild", word, &found, Xfrm::new(self.width - room + GAP, 0.0, room - GAP, TITLE_PICTURE)));
        }
        self.block(shapes, height, GAP);
        Ok(())
    }

    fn instruction(&mut self, given: Option<&String>, default: &str) -> Result<f64> {
        let before = (self.no_sign.len(), self.several_signs.len());
        let (shape, height) = self.sign_text(given.map_or(default, String::as_str), self.width, self.font_size, true, false)?;
        if given.is_none() {
            // Our own words are the same on every sheet; only those of the topic are to be checked.
            self.no_sign.truncate(before.0);
            self.several_signs.truncate(before.1);
        }
        self.blocks.push(Block { shapes: vec![shape], height, gap: GAP, leads: true });
        Ok(height)
    }

    fn part(&mut self, part: &Part, page_height: f64) -> Result<()> {
        match part {
            Part::Text { text } => {
                let (shape, height) = self.sign_text(text, self.width, self.font_size, false, true)?;
                self.block(vec![shape], height, GAP);
            }
            Part::Match { words, instruction } => {
                check_count("match", words.len(), PAIRS)?;
                let signs = self.task_signs(words)?;
                let used = self.instruction(instruction.as_ref(), "Verbinde die Gebärde mit dem Wort.")?;
                let height = ((page_height - used - NEAR) / words.len() as f64).clamp(*PAIR_HEIGHT.start(), *PAIR_HEIGHT.end());
                self.pairs(words, &signs, height);
            }
            Part::Write { words, instruction } => {
                check_count("write", words.len(), 1..=MAX_WORDS)?;
                let signs = self.task_signs(words)?;
                self.instruction(instruction.as_ref(), "Schreibe das Wort.")?;
                let field = self.width / WRITE_PER_ROW as f64;
                let named: Vec<_> = words.iter().zip(&signs).collect();
                for (r, row) in named.chunks(WRITE_PER_ROW).enumerate() {
                    let mut shapes = Vec::new();
                    for (i, (word, sign)) in row.iter().enumerate() {
                        let x = i as f64 * field;
                        shapes.push(picture("Gebärde", word, sign, Xfrm::new(x + 8.0, 0.0, field - 16.0, WRITE_PICTURE)));
                        shapes.push(outlined("Linie", "line", Xfrm::new(x + 8.0, WRITE_PICTURE + WRITE_ROOM, field - 16.0, 0.0)));
                    }
                    self.block(shapes, WRITE_PICTURE + WRITE_ROOM, if r == 0 { NEAR } else { GAP });
                }
            }
            Part::Check { statements, instruction } => {
                check_count("check", statements.len(), 1..=MAX_STATEMENTS)?;
                self.instruction(instruction.as_ref(), "Richtig oder falsch?")?;
                for statement in statements {
                    let left = self.width - 2.0 * ANSWER_WIDTH;
                    let (shape, height) = self.sign_text(statement, left, self.font_size, false, false)?;
                    let mut shapes = vec![shape];
                    for (i, answer) in ["richtig", "falsch"].into_iter().enumerate() {
                        let x = left + i as f64 * ANSWER_WIDTH;
                        shapes.push(outlined("Kästchen", "rect", Xfrm::new(x, (height - TICK) / 2.0, TICK, TICK)));
                        let at = Xfrm::new(x + TICK, (height - NAME_HEIGHT) / 2.0, ANSWER_WIDTH - TICK, NAME_HEIGHT);
                        shapes.push(label(answer, at, 14.0, Align::Left));
                    }
                    self.block(shapes, height, NEAR);
                }
            }
        }
        Ok(())
    }

    fn pairs(&mut self, words: &[String], signs: &[SignPicture], height: f64) {
        let (picture_width, word_at) = (110.0, self.width * 0.6);
        let mut shapes = Vec::new();
        let dot = |x: f64, middle: f64| Shape {
            fill: Some(Fill::solid(ink())),
            ..outlined("Punkt", "ellipse", Xfrm::new(x, middle - DOT / 2.0, DOT, DOT))
        };
        for (i, (word, sign)) in words.iter().zip(signs).enumerate() {
            let top = i as f64 * height;
            shapes.push(picture("Gebärde", word, sign, Xfrm::new(0.0, top + 3.0, picture_width, height - 6.0)));
            shapes.push(dot(picture_width + 10.0, top + height / 2.0));
        }
        for (i, word) in shuffled(words.len()).into_iter().filter_map(|from| words.get(from)).enumerate() {
            let middle = (i as f64 + 0.5) * height;
            shapes.push(dot(word_at, middle));
            let at = Xfrm::new(word_at + DOT + 4.0, middle - 18.0, self.width - word_at - DOT - 4.0, 36.0);
            shapes.push(label(word.trim(), at, self.font_size, Align::Left));
        }
        self.block(shapes, height * words.len() as f64, NEAR);
    }
}

fn check_count(kind: &str, count: usize, allowed: std::ops::RangeInclusive<usize>) -> Result<()> {
    if allowed.contains(&count) {
        return Ok(());
    }
    Err(bad(CREATE, format!("`{kind}` takes {} to {} entries, not {count}", allowed.start(), allowed.end())))
}

/// Which blocks share a page `height` high, and how far down each stands. A block that leads goes
/// on with the one after it.
fn paginate(blocks: &[Block], height: f64) -> Vec<(usize, f64)> {
    let (mut page, mut y) = (0, 0.0);
    let mut out = Vec::with_capacity(blocks.len());
    for (i, block) in blocks.iter().enumerate() {
        let next = blocks.get(i + 1).filter(|_| block.leads).map_or(0.0, |next| next.gap + next.height);
        let gap = if y == 0.0 { 0.0 } else { block.gap };
        if y > 0.0 && y + gap + block.height + next > height {
            page += 1;
            y = 0.0;
        } else {
            y += gap;
        }
        out.push((page, y));
        y += block.height;
    }
    out
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    let title = str_param(p, "title").ok_or_else(|| bad(CREATE, "missing `title`"))?;
    let parts: Vec<Part> = serde_json::from_value(p.get("parts").cloned().unwrap_or_default()).map_err(|e| bad(CREATE, format!("`parts`: {e}")))?;
    if parts.is_empty() || parts.len() > MAX_PARTS {
        return Err(bad(CREATE, format!("`parts` takes 1 to {MAX_PARTS} entries")));
    }
    let font_size = p.get("fontSize").map_or(Some(18.0), Value::as_f64).filter(|v| (12.0..=40.0).contains(v));
    let font_size = font_size.ok_or_else(|| bad(CREATE, "`fontSize` must be 12 to 40"))?;
    let folder = str_param(p, "library").filter(|path| !path.trim().is_empty());
    let folder = folder.ok_or_else(|| bad(CREATE, "Wähle in den Einstellungen unter „Verzeichnisse“ einen Gebärdenordner aus."))?;
    let signs = SignFinder::open(Path::new(folder), sign_text::alphabet(p, CREATE)?)?;
    let pictures = str_param(p, "pictureLibrary").map(|folder| PictureFinder::open(Path::new(folder))).transpose()?;
    if s.doc()?.doc.slides.is_empty() {
        s.execute("design.slideSize", &json!({"preset": "a4", "orientation": "portrait"}))?;
    }
    s.edit(|doc, sel| {
        let Size { width, height } = doc.slide_size;
        let (width, height) = (width - 2.0 * MARGIN, height - 2.0 * MARGIN);
        if width < 300.0 || height < 300.0 {
            return Err(bad(CREATE, "Die Folie ist für ein Arbeitsblatt zu klein."));
        }
        let layout = defaults::layout_of_kind(doc, LayoutType::Blank).ok_or_else(|| bad(CREATE, "Das Layout „Leer“ fehlt."))?;
        let no_id = || bad(CREATE, NO_ID_SPACE);
        let page = defaults::new_slide(doc, layout).ok_or_else(no_id)?;
        let wanted = str_param(p, "picture").map(str::trim).filter(|word| !word.is_empty());
        let shown = match (wanted, pictures) {
            (Some(word), Some(mut pictures)) => pictures.find(doc, word)?.map(|found| (word, found)),
            _ => None,
        };
        let picture_found = wanted.map(|_| shown.is_some());
        let options = json!({"pictureScale": p.get("pictureScale").cloned().unwrap_or(json!(1.6))});
        let (no_sign, several_signs, blocks) = (Vec::new(), Vec::new(), Vec::new());
        let mut sheet = Sheet { doc, signs, page, options, font_size, width, no_sign, several_signs, blocks };
        sheet.heading(title, shown)?;
        for part in &parts {
            sheet.part(part, height)?;
        }
        let Sheet { doc, no_sign, several_signs, blocks, page, .. } = sheet;
        if blocks.iter().any(|block| block.height > height) {
            return Err(bad(CREATE, "Ein Text ist zu lang für eine Seite. Teile ihn auf."));
        }

        let first = doc.slides.len();
        let places = paginate(&blocks, height);
        let mut slides = vec![page];
        for _ in 0..places.last().map_or(0, |(page, _)| *page) {
            slides.push(defaults::new_slide(doc, layout).ok_or_else(no_id)?);
        }
        let mut texts = Vec::new();
        for (block, (at, y)) in blocks.into_iter().zip(places) {
            let Some(slide) = slides.get_mut(at) else { continue };
            for mut shape in block.shapes {
                shape.id = ShapeId(doc.alloc_id().ok_or_else(no_id)?);
                if let Some(x) = &mut shape.xfrm {
                    x.x += MARGIN;
                    x.y += MARGIN + y;
                }
                if let Some(sign) = &shape.sign_text {
                    texts.push(json!({"slide": first + at, "id": shape.id, "text": sign.text}));
                }
                slide.shapes.push(shape);
            }
        }
        sel.slide = first;
        sel.slides = slides.first().map(|slide| slide.id).into_iter().collect();
        sel.shapes.clear();
        sel.text = None;
        sel.target = Target::Slides;
        let indexes: Vec<usize> = (first..first + slides.len()).collect();
        if let Some(section) = doc.sections.last_mut() {
            section.slides.extend(slides.iter().map(|slide| slide.id));
        }
        doc.slides.extend(slides.into_iter().map(std::sync::Arc::new));
        let mut out = json!({"slides": indexes, "texts": texts, "noSign": no_sign, "severalSigns": several_signs});
        if let (Some(found), Some(out)) = (picture_found, out.as_object_mut()) {
            out.insert("pictureFound".into(), json!(found));
        }
        Ok(out)
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    /// A folder of sign pictures that differ in colour, gone when dropped.
    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(tag: &str, names: &[&str]) -> Self {
            let dir = std::env::temp_dir().join(format!("dc-sign-{tag}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            for (i, name) in names.iter().enumerate() {
                let png = deckcraft_render::Image { width: 20, height: 24, pixels: [i as u8 * 40, 90, 90, 255].repeat(20 * 24) }.to_png();
                std::fs::write(dir.join(format!("{name}.png")), png).unwrap();
            }
            Self(dir)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn blank() -> Session {
        let mut s = Session::with_new();
        s.execute("file.new", &json!({"blank": true})).unwrap();
        s
    }

    #[test]
    fn a_sheet_fills_a4_pages_without_overlap_and_lists_the_words_to_check() {
        let folder = Folder::new("sheet", &["Apfel", "Kuchen", "waschen", "Mehl"]);
        let mut s = blank();
        let words = ["Apfel", "Kuchen", "Mehl", "waschen"];
        let parts = json!([
            {"kind": "text", "text": "Wir waschen den Apfel."},
            {"kind": "match", "words": words},
            {"kind": "write", "words": words},
            {"kind": "check", "statements": ["Der Apfel ist blau.", "Mehl ist im Kuchen."]},
        ]);
        let made = s.execute(CREATE, &json!({"title": "Der Apfel", "library": folder.0, "parts": parts})).unwrap();
        let doc = s.doc().unwrap().doc.clone();
        assert!(doc.slide_size.height > doc.slide_size.width);
        assert_eq!(made["slides"].as_array().unwrap().len(), doc.slides.len());
        assert!(doc.slides.len() > 1, "the parts need more than a page");
        let missing = made["noSign"].as_array().unwrap();
        assert!(missing.contains(&json!("blau")) && !missing.contains(&json!("Apfel")), "{missing:?}");
        for slide in &doc.slides {
            assert!(!slide.shapes.is_empty());
            let signs: Vec<Xfrm> = slide.shapes.iter().filter(|shape| shape.sign_text.is_some()).filter_map(|shape| shape.xfrm).collect();
            assert!(signs.windows(2).all(|pair| pair[0].y + pair[0].h <= pair[1].y + 0.01), "{signs:?}");
            for x in slide.shapes.iter().filter_map(|shape| shape.xfrm) {
                assert!(x.x >= 0.0 && x.y >= 0.0 && x.x + x.w <= doc.slide_size.width && x.y + x.h <= doc.slide_size.height, "{x:?}");
            }
        }
        s.execute("edit.undo", &json!({})).unwrap();
        assert!(s.doc().unwrap().doc.slides.is_empty(), "one step to undo");
    }

    #[test]
    fn a_task_with_a_word_without_a_sign_makes_nothing_and_names_the_word() {
        let folder = Folder::new("sheet-missing", &["Apfel"]);
        let mut s = blank();
        let parts = json!([{"kind": "match", "words": ["Apfel", "Rakete"]}]);
        let error = s.execute(CREATE, &json!({"title": "Der Apfel", "library": folder.0, "parts": parts})).unwrap_err().to_string();
        assert!(error.contains("Rakete") && !error.contains("Apfel,"), "{error}");
        assert!(s.doc().unwrap().doc.slides.is_empty());
        let unknown = json!([{"kind": "match", "wörter": ["Apfel", "Apfel"]}]);
        assert!(s.execute(CREATE, &json!({"title": "Der Apfel", "library": folder.0, "parts": unknown})).is_err());
    }

    #[test]
    fn no_word_stands_beside_its_own_sign() {
        for n in PAIRS {
            let order = shuffled(n);
            assert!(order.iter().enumerate().all(|(i, from)| i != *from), "{order:?}");
            assert!((0..n).all(|i| order.contains(&i)), "{order:?}");
        }
    }

    #[test]
    fn an_instruction_moves_to_the_next_page_with_its_task() {
        let block = |height: f64, leads: bool| Block { shapes: Vec::new(), height, gap: 10.0, leads };
        let places = paginate(&[block(50.0, false), block(20.0, true), block(60.0, false)], 100.0);
        assert_eq!(places.iter().map(|(page, _)| *page).collect::<Vec<_>>(), [0, 1, 1]);
    }
}
