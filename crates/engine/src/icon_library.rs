//! Read-only import of WCAP 2.0 image resources, based on the user-supplied sample archive.
//! Loading a package reads only its directory and metadata, so a folder of many gigabytes can be
//! searched as a whole. Pictures stay in the package and are read one at a time when needed.

use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Seek};
use std::path::Path;

use serde::{Deserialize, Serialize};
use zip::ZipArchive;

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
    /// Everything a search looks at, in lower case.
    #[serde(skip)]
    search_text: String,
}

impl Icon {
    /// The picture file at `path` as an icon of its own.
    pub fn from_image(path: &str, category: &str) -> Self {
        let mut icon = Self {
            id: path.to_owned(),
            category: category.to_owned(),
            name: stem(path),
            description: String::new(),
            keywords: String::new(),
            variants: [(Variant::Original, path.to_owned())].into(),
            search_text: String::new(),
        };
        icon.index("");
        icon
    }

    fn index(&mut self, package: &str) {
        self.search_text = [&self.name, &self.category, &self.keywords, &self.description, package].join(" ").to_lowercase();
    }
}

/// A search over icons: every word must occur in an icon's name, category, keywords, description or package title.
pub struct Query {
    text: String,
}

impl Query {
    pub fn new(text: &str) -> Self {
        Self { text: text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase() }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// How well `icon` fits, the best first; `None` when it does not match.
    pub fn rank(&self, icon: &Icon) -> Option<u8> {
        if !self.text.split(' ').all(|word| icon.search_text.contains(word)) {
            return None;
        }
        let name = icon.name.to_lowercase();
        Some(if name == self.text {
            0
        } else if name.starts_with(&self.text) {
            1
        } else if name.contains(&self.text) {
            2
        } else {
            3
        })
    }
}

pub struct Package {
    path: String,
    pub title: String,
    pub icons: Vec<Icon>,
}

fn read_entry<R: Read + Seek>(archive: &mut ZipArchive<R>, name: &str, limit: u64) -> Result<Vec<u8>, String> {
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
    let mut paths = Vec::new();
    for entry in crate::io::read_folder(folder)? {
        let (path, kind) = entry?;
        if is_package(&path)
            && kind == crate::io::EntryKind::File
            && let Some(path) = path.to_str()
            && let Some(key) = crate::io::same_file_key(path).to_str()
        {
            paths.push(key.to_owned());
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

type Archive = ZipArchive<std::io::BufReader<std::fs::File>>;

fn open_archive(path: &str) -> Result<Archive, String> {
    let file = crate::io::open_file(path)?;
    ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| format!("Das WCAP-Archiv lässt sich nicht öffnen. {e}"))
}

/// The picture `entry` of the package at `path`.
pub fn package_image(path: &str, entry: &str) -> Result<Vec<u8>, String> {
    read_entry(&mut open_archive(path)?, entry, MAX_IMAGE_BYTES)
}

/// A small picture of `entry`. A `Previews` folder beside the package answers without decoding the full picture.
pub fn package_thumbnail(path: &str, entry: &str) -> Result<image::RgbaImage, String> {
    if let Some(preview) = package_preview(path, entry) {
        return Ok(preview);
    }
    thumbnail(&package_image(path, entry)?).ok_or_else(|| format!("{entry} konnte nicht gelesen werden."))
}

fn package_preview(path: &str, entry: &str) -> Option<image::RgbaImage> {
    let path = Path::new(path);
    let archive = path.parent()?.join("Previews").join(format!("{}-preview", path.file_name()?.to_str()?));
    let entry = Path::new(entry).with_extension("jpg");
    thumbnail(&package_image(archive.to_str()?, entry.to_str()?.replace('\\', "/").as_str()).ok()?)
}

/// The German title in a package manifest, else the first one there is.
fn title(manifest: &deckcraft_pptx::XmlEl) -> Option<String> {
    let german = manifest.children_named("description").filter(|description| description.attr("langCode") == Some("de"));
    german.chain(manifest.children_named("description")).find_map(|description| {
        let title = description.child("shortTitle").or_else(|| description.child("title"))?.text();
        let title = title.trim();
        (!title.is_empty()).then(|| title.to_owned())
    })
}

impl Package {
    /// The icons of the package at `path`, without their pictures. A package may hold none (fonts or stories only).
    pub fn load(path: &str) -> Result<Self, String> {
        let mut archive = open_archive(path)?;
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
                search_text: String::new(),
            });
            icon.variants.insert(variant, name.to_owned());
        }
        let manifest = read_entry(&mut archive, "asset.xml", MAX_XML_BYTES)?;
        let manifest = deckcraft_pptx::parse_xml(&manifest).map_err(|e| e.to_string())?.root;
        if !manifest.is("assetPackage") {
            return Err("Das WCAP-Paket enthält kein gültiges Manifest.".into());
        }
        let title = title(&manifest).unwrap_or_else(|| stem(path));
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
        for icon in &mut icons {
            icon.index(&title);
        }
        icons.sort_by(|a, b| (&a.category, a.name.to_lowercase(), &a.id).cmp(&(&b.category, b.name.to_lowercase(), &b.id)));
        Ok(Self { path: path.to_owned(), title, icons })
    }

    pub fn image(&self, index: usize, variant: Variant) -> Result<(String, Vec<u8>), String> {
        let entry =
            self.icons.get(index).and_then(|icon| icon.variants.get(&variant)).ok_or("Dieses Icon ist in dieser Variante nicht verfügbar.")?;
        let name = entry.rsplit('/').next().unwrap_or(entry).to_owned();
        Ok((name, package_image(&self.path, entry)?))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn read_image(path: &str) -> Result<Vec<u8>, String> {
    crate::io::read_file_limited(path, MAX_IMAGE_BYTES, "Das Bild ist zu groß für den Import.")
}

#[cfg(target_arch = "wasm32")]
pub fn read_image(_: &str) -> Result<Vec<u8>, String> {
    Err("Opening a local image path requires the desktop app".into())
}

pub fn thumbnail(bytes: &[u8]) -> Option<image::RgbaImage> {
    Some(image::DynamicImage::ImageRgba8(deckcraft_render::decode_image(bytes)?).thumbnail(80, 80).into_rgba8())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    struct TestFolder(std::path::PathBuf);

    impl TestFolder {
        fn new(name: &str) -> std::io::Result<Self> {
            let folder = std::env::temp_dir().join(format!("educraft-{name}-{}", std::process::id()));
            std::fs::create_dir_all(folder.join("Previews"))?;
            Ok(Self(folder))
        }

        fn archive(&self, name: &str, entries: &[(&str, &[u8])]) -> Result<String, Box<dyn std::error::Error>> {
            let path = self.0.join(name);
            let mut archive = zip::ZipWriter::new(std::fs::File::create(&path)?);
            for (entry, data) in entries {
                archive.start_file(*entry, SimpleFileOptions::default())?;
                archive.write_all(data)?;
            }
            archive.finish()?;
            Ok(path.to_str().ok_or("expected a Unicode temp directory")?.to_owned())
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn picture(color: [u8; 4]) -> Vec<u8> {
        deckcraft_render::Image { width: 2, height: 2, pixels: color.repeat(4) }.to_png()
    }

    #[test]
    fn icon_package_searches_metadata_and_groups_present_variants() -> TestResult {
        let folder = TestFolder::new("icon-metadata")?;
        let png = picture([19, 50, 182, 255]);
        let path = folder.archive("7.wcap", &[
            ("asset.xml", br#"<assetPackage><description langCode="en"><shortTitle>Weather</shortTitle></description><description langCode="de"><shortTitle>Das Wetter</shortTitle></description></assetPackage>"#),
            ("resources/nature/category_v2.xml", br#"<category name_de="Natur"><cliparts><clipart file="cloud.png" name_de="Wolke" tags_de="Regen" description_de="Blauer Himmel"/><clipart file="missing.png" name_de="Fehlt"/></cliparts></category>"#),
            ("resources/nature/colored/cloud.png", &png),
            ("resources/nature/contour/cloud.png", &png),
        ])?;
        let package = Package::load(&path)?;
        assert_eq!(package.title, "Das Wetter");
        assert_eq!(package.icons.len(), 1);
        let icon = &package.icons[0];
        assert!(Query::new("NATUR wetter himmel").rank(icon).is_some());
        assert!(Query::new("wolke schnee").rank(icon).is_none());
        assert!(Query::new("wolke").rank(icon) < Query::new("regen").rank(icon), "a name beats a keyword");
        assert!(icon.variants.contains_key(&Variant::Color));
        assert!(icon.variants.contains_key(&Variant::Outline));
        assert!(package.image(0, Variant::BlackWhite).is_err());
        assert_eq!(package.image(0, Variant::Outline)?.1, png);
        Ok(())
    }

    #[test]
    fn thumbnails_come_from_the_previews_folder_and_fall_back_to_the_picture() -> TestResult {
        let folder = TestFolder::new("icon-previews")?;
        let entry = "resources/nature/colored/cloud.png";
        let (full, small) = ([19, 50, 182, 255], [200, 30, 20, 255]);
        let path = folder.archive("7.wcap", &[(entry, &picture(full))])?;
        let shown = || package_thumbnail(&path, entry).map(|image| image.get_pixel(0, 0).0);
        assert_eq!(shown()?, full, "no preview archive");
        folder.archive("Previews/7.wcap-preview", &[("resources/nature/colored/cloud.jpg", &picture(small))])?;
        assert_eq!(shown()?, small);
        folder.archive("Previews/7.wcap-preview", &[("resources/nature/colored/sun.jpg", &picture(small))])?;
        assert_eq!(shown()?, full, "a preview archive without this picture");
        Ok(())
    }
}
