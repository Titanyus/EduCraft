//! Read-only import of WCAP 2.0 image resources, based on the user-supplied sample archive.
//! Images remain local and are read on demand. No package entries are extracted to disk.

use std::collections::{BTreeMap, HashSet};
use std::io::{Cursor, Read};
use std::path::Path;

use serde::{Deserialize, Serialize};
use zip::ZipArchive;

pub const MAX_PACKAGE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_XML_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ENTRIES: usize = 40_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Variant {
    #[default]
    Color,
    BlackWhite,
    Outline,
    Original,
}

impl Variant {
    fn from_folder(folder: &str) -> Option<Self> {
        match folder {
            "colored" => Some(Self::Color),
            "blackwhite" => Some(Self::BlackWhite),
            "contour" => Some(Self::Outline),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Icon {
    pub id: String,
    pub category: String,
    pub name: String,
    pub description: String,
    pub keywords: String,
    pub variants: BTreeMap<Variant, String>,
}

impl Icon {
    pub fn matches(&self, query: &str) -> bool {
        let haystack = format!("{} {} {} {}", self.name, self.category, self.keywords, self.description).to_lowercase();
        query.split_whitespace().all(|word| haystack.contains(&word.to_lowercase()))
    }
}

pub struct Package {
    archive: ZipArchive<Cursor<Vec<u8>>>,
    pub icons: Vec<Icon>,
    pub byte_len: usize,
}

fn read_entry(archive: &mut ZipArchive<Cursor<Vec<u8>>>, name: &str, limit: u64) -> Result<Vec<u8>, String> {
    let file = archive.by_name(name).map_err(|e| format!("{name} konnte nicht gelesen werden. {e}"))?;
    if file.size() > limit {
        return Err(format!("{name} überschreitet die zulässige Dateigröße."));
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).map_err(|e| format!("{name} konnte nicht gelesen werden. {e}"))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{name} überschreitet die zulässige Dateigröße."));
    }
    Ok(bytes)
}

fn named(el: &deckcraft_pptx::XmlEl, key: &str) -> String {
    el.attr(&format!("{key}_de")).or_else(|| el.attr(&format!("{key}_en"))).unwrap_or_default().trim().to_owned()
}

fn stem(path: &str) -> String {
    Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or(path).to_owned()
}

pub fn supported_image(name: &str) -> bool {
    matches!(
        Path::new(name).extension().and_then(|s| s.to_str()).map(str::to_ascii_lowercase).as_deref(),
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg")
    )
}

pub fn is_package(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("wcap"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn packages_in(folder: &Path) -> Result<Vec<String>, String> {
    let path = folder.to_str().ok_or("Der Bibliothekspfad muss Unicode unterstützen.")?;
    crate::file_access::check_read(path)?;
    let entries = std::fs::read_dir(folder).map_err(|error| error.to_string())?;
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if is_package(&path)
            && entry.file_type().is_ok_and(|entry| entry.is_file())
            && let Some(path) = path.to_str()
        {
            let key = crate::io::same_file_key(path);
            if let Some(key) = key.to_str() {
                paths.push(key.to_owned());
            }
        }
    }
    paths.sort();
    paths.dedup();
    Ok(paths)
}

pub fn readable_image(name: &str, bytes: &[u8]) -> bool {
    if Path::new(name).extension().is_some_and(|s| s.eq_ignore_ascii_case("svg")) {
        deckcraft_pptx::parse_xml(bytes).is_ok_and(|xml| xml.root.is("svg"))
    } else {
        deckcraft_render::natural_size(bytes).is_some()
    }
}

impl Package {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load(path: &str) -> Result<Self, String> {
        let bytes = crate::io::read_file_with(
            path,
            |path| {
                let metadata = std::fs::metadata(path).map_err(|e| e.to_string())?;
                if metadata.len() > MAX_PACKAGE_BYTES {
                    return Err("Das WCAP-Paket ist größer als 128 MiB.".into());
                }
                Ok((metadata.is_file(), metadata.len()))
            },
            |path| {
                let mut bytes = Vec::new();
                std::fs::File::open(path).and_then(|f| f.take(MAX_PACKAGE_BYTES + 1).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
                Ok(bytes)
            },
        )?;
        Self::open(bytes)
    }

    #[cfg(target_arch = "wasm32")]
    pub fn load(_: &str) -> Result<Self, String> {
        Err("Opening a local WCAP path requires the desktop app".into())
    }

    pub fn open(bytes: Vec<u8>) -> Result<Self, String> {
        let byte_len = bytes.len();
        if byte_len as u64 > MAX_PACKAGE_BYTES {
            return Err("Das WCAP-Paket ist größer als 128 MiB.".into());
        }
        let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("Das WCAP-Archiv lässt sich nicht öffnen. {e}"))?;
        if archive.len() > MAX_ENTRIES {
            return Err("Das WCAP-Paket enthält zu viele Einträge.".into());
        }
        let mut names = HashSet::new();
        let mut by_category: BTreeMap<String, BTreeMap<String, Icon>> = BTreeMap::new();
        for i in 0..archive.len() {
            let file = archive.by_index_raw(i).map_err(|e| e.to_string())?;
            if file.encrypted() {
                return Err("Verschlüsselte WCAP-Einträge werden nicht unterstützt.".into());
            }
            if file.enclosed_name().is_none() {
                return Err("Das WCAP-Paket enthält einen ungültigen Pfad.".into());
            }
            if !file.is_file() {
                continue;
            }
            let name = file.name();
            if !names.insert(name.to_owned()) {
                return Err("Das WCAP-Paket enthält doppelte Pfade.".into());
            }
            let Some((base, filename)) = name.rsplit_once('/') else { continue };
            let Some((category_path, folder)) = base.rsplit_once('/') else { continue };
            let Some(category) = category_path.strip_prefix("resources/") else { continue };
            let Some(variant) = Variant::from_folder(folder) else { continue };
            if !supported_image(filename) {
                continue;
            }
            let icon = by_category.entry(category_path.to_owned()).or_default().entry(filename.to_owned()).or_insert_with(|| Icon {
                id: format!("{category_path}/{filename}"),
                category: category.to_owned(),
                name: stem(filename),
                description: String::new(),
                keywords: String::new(),
                variants: BTreeMap::new(),
            });
            icon.variants.insert(variant, name.to_owned());
        }
        let manifest = read_entry(&mut archive, "asset.xml", MAX_XML_BYTES)?;
        if !deckcraft_pptx::parse_xml(&manifest).map_err(|e| e.to_string())?.root.is("assetPackage") {
            return Err("Das WCAP-Paket enthält kein gültiges Manifest.".into());
        }
        let mut icons = Vec::new();
        for (dir, mut items) in by_category {
            let xml = [format!("{dir}/category_v2.xml"), format!("{dir}/category.xml")].into_iter().find(|name| names.contains(name));
            if let Some(xml) = xml {
                let bytes = read_entry(&mut archive, &xml, MAX_XML_BYTES)?;
                let category = deckcraft_pptx::parse_xml(&bytes).map_err(|e| e.to_string())?.root;
                let category_name = named(&category, "name");
                if !category_name.is_empty() {
                    for icon in items.values_mut() {
                        icon.category.clone_from(&category_name);
                    }
                }
                for entry in category.children_named("cliparts").flat_map(|group| group.children_named("clipart")) {
                    if let Some(icon) = entry.attr("file").and_then(|name| items.get_mut(name)) {
                        let name = named(entry, "name");
                        if !name.is_empty() {
                            icon.name = name;
                        }
                        icon.description = named(entry, "description");
                        icon.keywords = named(entry, "tags");
                        if let Some(term) = entry.attr("searchTerms_de") {
                            icon.keywords.push(' ');
                            icon.keywords.push_str(term);
                        }
                    }
                }
            }
            icons.extend(items.into_values());
        }
        if icons.is_empty() {
            return Err("Das WCAP-Paket enthält keine unterstützten Icons.".into());
        }
        icons.sort_by(|a, b| (&a.category, a.name.to_lowercase(), &a.id).cmp(&(&b.category, b.name.to_lowercase(), &b.id)));
        Ok(Self { archive, icons, byte_len })
    }

    pub fn image(&mut self, index: usize, variant: Variant) -> Result<(String, Vec<u8>), String> {
        let path = self.icons.get(index).and_then(|icon| icon.variants.get(&variant)).ok_or("Dieses Icon ist in dieser Variante nicht verfügbar.")?;
        let bytes = read_entry(&mut self.archive, path, MAX_IMAGE_BYTES)?;
        let name = path.rsplit('/').next().unwrap_or(path).to_owned();
        Ok((name, bytes))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn read_image(path: &str) -> Result<Vec<u8>, String> {
    crate::io::read_file_with(
        path,
        |path| {
            let m = std::fs::metadata(path).map_err(|e| e.to_string())?;
            if m.len() > MAX_IMAGE_BYTES {
                return Err("Das Bild ist zu groß für den Import.".into());
            }
            Ok((m.is_file(), m.len()))
        },
        |path| {
            let mut bytes = Vec::new();
            std::fs::File::open(path).and_then(|f| f.take(MAX_IMAGE_BYTES + 1).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
            if bytes.len() as u64 > MAX_IMAGE_BYTES { Err("Das Bild ist zu groß für den Import.".into()) } else { Ok(bytes) }
        },
    )
}

#[cfg(target_arch = "wasm32")]
pub fn read_image(_: &str) -> Result<Vec<u8>, String> {
    Err("Opening a local image path requires the desktop app".into())
}

pub fn thumbnail(bytes: &[u8]) -> Option<image::RgbaImage> {
    Some(image::DynamicImage::ImageRgba8(deckcraft_render::decode_image(bytes)?).thumbnail(80, 80).into_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn icon_package_searches_metadata_and_groups_present_variants() -> Result<(), String> {
        let png = deckcraft_render::Image { width: 2, height: 2, pixels: [19, 50, 182, 255].repeat(4) }.to_png();
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (path, data) in [
            ("asset.xml", b"<assetPackage/>".as_slice()),
            ("resources/nature/category_v2.xml", br#"<category name_de="Natur"><cliparts><clipart file="cloud.png" name_de="Wolke" tags_de="Wetter" description_de="Blauer Himmel"/><clipart file="missing.png" name_de="Fehlt"/></cliparts></category>"#),
            ("resources/nature/colored/cloud.png", &png),
            ("resources/nature/contour/cloud.png", &png),
        ] {
            archive.start_file(path, SimpleFileOptions::default()).map_err(|error| error.to_string())?;
            archive.write_all(data).map_err(|error| error.to_string())?;
        }
        let bytes = archive.finish().map_err(|error| error.to_string())?.into_inner();
        let mut package = Package::open(bytes)?;
        assert_eq!(package.icons.len(), 1);
        assert!(package.icons[0].matches("NATUR wetter himmel"));
        assert!(package.icons[0].variants.contains_key(&Variant::Color));
        assert!(package.icons[0].variants.contains_key(&Variant::Outline));
        assert!(package.image(0, Variant::BlackWhite).is_err());
        assert_eq!(package.image(0, Variant::Outline)?.1, png);
        Ok(())
    }
}
