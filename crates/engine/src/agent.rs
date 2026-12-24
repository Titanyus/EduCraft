//! What AI programs get on top of the plain commands: the folders chosen in the settings, an error
//! for a misspelt parameter, and no photos.
//!
//! The open window (`deckcraft-ui-egui`, for requests of the agents link) and the headless MCP
//! session both send an agent's commands through [`execute`], so the two behave alike.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use deckcraft_model::Presentation;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::file_access::AutomationRoots;

/// What stands in a reply where the bytes of a picture or a file would be.
const WITHHELD: &str = "(picture data is not given to AI programs)";
/// What an agent that asks for a screenshot is told.
pub const NO_SCREENSHOT: &str = "screenshots are not given to AI programs, because photos could be seen in them; \
use render_slide, which shows a grey field where a picture stands";
/// The longest side of a placeholder, in pixels.
const PLACEHOLDER_SIDE: f64 = 64.0;

/// The folders chosen in Preferences, under the names they are saved by.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MaterialFolders {
    pub sign_library: Option<String>,
    pub sign_alphabet: String,
    pub picture_library: Option<String>,
    pub icon_library_folder: Option<String>,
}

impl MaterialFolders {
    /// The folders that exist now, for an agent to read from.
    pub fn existing(&self) -> Vec<PathBuf> {
        [&self.sign_library, &self.picture_library, &self.icon_library_folder]
            .into_iter()
            .flatten()
            .map(PathBuf::from)
            .filter(|folder| folder.is_absolute() && folder.is_dir())
            .collect()
    }

    /// The roots of an agent that saves in `write` and reads from `read`, from what it saved and
    /// from these folders.
    pub fn roots(&self, read: Vec<PathBuf>, write: Vec<PathBuf>) -> Result<Arc<AutomationRoots>, String> {
        let mut readable = read;
        readable.extend(write.iter().cloned());
        readable.extend(self.existing());
        readable.sort();
        readable.dedup();
        Ok(AutomationRoots::new(&readable, &write)?.unwrap_or_else(AutomationRoots::none))
    }

    /// The answer about `roots` and these folders for the `agent_folders` tool.
    pub fn answer(&self, read: Option<&Path>, write: Option<&Path>) -> Value {
        json!({
            "read_folder": read.map(Path::to_string_lossy),
            "write_folder": write.map(Path::to_string_lossy),
            "signLibrary": self.sign_library,
            "pictureLibrary": self.picture_library,
            "iconLibraryFolder": self.icon_library_folder,
        })
    }
}

/// Run `command` for an agent with `run`: a sign command gets the chosen folders where `params`
/// leaves them out and refuses a parameter it doesn't know, and the reply carries no picture.
pub fn execute(
    command: &str,
    params: Value,
    folders: &MaterialFolders,
    run: impl FnOnce(&str, Value) -> Result<Value, String>,
) -> Result<Value, String> {
    let mut reply = run(command, prepared(command, params, folders)?)?;
    withhold_pictures(&mut reply);
    Ok(reply)
}

fn prepared(command: &str, mut params: Value, folders: &MaterialFolders) -> Result<Value, String> {
    let Some(spec) = crate::find_command(command).filter(|spec| spec.id.starts_with("sign") || spec.id.starts_with("icons.")) else {
        return Ok(params);
    };
    if params.is_null() {
        params = json!({});
    }
    let known = crate::cmd::param_keys(spec.params)?;
    let Some(given) = params.as_object_mut() else { return Err(format!("`{command}` takes an object of parameters")) };
    if let Some(unknown) = given.keys().find(|key| !known.contains(&key.as_str())) {
        return Err(format!("`{command}` has no parameter `{unknown}`; it takes: {}", known.join(", ")));
    }
    let library = match command {
        "signcover.findPictures" => folders.picture_library.as_ref(),
        "signtable.picture" => folders.picture_library.as_ref().filter(|_| given.contains_key("key")),
        _ => folders.sign_library.as_ref().filter(|_| looks_up_signs(command, given)),
    };
    let mut add = |key: &str, value: Option<&String>| {
        if let Some(value) = value.filter(|value| !value.is_empty() && known.contains(&key) && !given.contains_key(key)) {
            given.insert(key.to_owned(), json!(value));
        }
    };
    add("library", library);
    add("alphabet", library.map(|_| &folders.sign_alphabet));
    add("pictureLibrary", folders.picture_library.as_ref());
    Ok(params)
}

/// Whether this call is meant to look words up. A change of options leaves the pictures alone, and
/// pictures the caller assigns itself need no folder.
fn looks_up_signs(command: &str, given: &Map<String, Value>) -> bool {
    if ["annotations", "dictionary", "images", "assign"].iter().any(|key| given.contains_key(*key)) {
        return false;
    }
    match command {
        "signtext.set" => given.contains_key("text"),
        "signtext.hideSign" => given.get("hidden") == Some(&Value::Bool(false)),
        _ => true,
    }
}

/// Take previews out of `reply`, and the bytes of files and pictures.
fn withhold_pictures(reply: &mut Value) {
    match reply {
        Value::Object(fields) => {
            fields.remove("preview");
            for (key, value) in fields {
                if matches!(key.as_str(), "data" | "png") && value.is_string() {
                    *value = json!(WITHHELD);
                } else {
                    withhold_pictures(value);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(withhold_pictures),
        _ => {}
    }
}

/// `doc` as an agent may look at it: every picture is a grey field of the same shape. That covers
/// all pictures, since a sign that was taken apart is an ordinary picture.
pub fn without_pictures(doc: &Presentation) -> Cow<'_, Presentation> {
    if doc.media.is_empty() {
        return Cow::Borrowed(doc);
    }
    let mut doc = doc.clone();
    for item in &mut doc.media {
        item.data = Arc::new(deckcraft_render::natural_size(&item.data).map(placeholder).unwrap_or_default());
        item.content_type = "image/png".into();
        item.link = None;
    }
    Cow::Owned(doc)
}

/// A grey field with a darker edge, `w` by `h` in proportion.
fn placeholder((w, h): (f64, f64)) -> Vec<u8> {
    let scale = PLACEHOLDER_SIDE / w.max(h);
    let side = |length: f64| (length * scale).round().clamp(3.0, PLACEHOLDER_SIDE) as u32;
    let (width, height) = (side(w), side(h));
    let pixels = (0..height)
        .flat_map(|y| (0..width).map(move |x| x == 0 || y == 0 || x + 1 == width || y + 1 == height))
        .flat_map(|edge| if edge { [120, 120, 120, 255] } else { [205, 205, 205, 255] })
        .collect();
    deckcraft_render::Image { width, height, pixels }.to_png()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::Session;

    /// A sign folder with one picture in a clear colour, removed when dropped.
    struct Signs(PathBuf);

    impl Signs {
        fn new(tag: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("educraft-agent-{tag}-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let png = deckcraft_render::Image { width: 8, height: 10, pixels: [250, 0, 0, 255].repeat(80) }.to_png();
            std::fs::write(folder.join("Apfel.png"), png).unwrap();
            Self(folder)
        }

        fn folders(&self) -> MaterialFolders {
            MaterialFolders { sign_library: self.0.to_str().map(str::to_owned), ..Default::default() }
        }
    }

    impl Drop for Signs {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn run(s: &mut Session, folders: &MaterialFolders, command: &str, params: Value) -> Result<Value, String> {
        execute(command, params, folders, |command, params| s.execute(command, &params).map_err(|e| e.to_string()))
    }

    #[test]
    fn sign_text_finds_its_pictures_in_the_chosen_folder() {
        let signs = Signs::new("folder");
        let mut s = Session::with_new();
        let made = run(&mut s, &signs.folders(), "signtext.create", json!({"text": "Apfel essen"})).unwrap();
        assert_eq!(made["unresolved"][0]["word"], "essen", "{made}");
        let shown = run(&mut s, &signs.folders(), "signtext.inspect", json!({})).unwrap();
        assert_eq!(shown["annotations"].as_array().map(Vec::len), Some(1), "{shown}");
        // One undo takes the text and its pictures away.
        s.execute("edit.undo", &json!({})).unwrap();
        assert!(run(&mut s, &signs.folders(), "signtext.inspect", json!({})).is_err());
    }

    #[test]
    fn a_misspelt_parameter_is_an_error_that_names_the_right_ones() {
        let mut s = Session::with_new();
        run(&mut s, &MaterialFolders::default(), "signtext.create", json!({"text": "Apfel"})).unwrap();
        let error = run(&mut s, &MaterialFolders::default(), "signtext.set", json!({"pictureSize": 2})).unwrap_err();
        assert!(error.contains("pictureSize") && error.contains("pictureScale"), "{error}");
        assert!(run(&mut s, &MaterialFolders::default(), "signtext.set", json!({"pictureScale": 2, "cornerRadius": 4})).is_ok());
    }

    #[test]
    fn no_reply_and_no_view_of_a_slide_shows_a_photo() {
        let signs = Signs::new("photos");
        let mut s = Session::with_new();
        run(&mut s, &signs.folders(), "signtext.create", json!({"text": "Apfel", "pictureScale": 4})).unwrap();
        let found = run(&mut s, &signs.folders(), "signtext.search", json!({"query": "Apfel"})).unwrap();
        assert_eq!(found[0]["name"], "Apfel");
        assert!(found[0].get("preview").is_none(), "{found}");
        assert_eq!(run(&mut s, &signs.folders(), "file.saveBytes", json!({})).unwrap()["data"], WITHHELD);
        let doc = &s.active().unwrap().doc;
        let red = |doc: &Presentation| {
            let image = deckcraft_render::render_slide(doc, 0, &deckcraft_render::RenderOpts::default());
            image.pixels.chunks(4).filter(|p| p[0] > 200 && p[1] < 60 && p[2] < 60).count()
        };
        assert!(red(doc) > 0);
        assert_eq!(red(&without_pictures(doc)), 0);
    }
}
