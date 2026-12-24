//! Read-only lookup in a local sign-image collection.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use deckcraft_model::{Presentation, SignAnnotation, SignPicture, SignText};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{bad, insert::content_type, sign_exceptions::Exception, signs};
use crate::io::{self, EntryKind};
use crate::{Result, file_access};

const COMMAND: &str = "signtext.convert";
const MAX_ENTRIES: usize = 50_000;
const MAX_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;

/// The pictures that stand for single letters and for the initials of names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Alphabet {
    #[default]
    Pms,
    Fingeralphabet,
}

impl Alphabet {
    fn of_folder(name: &str) -> Option<Self> {
        match name.to_lowercase().as_str() {
            "pms" => Some(Self::Pms),
            "fingeralphabet" => Some(Self::Fingeralphabet),
            _ => None,
        }
    }
}

type Terms = BTreeMap<String, Vec<usize>>;

/// The pictures of a sign folder by the words they stand for. Picture numbers follow the order
/// in which pictures are preferred: plain names before variants, then upper folders, then by name.
struct Library {
    root: PathBuf,
    paths: Vec<PathBuf>,
    /// By whole file name.
    exact: Terms,
    /// By file name without its variant marks: `Apfel1` and `Apfel (Baum)` under `apfel`.
    variants: Terms,
    /// By letter, from the folder of the chosen alphabet.
    letters: Terms,
    /// G, E and M rules of the folder's configuration.
    rules: Terms,
    /// N rules: names shown as their initial.
    names: BTreeMap<String, String>,
    /// The school's own choices, which win over everything above.
    exceptions: Terms,
}

fn checked(path: &Path) -> Result<()> {
    let path = path.to_str().ok_or_else(|| bad(COMMAND, "Der Bibliothekspfad muss gültiges Unicode enthalten."))?;
    file_access::check_read(path).map_err(|e| bad(COMMAND, e))
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let path = path.to_str().ok_or_else(|| bad(COMMAND, "Der Bibliothekspfad muss gültiges Unicode enthalten."))?;
    io::read_file_limited(path, limit, "Die Datei ist zu groß für den Import.").map_err(|e| bad(COMMAND, e))
}

/// Lower case, single spaces, and umlauts as one letter: file names from a Mac hold them as two.
pub(super) fn normalized(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        for c in word.to_lowercase().chars() {
            let composed = match (out.chars().next_back(), c) {
                (Some('a'), '\u{308}') => 'ä',
                (Some('o'), '\u{308}') => 'ö',
                (Some('u'), '\u{308}') => 'ü',
                (Some('e'), '\u{301}') => 'é',
                (Some('e'), '\u{300}') => 'è',
                (Some('a'), '\u{300}') => 'à',
                (Some('c'), '\u{327}') => 'ç',
                _ => {
                    out.push(c);
                    continue;
                }
            };
            out.pop();
            out.push(composed);
        }
    }
    out
}

/// The words of a picture name or a rule as the lookup meets them in a text.
pub(super) fn term(name: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    normalized(name).replace('_', " ").unicode_words().collect::<Vec<_>>().join(" ")
}

/// The text of a file a person may have edited: older Windows editors save it in their own
/// encoding, where umlauts are single bytes, and others put a mark in front.
pub(super) fn decoded(bytes: Vec<u8>) -> String {
    let text = String::from_utf8(bytes).unwrap_or_else(|e| e.as_bytes().iter().map(|&b| char::from(b)).collect());
    text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text)
}

fn stem(path: &Path) -> String {
    path.file_stem().and_then(|s| s.to_str()).map(normalized).unwrap_or_default()
}

/// A picture name without what tells several pictures of one word apart: a number after it
/// (`Apfel2`) or in front (`01_Apfel`), a note in brackets, and what follows ` - ` or a comma.
fn without_variant(name: &str) -> &str {
    let cut = |text: &str, at: Option<usize>| at.filter(|&at| at > 0).unwrap_or(text.len());
    let mut rest = &name[..cut(name, name.find(" - "))];
    rest = &rest[..cut(rest, rest.find(','))];
    let unnumbered = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    if unnumbered.len() < rest.len() && unnumbered.starts_with(['_', '-', '.', ')']) {
        rest = unnumbered.trim_start_matches(['_', '-', '.', ')', ' ']);
    }
    loop {
        let before = rest;
        rest = rest.trim_end_matches(|c: char| c.is_ascii_digit());
        for (open, close) in [('(', ')'), ('[', ']')] {
            if rest.ends_with(close)
                && let Some(at) = rest.rfind(open)
            {
                rest = &rest[..at];
            }
        }
        rest = rest.trim_end_matches([' ', '_', '-']);
        if rest == before {
            break;
        }
    }
    // A number is its own word, and one letter with a number is a name of its own (U1).
    if rest.chars().count() < 2 { name } else { rest }
}

/// A name written without umlauts, as many programs save files: `aepfel` for `äpfel`.
fn with_umlauts(term: &str) -> String {
    term.replace("ae", "ä").replace("oe", "ö").replace("ue", "ü")
}

/// Compare names with their numbers by value, so `Apfel2` comes before `Apfel10`.
fn natural(a: &str, b: &str) -> Ordering {
    let key = |s: &str| {
        let digits = s.trim_start_matches(|c: char| !c.is_ascii_digit());
        let head = s[..s.len() - digits.len()].to_owned();
        let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
        (head, digits[..end].parse::<u64>().unwrap_or(0), digits[end..].to_owned())
    };
    key(a).cmp(&key(b))
}

impl Library {
    fn open(root: &Path, alphabet: Alphabet) -> Result<Self> {
        checked(root)?;
        let mut words = Vec::new();
        let mut letters = Vec::new();
        let mut pending = vec![(root.to_owned(), None)];
        let mut count = 0;
        while let Some((dir, special)) = pending.pop() {
            let entries = match io::read_folder(&dir) {
                Ok(entries) => entries,
                Err(e) if dir == root => return Err(bad(COMMAND, format!("Der Gebärdenordner lässt sich nicht einlesen. {e}"))),
                // One locked folder must not take away the pictures of all others.
                Err(_) => continue,
            };
            for (path, kind) in entries.flatten() {
                count += 1;
                if count > MAX_ENTRIES {
                    return Err(bad(COMMAND, "Die Gebärdenbibliothek enthält zu viele Einträge."));
                }
                if kind == EntryKind::Folder {
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                    if name != ".git" {
                        let special = special.or(Alphabet::of_folder(name));
                        pending.push((path, special));
                    }
                } else if kind == EntryKind::File
                    && matches!(
                        path.extension().and_then(|s| s.to_str()).map(str::to_ascii_lowercase).as_deref(),
                        Some("jpg" | "jpeg" | "jpe" | "jfif" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff")
                    )
                    // A leading dot marks the side files a Mac leaves on other drives.
                    && path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| !s.starts_with('.'))
                {
                    match special {
                        None => words.push(path),
                        Some(folder) if folder == alphabet => letters.push(path),
                        Some(_) => {}
                    }
                }
            }
        }
        let mut paths: Vec<(bool, usize, String, PathBuf)> = words
            .into_iter()
            .map(|path| {
                let name = stem(&path);
                (without_variant(&name) != name, path.components().count(), name, path)
            })
            .collect();
        paths.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then_with(|| natural(&a.2, &b.2)).then_with(|| a.3.cmp(&b.3)));
        let mut library = Self {
            root: root.to_owned(),
            paths: Vec::new(),
            exact: Terms::new(),
            variants: Terms::new(),
            letters: Terms::new(),
            rules: Terms::new(),
            names: BTreeMap::new(),
            exceptions: Terms::new(),
        };
        for (index, (_, _, name, path)) in paths.into_iter().enumerate() {
            library.variants.entry(term(without_variant(&name))).or_default().push(index);
            library.exact.entry(term(&name)).or_default().push(index);
            library.paths.push(path);
        }
        letters.sort();
        for path in letters {
            library.letters.entry(term(&stem(&path))).or_default().push(library.paths.len());
            library.paths.push(path);
        }
        library.read_rules()?;
        for exception in super::sign_exceptions::read(root, COMMAND)? {
            if let Some(index) = library.picture(&exception.key) {
                library.exceptions.insert(term(&exception.word), vec![index]);
            }
        }
        Ok(library)
    }

    fn read_rules(&mut self) -> Result<()> {
        let config = "gebaerden_config.txt";
        let present = io::read_folder(&self.root)
            .map_err(|e| bad(COMMAND, e))?
            .flatten()
            .find(|(path, kind)| *kind == EntryKind::File && path.file_name().is_some_and(|n| n.eq_ignore_ascii_case(config)));
        let Some((path, _)) = present else { return Ok(()) };
        let bytes = read(&path, 1024 * 1024)?;
        for line in decoded(bytes).lines() {
            let Some((kind, rule)) = line.trim().split_once(':') else { continue };
            let Some((keys, target)) = rule.split_once('|') else { continue };
            let target = term(target);
            let keys = keys.split(',').map(term).filter(|key| signs::is_term(key));
            match kind {
                "N" => self.names.extend(keys.map(|key| (key, target.clone()))),
                "G" | "E" | "M" => {
                    let Some(pictures) = self.exact.get(&target).or_else(|| self.variants.get(&target)) else { continue };
                    for key in keys {
                        self.rules.entry(key).or_default().extend(pictures);
                    }
                }
                _ => {}
            }
        }
        for pictures in self.rules.values_mut() {
            pictures.sort_unstable();
            pictures.dedup();
        }
        Ok(())
    }

    /// The pictures of every word, best first. Names and single letters come before pictures of
    /// that name, a picture's own name before a rule, and a rule before numbered variants.
    /// The school's own choices win over all of them.
    fn dictionary(&self) -> Terms {
        let mut out = Terms::new();
        for (name, pictures) in &self.variants {
            for spelling in [with_umlauts(name), name.replace("ss", "ß"), name.replace('ß', "ss")] {
                out.entry(spelling).or_insert_with(|| pictures.clone());
            }
        }
        out.extend(self.variants.clone());
        out.extend(self.rules.clone());
        out.extend(self.exact.clone());
        out.extend(self.letters.iter().filter(|(letter, _)| letter.chars().count() == 1).map(|(k, v)| (k.clone(), v.clone())));
        out.extend(self.names.iter().filter_map(|(name, letter)| Some((name.clone(), self.letters.get(letter)?.clone()))));
        out.extend(self.exceptions.clone());
        out.retain(|term, _| signs::is_term(term));
        out
    }

    /// [`Self::dictionary`] as the word lookup takes it.
    fn numbered(&self) -> serde_json::Map<String, Value> {
        self.dictionary().into_iter().map(|(key, ids)| (key, ids.iter().map(usize::to_string).collect())).collect()
    }

    /// The picture a key names; after it was moved to another folder, the one of the same file name.
    fn picture(&self, key: &str) -> Option<usize> {
        let name = Path::new(key).file_name();
        self.paths.iter().position(|path| self.relative(path) == key).or_else(|| self.paths.iter().position(|path| path.file_name() == name))
    }

    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.root).unwrap_or(path).to_string_lossy().replace('\\', "/")
    }

    /// The pictures offered for `term`: what the lookup finds plus all variants of those pictures.
    fn alternatives(&self, term: &str, current: Option<&str>) -> Vec<&Path> {
        let term = self::term(term);
        let dictionary = self.dictionary();
        let mut found: Vec<usize> = dictionary.get(&term).cloned().unwrap_or_default();
        if found.is_empty()
            && let Some(forms) = super::german::lemmas(std::iter::once(term.clone())).remove(&term)
        {
            found.extend(forms.iter().filter_map(|form| dictionary.get(form)).flatten());
        }
        found.extend(current.and_then(|key| self.paths.iter().position(|path| self.relative(path) == key)));
        let names: Vec<String> = found.iter().filter_map(|&i| self.paths.get(i)).map(|path| stem(path)).chain([term]).collect();
        found.extend(names.iter().filter_map(|name| self.variants.get(&self::term(without_variant(name)))).flatten());
        found.sort_unstable();
        found.dedup();
        found.into_iter().filter_map(|i| self.paths.get(i)).map(PathBuf::as_path).collect()
    }
}

/// The pictures of the folder that no text can show, each with the reason: `unreadable`, `noWord`
/// (the file name holds no word) or `letterName` (a longer name among the alphabet's letters).
pub(super) fn check(root: &Path, alphabet: Alphabet) -> Result<Value> {
    let library = Library::open(root, alphabet)?;
    // Variants that lose to a better picture stay a click away, so they count as shown.
    let words = library.variants.iter().filter(|(word, _)| signs::is_term(word)).map(|(_, pictures)| pictures);
    let dictionary = library.dictionary();
    let shown: HashSet<usize> = dictionary.values().chain(words).flatten().copied().collect();
    let letters: HashSet<usize> = library.letters.values().flatten().copied().collect();
    let mut problems = Vec::new();
    for (index, path) in library.paths.iter().enumerate() {
        let reason = if !read(path, MAX_IMAGE_BYTES).is_ok_and(|bytes| deckcraft_render::natural_size(&bytes).is_some()) {
            "unreadable"
        } else if shown.contains(&index) {
            continue;
        } else if letters.contains(&index) {
            "letterName"
        } else {
            "noWord"
        };
        problems.push(json!({"key": library.relative(path), "reason": reason}));
    }
    Ok(json!({"pictures": library.paths.len(), "problems": problems}))
}

const MAX_ALTERNATIVES: usize = 16;

/// The command answer for `paths`: name, preview and the key that replaceSign takes.
fn choices<'a>(library: &Library, paths: impl Iterator<Item = &'a Path>, current: Option<&str>, limit: usize) -> Result<Vec<Value>> {
    let mut results = Vec::new();
    for path in paths {
        if results.len() == limit {
            break;
        }
        let bytes = read(path, MAX_IMAGE_BYTES)?;
        let Some(preview) = crate::icon_library::thumbnail(&bytes) else { continue };
        let mut png = std::io::Cursor::new(Vec::new());
        if preview.write_to(&mut png, image::ImageFormat::Png).is_ok() {
            let key = library.relative(path);
            results.push(json!({"key": key, "name": path.file_stem().and_then(|s| s.to_str()), "current": current == Some(&key), "preview": super::base64_encode(&png.into_inner())}));
        }
    }
    Ok(results)
}

pub(super) fn alternatives(root: &Path, term: &str, current: Option<&str>, alphabet: Alphabet) -> Result<Vec<Value>> {
    let library = Library::open(root, alphabet)?;
    choices(&library, library.alternatives(term, current).into_iter(), current, MAX_ALTERNATIVES)
}

/// Letters compared without their dots, so `aepfel`, `apfel` and `Äpfel` meet.
fn folded(text: &str) -> String {
    text.replace('ä', "a").replace('ö', "o").replace('ü', "u").replace('ß', "ss").replace("ae", "a").replace("oe", "o").replace("ue", "u")
}

/// How well the picture called `name` fits the typed `query`; smaller is better.
fn match_rank(name: &str, query: &str) -> Option<u8> {
    let base = without_variant(name);
    let (plain, wanted) = (folded(name), folded(query));
    Some(if name == query {
        0
    } else if base == query {
        1
    } else if folded(base) == wanted {
        2
    } else if name.starts_with(query) {
        3
    } else if plain.starts_with(&wanted) {
        4
    } else if plain.split([' ', '_', '-', '(']).any(|word| word.starts_with(&wanted)) {
        5
    } else if plain.contains(&wanted) {
        6
    } else {
        return None;
    })
}

/// The best `limit` pictures of the whole folder for a query that may still be typed.
pub(super) fn search(root: &Path, query: &str, alphabet: Alphabet, limit: usize) -> Result<Vec<Value>> {
    let library = Library::open(root, alphabet)?;
    let query = normalized(query);
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let query_term = term(&query);
    let named =
        [&library.rules, &library.exceptions].into_iter().filter_map(|terms| terms.get(&query_term)).flatten().copied().collect::<HashSet<_>>();
    let mut found: Vec<_> = library
        .paths
        .iter()
        .enumerate()
        .filter_map(|(index, path)| {
            let name = stem(path);
            let rank = match_rank(&name, &query);
            let rank = if named.contains(&index) { Some(rank.map_or(2, |rank| rank.min(2))) } else { rank };
            Some((rank?, name.chars().count(), index, path))
        })
        .collect();
    found.sort_unstable();
    choices(&library, found.into_iter().map(|(_, _, _, path)| path.as_path()), None, limit)
}

pub(super) fn replace_picture(doc: &mut Presentation, root: &Path, key: &str, alphabet: Alphabet) -> Result<SignPicture> {
    let library = Library::open(root, alphabet)?;
    let path =
        library.paths.iter().find(|path| library.relative(path) == key).ok_or_else(|| bad(COMMAND, "Dieses Bild ist nicht mehr verfügbar."))?;
    embed(doc, path, key, read(path, MAX_IMAGE_BYTES)?)
}

pub(super) fn has_picture(root: &Path, alphabet: Alphabet, key: &str) -> Result<bool> {
    let library = Library::open(root, alphabet)?;
    Ok(library.paths.iter().any(|path| library.relative(path) == key))
}

/// The exceptions with name and preview of their pictures.
pub(super) fn describe(root: &Path, alphabet: Alphabet, exceptions: &[Exception]) -> Result<Vec<Value>> {
    if exceptions.is_empty() {
        return Ok(Vec::new());
    }
    let library = Library::open(root, alphabet)?;
    let describe = |exception: &Exception| {
        let path = library.picture(&exception.key).and_then(|index| library.paths.get(index));
        let shown = path.and_then(|path| choices(&library, std::iter::once(path.as_path()), None, 1).ok()?.pop());
        let mut entry = shown.unwrap_or_else(|| {
            let name = Path::new(&exception.key).file_stem().and_then(|s| s.to_str());
            json!({"key": exception.key, "name": name, "preview": null})
        });
        entry["word"] = json!(exception.word);
        entry
    };
    Ok(exceptions.iter().map(describe).collect())
}

fn embed(doc: &mut Presentation, path: &Path, key: &str, bytes: Vec<u8>) -> Result<SignPicture> {
    let name = path.file_name().and_then(|name| name.to_str()).ok_or_else(|| bad(COMMAND, "Ungültiger Name des Gebärdenbilds."))?;
    let (w, h) = deckcraft_render::natural_size(&bytes).ok_or_else(|| bad(COMMAND, format!("Das Gebärdenbild {name} ist nicht lesbar.")))?;
    let media =
        doc.add_media(name, content_type(name, &bytes), bytes).ok_or_else(|| bad(COMMAND, "Das Gebärdenbild konnte nicht eingebettet werden."))?;
    Ok(SignPicture { sign_id: key.into(), media, aspect: w / h })
}

/// The best readable picture of `found` and whether the others show something else. A damaged or
/// oversized file is passed over, so it cannot keep the rest of the text from its pictures.
fn first_picture(doc: &mut Presentation, library: &Library, found: &[usize], total: &mut u64) -> Option<(SignPicture, bool)> {
    let paths: Vec<_> = found.iter().filter_map(|&i| library.paths.get(i)).collect();
    for (at, path) in paths.iter().enumerate() {
        let Ok(bytes) = read(path, MAX_IMAGE_BYTES.min(MAX_TOTAL_BYTES - *total)) else { continue };
        let size = bytes.len() as u64;
        let differs =
            |other: &&&PathBuf| other.to_str().and_then(io::file_len) != Some(size) || read(other, MAX_IMAGE_BYTES).is_ok_and(|b| b != bytes);
        let ambiguous = paths.iter().skip(at + 1).any(|other| differs(&other));
        if let Ok(picture) = embed(doc, path, &library.relative(path), bytes) {
            *total += size;
            return Some((picture, ambiguous));
        }
    }
    None
}

/// The picture for the longest word or phrase of `text` that the folder knows, as
/// [`SignText::card_sign`] chooses among signs.
pub(super) struct PictureFinder {
    library: Library,
    dictionary: serde_json::Map<String, Value>,
    total: u64,
}

impl PictureFinder {
    pub(super) fn open(root: &Path) -> Result<Self> {
        let library = Library::open(root, Alphabet::default())?;
        let dictionary = library.numbered();
        Ok(Self { library, dictionary, total: 0 })
    }

    pub(super) fn find(&mut self, doc: &mut Presentation, text: &str) -> Result<Option<SignPicture>> {
        let mut spans = signs::spans(text, &self.dictionary)?;
        spans.retain(|span| !span.candidates.is_empty());
        spans.sort_by_key(|span| std::cmp::Reverse((span.end - span.start, span.start)));
        for span in spans {
            let mut found: Vec<usize> = span.candidates.iter().filter_map(|id| id.parse().ok()).collect();
            found.sort_unstable();
            if let Some((picture, _)) = first_picture(doc, &self.library, &found, &mut self.total) {
                return Ok(Some(picture));
            }
        }
        Ok(None)
    }
}

/// A sign folder read once, to look up the words of several texts.
pub(super) struct SignFinder {
    library: Library,
    dictionary: serde_json::Map<String, Value>,
}

impl SignFinder {
    pub(super) fn open(root: &Path, alphabet: Alphabet) -> Result<Self> {
        let library = Library::open(root, alphabet)?;
        let dictionary = library.numbered();
        Ok(Self { library, dictionary })
    }

    /// Add pictures to the words of `sign` that have none. Of several signs the first is taken and
    /// the word marked ambiguous; copies of one picture in several folders are one sign.
    pub(super) fn attach(&self, doc: &mut Presentation, sign: &mut SignText) -> Result<Vec<Value>> {
        let mut cached = HashMap::<Vec<usize>, Option<(SignPicture, bool)>>::new();
        let mut total = 0;
        let mut unresolved = Vec::new();
        for span in signs::spans(&sign.text, &self.dictionary)? {
            if sign.annotations.iter().any(|a| a.start < span.end && a.end > span.start) {
                continue;
            }
            let mut ranked: Vec<(bool, usize)> =
                span.candidates.iter().filter_map(|id| Some((!span.preferred.contains(id), id.parse().ok()?))).collect();
            ranked.sort_unstable();
            let found: Vec<usize> = ranked.into_iter().map(|(_, index)| index).collect();
            if !cached.contains_key(&found) {
                let picture = first_picture(doc, &self.library, &found, &mut total);
                cached.insert(found.clone(), picture);
            }
            let Some((picture, ambiguous)) = cached.get(&found).and_then(Option::as_ref) else {
                unresolved.push(json!({"word": &sign.text[span.start..span.end], "start": span.start, "end": span.end, "ambiguous": false}));
                continue;
            };
            if *ambiguous {
                unresolved.push(json!({"word": &sign.text[span.start..span.end], "start": span.start, "end": span.end, "ambiguous": true}));
            }
            sign.annotations.push(SignAnnotation {
                start: span.start,
                end: span.end,
                pictures: vec![picture.clone()],
                ambiguous: *ambiguous,
                hidden: false,
            });
        }
        sign.annotations.sort_by_key(|a| a.start);
        Ok(unresolved)
    }
}

/// [`SignFinder::attach`] for a single text.
pub(super) fn attach(doc: &mut Presentation, sign: &mut SignText, root: &str, alphabet: Alphabet) -> Result<Vec<Value>> {
    SignFinder::open(Path::new(root), alphabet)?.attach(doc, sign)
}
