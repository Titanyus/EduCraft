//! Fills the gaps in finished slides once their pictures have come into the folders.

use std::path::Path;

use deckcraft_model::{CellPicture, Presentation, Shape, ShapeId, ShapeKind, SignArrangement, SignText};
use serde_json::{Value, json};

use super::sign_library::{PictureFinder, SignFinder};
use super::sign_text::{SignAt, alphabet, store};
use super::{CommandSpec, has_doc, str_param};
use crate::{Result, Selection, Session, Target};

const FILL: &str = "signtext.fillMissing";

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        // The pictures belong to texts typed earlier, like signtext.refresh.
        CommandSpec {
            id: "signtext.fillMissing",
            label: "Fehlende Bilder ergänzen",
            menu: &[],
            shortcut: None,
            params: "{library?: local sign folder, alphabet?, pictureLibrary?: local folder of pictures for recipe covers} — on all slides, give a picture to the words and cover fields that have none; pictures already there stay; not an undo step → {added}",
            enabled: has_doc,
            run: fill_missing,
            journal: false,
            undoable: false,
        },
    ]
}

/// Whether a word of `sign` still lacks its picture. A card shows one sign for all its words.
fn has_gap(sign: &SignText) -> bool {
    use unicode_segmentation::UnicodeSegmentation;
    if sign.arrangement == SignArrangement::Card && !sign.annotations.is_empty() {
        return false;
    }
    sign.text
        .unicode_word_indices()
        .any(|(start, word)| word.contains(char::is_alphabetic) && !sign.annotations.iter().any(|a| a.start < start + word.len() && a.end > start))
}

/// The gaps of one slide.
#[derive(Default)]
struct Gaps {
    signs: Vec<(SignAt, SignText)>,
    /// Cover fields without a picture, by their word.
    pictures: Vec<(ShapeId, (usize, usize), String)>,
}

impl Gaps {
    fn of(shapes: &[Shape]) -> Self {
        let mut gaps = Self::default();
        deckcraft_model::walk(shapes, &mut |shape, _| {
            if shape.locked {
                return;
            }
            if let Some(sign) = shape.sign_text.as_ref().filter(|sign| has_gap(sign)) {
                gaps.signs.push((SignAt { shape: shape.id, cell: None }, sign.clone()));
            }
            let ShapeKind::Table(table) = &shape.kind else { return };
            for ((r, c), sign) in table.sign_cells() {
                if has_gap(sign) {
                    gaps.signs.push((SignAt { shape: shape.id, cell: Some((r, c)) }, sign.clone()));
                }
                let Some(cell) = table.cell(r, c).filter(|cell| table.is_cover() && cell.is_card()) else { continue };
                // A picture taken out by hand stays out: it is settled for this word.
                let open = |picture: &CellPicture| picture.media.is_none() && picture.found_for.as_ref() != Some(&sign.text);
                if cell.picture.as_ref().is_some_and(open) && !sign.text.trim().is_empty() {
                    gaps.pictures.push((shape.id, (r, c), sign.text.clone()));
                }
            }
        });
        gaps
    }

    /// Put what the folders have into `doc`; the number of pictures added.
    fn fill(self, doc: &mut Presentation, at: &Selection, signs: Option<&SignFinder>, pictures: Option<&mut PictureFinder>) -> Result<usize> {
        let mut added = 0;
        if let Some(finder) = signs {
            for (place, mut sign) in self.signs {
                let before = sign.annotations.len();
                finder.attach(doc, &mut sign)?;
                let new = sign.annotations.len() - before;
                if new > 0 {
                    store(doc, at, place, sign)?;
                    added += new;
                }
            }
        }
        if let Some(finder) = pictures {
            for (id, (r, c), text) in self.pictures {
                let Some(found) = finder.find(doc, &text)? else { continue };
                let shape = crate::shapes_mut(doc, at).and_then(|shapes| deckcraft_model::find_shape_mut(shapes, id));
                if let Some(ShapeKind::Table(table)) = shape.map(|shape| &mut shape.kind)
                    && let Some(cell) = table.cell_mut(r, c)
                {
                    cell.picture = Some(CellPicture { media: Some(found.media), aspect: found.aspect, found_for: Some(text) });
                    added += 1;
                }
            }
        }
        Ok(added)
    }
}

fn fill_missing(s: &mut Session, p: &Value) -> Result<Value> {
    let alphabet = alphabet(p, FILL)?;
    let gaps: Vec<_> = s.doc()?.doc.slides.iter().map(|slide| Gaps::of(&slide.shapes)).enumerate().collect();
    // The folders are read only when something is missing.
    let signs = str_param(p, "library").filter(|_| gaps.iter().any(|(_, gaps)| !gaps.signs.is_empty()));
    let signs = signs.map(|folder| SignFinder::open(Path::new(folder), alphabet)).transpose()?;
    let pictures = str_param(p, "pictureLibrary").filter(|_| gaps.iter().any(|(_, gaps)| !gaps.pictures.is_empty()));
    let mut pictures = pictures.map(|folder| PictureFinder::open(Path::new(folder))).transpose()?;
    let mut added = 0;
    for (slide, gaps) in gaps {
        let at = Selection { slide, target: Target::Slides, ..Default::default() };
        let mut doc = (*s.doc()?.doc).clone();
        let new = gaps.fill(&mut doc, &at, signs.as_ref(), pictures.as_mut())?;
        // Without a find the presentation stays the very same, so it does not count as changed.
        if new > 0 {
            s.edit_with_reroute_selection(Some(&at), |current, _| {
                *current = doc;
                Ok(())
            })?;
            added += new;
        }
    }
    Ok(json!({"added": added}))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("educraft-fill-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn add(&self, word: &str, shade: u8) {
            let png = deckcraft_render::Image { width: 6, height: 4, pixels: [shade, 140, 20, 255].repeat(24) }.to_png();
            std::fs::write(self.0.join(format!("{word}.png")), png).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn new_pictures_fill_only_the_gaps_on_every_slide() {
        let folder = Folder::new();
        folder.add("Apfel", 10);
        let mut s = Session::with_new();
        let params = json!({"library": folder.0, "pictureLibrary": folder.0});
        s.execute("signtext.create", &json!({"text": "Apfel Brot Salz"})).unwrap();
        s.execute("signtext.refresh", &params).unwrap();
        s.execute("signtext.hideSign", &json!({"start": 11, "end": 15})).unwrap();
        s.execute("slide.new", &json!({})).unwrap();
        let cover = s.execute("signcover.create", &json!({})).unwrap()["id"].clone();
        for (c, word) in ["Brot", "Salz"].iter().enumerate() {
            s.execute("signtext.set", &json!({"id": cover, "cell": [1, c], "text": word})).unwrap();
        }
        s.execute("signtable.picture", &json!({"id": cover, "cell": [1, 1], "none": true})).unwrap();
        s.execute("slide.new", &json!({})).unwrap();

        // Nothing new in the folder: the presentation is not even touched.
        let before = s.active().unwrap().doc.clone();
        assert_eq!(s.execute(FILL, &params).unwrap()["added"], 0);
        assert!(std::sync::Arc::ptr_eq(&before, &s.active().unwrap().doc));

        folder.add("Brot", 90);
        folder.add("Salz", 170);
        folder.add("Apfel", 200);
        let old_apple = before.slides[0].shapes.iter().find_map(|shape| shape.sign_text.clone()).unwrap().annotations[0].clone();
        let undo = s.active().unwrap().history.undo.len();
        assert_ne!(s.execute(FILL, &params).unwrap()["added"], 0);
        let st = s.active().unwrap();
        assert_eq!(st.history.undo.len(), undo);
        let sign = st.doc.slides[0].shapes.iter().find_map(|shape| shape.sign_text.as_ref()).unwrap();
        assert_eq!(sign.annotations[0], old_apple, "a picture already there stays");
        assert_eq!(sign.annotations[1].pictures[0].sign_id, "Brot.png");
        assert!(sign.annotations[2].hidden && sign.annotations[2].pictures.is_empty(), "a hidden word stays without");
        let table = st.doc.slides[1].shapes.iter().find_map(|shape| if let ShapeKind::Table(t) = &shape.kind { Some(t) } else { None }).unwrap();
        for c in 0..2 {
            assert_eq!(table.cell(1, c).unwrap().sign_text.as_ref().unwrap().annotations.len(), 1);
        }
        let picture = |c| table.cell(1, c).unwrap().picture.as_ref().unwrap().media;
        assert!(picture(0).is_some());
        assert!(picture(1).is_none(), "a picture taken out by hand stays out");
    }
}
