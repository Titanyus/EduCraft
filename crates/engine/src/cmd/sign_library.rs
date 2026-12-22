//! Read-only lookup in a local sign-image collection.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use deckcraft_model::{Presentation, SignAnnotation, SignPicture, SignText};
use serde_json::{Value, json};

use super::{bad, insert::content_type, signs};
use crate::{Result, file_access};

const COMMAND: &str = "signtext.convert";
const MAX_ENTRIES: usize = 50_000;
const MAX_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;

fn checked(path: &Path) -> Result<()> {
    let path = path.to_str().ok_or_else(|| bad(COMMAND, "Der Bibliothekspfad muss gültiges Unicode enthalten."))?;
    file_access::check_read(path).map_err(|e| bad(COMMAND, e))
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    checked(path)?;
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(limit + 1).read_to_end(&mut bytes))
        .map_err(|e| bad(COMMAND, format!("{} konnte nicht gelesen werden. {e}", path.display())))?;
    if bytes.len() as u64 > limit {
        return Err(bad(COMMAND, "Die Datei ist zu groß für den Import."));
    }
    Ok(bytes)
}

fn index(root: &Path) -> Result<(BTreeMap<String, Vec<String>>, Vec<PathBuf>)> {
    let mut terms: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut paths = Vec::new();
    let mut pending = vec![root.to_owned()];
    let mut count = 0;
    while let Some(dir) = pending.pop() {
        checked(&dir)?;
        for entry in fs::read_dir(&dir).map_err(|e| bad(COMMAND, format!("Der Gebärdenordner lässt sich nicht öffnen. {e}")))? {
            let entry = entry.map_err(|e| bad(COMMAND, format!("Die Gebärdenbibliothek lässt sich nicht einlesen. {e}")))?;
            count += 1;
            if count > MAX_ENTRIES {
                return Err(bad(COMMAND, "Die Gebärdenbibliothek enthält zu viele Einträge."));
            }
            let kind = entry.file_type().map_err(|e| bad(COMMAND, format!("Ein Eintrag der Gebärdenbibliothek ist nicht lesbar. {e}")))?;
            let path = entry.path();
            if kind.is_dir() {
                if !matches!(entry.file_name().to_str().map(str::to_lowercase).as_deref(), Some("pms" | "fingeralphabet" | ".git")) {
                    pending.push(path);
                }
            } else if kind.is_file()
                && matches!(path.extension().and_then(|s| s.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("jpg" | "jpeg" | "png" | "gif"))
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            {
                let key = stem.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>().join(" ");
                terms.entry(key).or_default().push(paths.len().to_string());
                paths.push(path);
            }
        }
    }
    Ok((terms, paths))
}

fn aliases(root: &Path, terms: &mut BTreeMap<String, Vec<String>>) -> Result<()> {
    let config = root.join("gebaerden_config.txt");
    checked(&config)?;
    match fs::symlink_metadata(&config) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(bad(COMMAND, format!("Die Konfiguration der Gebärdenbibliothek ist nicht lesbar. {e}"))),
    }
    let bytes = read(&config, 1024 * 1024)?;
    let content = std::str::from_utf8(&bytes).map_err(|_| bad(COMMAND, "Die Konfiguration der Gebärdenbibliothek muss UTF-8 verwenden."))?;
    let mut extra = BTreeMap::<String, Vec<String>>::new();
    for line in content.trim_start_matches('\u{feff}').lines() {
        let Some((kind, rule)) = line.trim().split_once(':') else { continue };
        if !matches!(kind, "G" | "E" | "M") {
            continue;
        }
        let Some((keys, target)) = rule.split_once('|') else { continue };
        let Some(ids) = terms.get(&target.trim().to_lowercase()) else { continue };
        for key in keys.split(',').map(str::trim).map(str::to_lowercase).filter(|k| signs::is_term(k)) {
            extra.entry(key).or_default().extend(ids.iter().cloned());
        }
    }
    for (key, ids) in extra {
        terms.entry(key).or_insert(ids);
    }
    Ok(())
}

fn candidate_paths(root: &Path, term: &str, current: Option<&str>) -> Result<Vec<PathBuf>> {
    checked(root)?;
    let (mut terms, paths) = index(root)?;
    aliases(root, &mut terms)?;
    let key = term.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>().join(" ");
    let mut stems = vec![key.clone()];
    if !terms.contains_key(&key)
        && let Some(forms) = super::german::lemmas(std::iter::once(key.clone())).remove(&key)
    {
        stems.extend(forms);
    }
    if let Some(current) = current.and_then(|path| Path::new(path).file_stem()).and_then(|stem| stem.to_str()) {
        stems.push(current.to_lowercase());
    }
    if let Some(mapped) = terms.get(&key) {
        stems.extend(
            mapped
                .iter()
                .filter_map(|id| id.parse::<usize>().ok())
                .filter_map(|id| paths.get(id))
                .filter_map(|p| p.file_stem().and_then(|s| s.to_str()))
                .map(str::to_lowercase),
        );
    }
    let mut found = std::collections::BTreeSet::new();
    for (name, ids) in &terms {
        if stems.iter().any(|stem| {
            name.strip_prefix(stem).is_some_and(|suffix| {
                suffix.is_empty()
                    || suffix.starts_with(" (")
                    || suffix.starts_with(" - ")
                    || suffix.trim().trim_start_matches(['_', '-']).chars().all(|c| c.is_ascii_digit())
            })
        }) {
            found.extend(ids.iter().filter_map(|id| id.parse::<usize>().ok()).filter_map(|id| paths.get(id)).cloned());
        }
    }
    Ok(found.into_iter().collect())
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

pub(super) fn alternatives(root: &Path, term: &str, current: Option<&str>) -> Result<Vec<Value>> {
    let mut results = Vec::new();
    for path in candidate_paths(root, term, current)?.into_iter().take(16) {
        let bytes = read(&path, MAX_IMAGE_BYTES)?;
        let Some(preview) = crate::icon_library::thumbnail(&bytes) else { continue };
        let mut png = std::io::Cursor::new(Vec::new());
        if preview.write_to(&mut png, image::ImageFormat::Png).is_ok() {
            let key = relative(root, &path);
            results.push(json!({"key": key, "name": path.file_stem().and_then(|s| s.to_str()), "current": current == Some(&key), "preview": super::base64_encode(&png.into_inner())}));
        }
    }
    Ok(results)
}

pub(super) fn replace_picture(doc: &mut Presentation, root: &Path, term: &str, current: Option<&str>, key: &str) -> Result<SignPicture> {
    let path = candidate_paths(root, term, current)?
        .into_iter()
        .take(16)
        .find(|path| relative(root, path) == key)
        .ok_or_else(|| bad(COMMAND, "Dieses Bild ist nicht mehr verfügbar."))?;
    let bytes = read(&path, MAX_IMAGE_BYTES)?;
    let name = path.file_name().and_then(|name| name.to_str()).ok_or_else(|| bad(COMMAND, "Ungültiger Bildname."))?;
    let (w, h) = deckcraft_render::natural_size(&bytes).ok_or_else(|| bad(COMMAND, "Das ausgewählte Gebärdenbild ist nicht lesbar."))?;
    let media =
        doc.add_media(name, content_type(name, &bytes), bytes).ok_or_else(|| bad(COMMAND, "Das Gebärdenbild konnte nicht eingebettet werden."))?;
    Ok(SignPicture { sign_id: key.into(), media, aspect: w / h })
}

pub(super) fn attach(doc: &mut Presentation, sign: &mut SignText, root: &str, allow_empty: bool) -> Result<Vec<Value>> {
    checked(Path::new(root))?;
    let root = fs::canonicalize(root).map_err(|e| bad(COMMAND, format!("Der Gebärdenordner lässt sich nicht öffnen. {e}")))?;
    let (mut terms, paths) = index(&root)?;
    aliases(&root, &mut terms)?;
    let dictionary = terms.into_iter().filter(|(key, _)| signs::is_term(key)).map(|(key, ids)| (key, json!(ids))).collect();
    let mut cached = HashMap::<usize, SignPicture>::new();
    let mut total = 0;
    let mut unresolved = Vec::new();
    for span in signs::spans(&sign.text, &dictionary)? {
        if sign.annotations.iter().any(|a| a.start < span.end && a.end > span.start) {
            continue;
        }
        let [id] = span.candidates.as_slice() else {
            unresolved.push(json!({"start": span.start, "end": span.end, "ambiguous": !span.candidates.is_empty()}));
            continue;
        };
        let index = id.parse::<usize>().map_err(|_| bad(COMMAND, "Ungültiger Bildindex."))?;
        if !cached.contains_key(&index) {
            let path = paths.get(index).ok_or_else(|| bad(COMMAND, "Ungültiger Bildindex."))?;
            let name = path.file_name().and_then(|s| s.to_str()).ok_or_else(|| bad(COMMAND, "Ungültiger Name des Gebärdenbilds."))?;
            let bytes = read(path, MAX_IMAGE_BYTES.min(MAX_TOTAL_BYTES - total))?;
            total += bytes.len() as u64;
            let (w, h) = deckcraft_render::natural_size(&bytes).ok_or_else(|| bad(COMMAND, format!("Das Gebärdenbild {name} ist nicht lesbar.")))?;
            let media = doc
                .add_media(name, content_type(name, &bytes), bytes)
                .ok_or_else(|| bad(COMMAND, "Das Gebärdenbild konnte nicht eingebettet werden."))?;
            let key = path.strip_prefix(&root).unwrap_or(path).to_string_lossy().replace('\\', "/");
            cached.insert(index, SignPicture { sign_id: key, media, aspect: w / h });
        }
        let picture = cached.get(&index).ok_or_else(|| bad(COMMAND, "Gebärdenbild fehlt."))?;
        sign.annotations.push(SignAnnotation { start: span.start, end: span.end, pictures: vec![picture.clone()] });
    }
    sign.annotations.sort_by_key(|a| a.start);
    if sign.annotations.is_empty() && !allow_empty {
        return Err(bad(COMMAND, "Für diesen Text wurden keine eindeutigen Gebärdenbilder gefunden."));
    }
    Ok(unresolved)
}
