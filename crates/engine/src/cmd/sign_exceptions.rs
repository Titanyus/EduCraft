//! A school's own choices of a picture for a word (`freuen` shows `Freude.png`), kept as a text
//! file in the sign folder so that everyone who gets the folder has them too.

use std::path::Path;

use serde_json::{Value, json};

use super::sign_library::{self, term};
use super::{CommandSpec, always, bad, cmd, signs, str_param};
use crate::io::{self, EntryKind};
use crate::{Result, Session};

const LIST: &str = "signtext.exceptions";
const SET: &str = "signtext.setException";
const REMOVE: &str = "signtext.removeException";

const FILE: &str = "gebaerden_ausnahmen.txt";
const MAX_BYTES: u64 = 1024 * 1024;
const HEADER: &str = "# Eigene Zuordnungen von EduCraft: Wort|Bild im Gebärdenordner";

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(query "signtext.exceptions", "Eigene Zuordnungen", [], None,
            "{library, word?: only the exception that applies to this word, alphabet?} → {word: the base form an exception for it is kept under, exceptions: [{word, key, name, preview: null when the picture is gone}]}",
            always, list),
        // The two below write a file of the sign folder and leave the presentation alone.
        CommandSpec {
            id: "signtext.setException",
            label: "Gebärde für ein Wort merken",
            menu: &[],
            shortcut: None,
            params: "{library, word, key: from signtext.search, exact?: bool (keep the word as given instead of its base form), alphabet?} → {word}: every later lookup shows this picture for the word and its inflections",
            enabled: always,
            run: set,
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "signtext.removeException",
            label: "Eigene Zuordnung löschen",
            menu: &[],
            shortcut: None,
            params: "{library, word: from signtext.exceptions} → {removed: bool}",
            enabled: always,
            run: remove,
            journal: false,
            undoable: false,
        },
    ]
}

/// One line of the file.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Exception {
    pub word: String,
    pub key: String,
}

fn parsed(line: &str) -> Option<Exception> {
    let line = line.trim();
    let (word, key) = line.split_once('|').filter(|_| !line.starts_with('#'))?;
    let (word, key) = (word.trim(), key.trim());
    (signs::is_term(&term(word)) && !key.is_empty()).then(|| Exception { word: word.into(), key: key.into() })
}

fn content(root: &Path, command: &str) -> Result<String> {
    let present = io::read_folder(root)
        .map_err(|e| bad(command, format!("Der Gebärdenordner lässt sich nicht einlesen. {e}")))?
        .flatten()
        .any(|(path, kind)| kind == EntryKind::File && path.file_name().is_some_and(|name| name == FILE));
    if !present {
        return Ok(String::new());
    }
    let path = root.join(FILE);
    let path = path.to_str().ok_or_else(|| bad(command, "Der Bibliothekspfad muss gültiges Unicode enthalten."))?;
    let bytes = io::read_file_limited(path, MAX_BYTES, "Die Datei mit den eigenen Zuordnungen ist zu groß.").map_err(|e| bad(command, e))?;
    Ok(sign_library::decoded(bytes))
}

pub(super) fn read(root: &Path, command: &str) -> Result<Vec<Exception>> {
    Ok(content(root, command)?.lines().filter_map(parsed).collect())
}

/// Replace the line of `word` by `line`; every other line stays, also one that is not understood.
fn rewrite(root: &Path, command: &str, word: &str, line: Option<String>) -> Result<bool> {
    let old = content(root, command)?;
    let word = term(word);
    let mut lines: Vec<&str> = old.lines().filter(|line| parsed(line).is_none_or(|exception| term(&exception.word) != word)).collect();
    let removed = lines.len() < old.lines().count();
    if lines.is_empty() {
        lines.push(HEADER);
    }
    lines.extend(line.as_deref());
    let path = root.join(FILE);
    let path = path.to_str().ok_or_else(|| bad(command, "Der Bibliothekspfad muss gültiges Unicode enthalten."))?;
    if removed || line.is_some() {
        io::write_file(path, format!("{}\n", lines.join("\n")).as_bytes())
            .map_err(|e| bad(command, format!("Die Zuordnung lässt sich nicht im Gebärdenordner speichern. {e}")))?;
    }
    Ok(removed)
}

/// `word` as the file keeps it: on one line, without punctuation around it.
fn cleaned(word: &str, command: &str) -> Result<String> {
    let word = word.split_whitespace().collect::<Vec<_>>().join(" ");
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    if word.contains('|') || !signs::is_term(&term(word)) {
        return Err(bad(command, "Gib ein Wort ein."));
    }
    Ok(word.into())
}

/// The base form of `word` when it is certain, so one exception serves all inflections;
/// otherwise the word itself.
fn base(word: &str) -> String {
    match super::german::known_lemma(&term(word)) {
        Some(lemma) if word.starts_with(char::is_uppercase) => {
            let mut letters = lemma.chars();
            letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect()
        }
        Some(lemma) => lemma,
        None => word.into(),
    }
}

fn library_param<'a>(p: &'a Value, command: &str) -> Result<&'a Path> {
    str_param(p, "library").map(Path::new).ok_or_else(|| bad(command, "Wähle einen Gebärdenordner aus."))
}

fn list(_: &mut Session, p: &Value) -> Result<Value> {
    let root = library_param(p, LIST)?;
    let mut exceptions = read(root, LIST)?;
    let mut word = None;
    if let Some(asked) = str_param(p, "word") {
        let (own, lemma) = (term(asked), base(asked));
        let wanted = if exceptions.iter().any(|e| term(&e.word) == own) { own } else { term(&lemma) };
        exceptions.retain(|e| term(&e.word) == wanted);
        word = Some(exceptions.first().map_or(lemma, |e| e.word.clone()));
    }
    exceptions.sort_by_cached_key(|e| term(&e.word));
    let exceptions = sign_library::describe(root, super::sign_text::alphabet(p, LIST)?, &exceptions)?;
    Ok(json!({"word": word, "exceptions": exceptions}))
}

fn set(_: &mut Session, p: &Value) -> Result<Value> {
    let root = library_param(p, SET)?;
    let word = cleaned(str_param(p, "word").unwrap_or_default(), SET)?;
    let word = if super::bool_or(p, "exact", false) { word } else { base(&word) };
    let key = str_param(p, "key").ok_or_else(|| bad(SET, "Wähle ein Gebärdenbild aus."))?;
    if !sign_library::has_picture(root, super::sign_text::alphabet(p, SET)?, key)? {
        return Err(bad(SET, "Dieses Bild ist nicht mehr verfügbar."));
    }
    rewrite(root, SET, &word, Some(format!("{word}|{key}")))?;
    Ok(json!({"word": word}))
}

fn remove(_: &mut Session, p: &Value) -> Result<Value> {
    let root = library_param(p, REMOVE)?;
    let word = str_param(p, "word").ok_or_else(|| bad(REMOVE, "Gib ein Wort ein."))?;
    Ok(json!({"removed": rewrite(root, REMOVE, word, None)?}))
}
