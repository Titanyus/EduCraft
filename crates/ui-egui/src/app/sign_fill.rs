//! Looks for missing sign and recipe pictures again when new ones may have come into the folders.

use egui::Id;
use serde_json::json;

use crate::SlideApp;

/// What a lookup depends on: the presentation, both folders and the alphabet.
#[derive(Clone, PartialEq)]
struct Looked {
    document: u64,
    signs: Option<String>,
    pictures: Option<String>,
    alphabet: String,
}

impl SlideApp {
    /// Fill the gaps on all slides when the window gets the focus back (a picture was copied into
    /// a folder meanwhile), another presentation comes up or a folder is chosen.
    pub(super) fn fill_missing_signs(&mut self, ctx: &egui::Context) {
        let memory = Id::unique("educraft.signs-looked-up");
        let returned = ctx.input(|input| input.events.iter().any(|event| matches!(event, egui::Event::WindowFocused(true))));
        if returned {
            ctx.data_mut(|data| data.remove::<Looked>(memory));
        }
        let Some(st) = self.session.active() else { return };
        // The click that brings the window back may start a drag, which must not lose its object.
        if st.interaction.is_some() || self.show.is_some() || ctx.input(|input| input.pointer.any_down()) {
            return;
        }
        let looked = Looked {
            document: st.uid,
            signs: self.ui.sign_library.clone(),
            pictures: self.ui.picture_library.clone(),
            alphabet: self.ui.sign_alphabet.clone(),
        };
        if ctx.data(|data| data.get_temp::<Looked>(memory)).as_ref() == Some(&looked) {
            return;
        }
        // A folder on a drive that is not plugged in is no reason to complain at every return.
        let there = |folder: &Option<String>| folder.as_ref().is_some_and(|folder| std::path::Path::new(folder).is_dir());
        let mut params =
            Some(json!({})).filter(|_| there(&looked.signs)).and_then(|params| self.with_sign_library(params)).unwrap_or_else(|| json!({}));
        if there(&looked.pictures) {
            params["pictureLibrary"] = json!(looked.pictures);
        }
        ctx.data_mut(|data| data.insert_temp(memory, looked));
        if params.get("library").is_none() && params.get("pictureLibrary").is_none() {
            return;
        }
        let added = self.run("signtext.fillMissing", params).ok().and_then(|answer| answer["added"].as_u64()).unwrap_or(0);
        if added > 0 {
            self.set_status(format!("{}: {added}", crate::i18n::t_flat("Fehlende Bilder ergänzt")));
        }
    }
}
