use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use craft::host::{PickId, PickRequest, Picked};
use craft::ui::contract::{Bind, Props as _, Show as _, Sizing};
use craft::ui::text::TextField;
use deckcraft_engine::icon_library::{self, Icon, Package, Variant};
use egui::{ComboBox, ScrollArea, TextureHandle, Ui, Vec2};
use serde_json::json;

use crate::SlideApp;

const MAX_SOURCES: usize = 64;
const MAX_LOADED_BYTES: usize = 256 * 1024 * 1024;

enum Source {
    Package(Package),
    Image(Icon),
}

impl Source {
    fn icons(&self) -> &[Icon] {
        match self {
            Self::Package(package) => &package.icons,
            Self::Image(icon) => std::slice::from_ref(icon),
        }
    }

    fn image(&mut self, index: usize, variant: Variant) -> Result<(String, Vec<u8>), String> {
        match self {
            Self::Package(package) => package.image(index, variant),
            Self::Image(icon) => {
                let path = &icon.id;
                Ok((file_name(path), icon_library::read_image(path)?))
            }
        }
    }

    fn byte_len(&self) -> usize {
        match self {
            Self::Package(package) => package.byte_len,
            Self::Image(_) => 0,
        }
    }
}

type Tile = (usize, usize, Variant);

#[derive(Clone, Copy, PartialEq, Eq)]
enum PickKind {
    Folder,
    Package,
    Images,
}

#[derive(Default)]
pub(crate) struct Library {
    default_folder: Option<PathBuf>,
    folder_packages: Vec<String>,
    folder_error: Option<String>,
    sources: Vec<(String, Result<Source, String>)>,
    thumbnails: HashMap<Tile, Option<TextureHandle>>,
    query: String,
    category: Option<String>,
    variant: Option<Variant>,
    selected_source: Option<String>,
    pick: Option<(PickId, PickKind)>,
}

impl Library {
    pub(crate) fn new(default_folder: Option<PathBuf>, configured: Option<&str>) -> Self {
        let mut library = Self { default_folder, ..Default::default() };
        library.scan_folder(configured);
        library
    }

    /// The folder read while none is chosen.
    pub(crate) fn default_folder(&self) -> Option<&Path> {
        self.default_folder.as_deref()
    }

    /// What the last read of the folder found, in the interface language.
    pub(crate) fn folder_summary(&self) -> String {
        match (&self.folder_error, self.folder_packages.len()) {
            (Some(error), _) => format!("{} {error}", tl!("Der Bibliotheksordner konnte nicht eingelesen werden.")),
            (None, 1) => tl!("1 Paket gefunden").to_owned(),
            (None, count) => format!("{count} {}", tl!("Pakete gefunden")),
        }
    }

    fn folder<'a>(&'a self, configured: Option<&'a str>) -> Option<&'a Path> {
        configured.map(Path::new).or(self.default_folder.as_deref())
    }

    pub(crate) fn scan_folder(&mut self, configured: Option<&str>) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let result = self.folder(configured).map_or_else(
                || Ok(Vec::new()),
                |folder| {
                    if configured.is_none() {
                        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
                    }
                    icon_library::packages_in(folder)
                },
            );
            self.folder_packages.clear();
            self.folder_error = None;
            match result {
                Ok(paths) => self.folder_packages = paths,
                Err(error) => self.folder_error = Some(error),
            }
            self.sources.clear();
            self.thumbnails.clear();
        }
        #[cfg(target_arch = "wasm32")]
        let _ = configured;
    }
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path).to_owned()
}

fn load(path: &str, remaining: usize) -> Result<Source, String> {
    if icon_library::is_package(Path::new(path)) {
        let package = Package::load(path)?;
        return if package.byte_len > remaining {
            Err("Das Speicherlimit für Icon-Pakete ist erreicht.".into())
        } else {
            Ok(Source::Package(package))
        };
    }
    if !icon_library::supported_image(path) {
        return Err("Wähle ein unterstütztes Bild oder ein WCAP-Paket aus.".into());
    }
    if !icon_library::readable_image(path, &icon_library::read_image(path)?) {
        return Err("Das ausgewählte Bild konnte nicht gelesen werden.".into());
    }
    let name = Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or(path).to_owned();
    Ok(Source::Image(Icon {
        id: path.into(),
        category: "Eigene Icons".into(),
        name,
        description: String::new(),
        keywords: String::new(),
        variants: [(Variant::Original, path.into())].into(),
    }))
}

impl SlideApp {
    pub(crate) fn take_icon_library_answer(&mut self) {
        let files = self.host.files();
        let Some((id, kind)) = self.icon_library.pick else { return };
        let Some(answer) = files.take_answer(id) else { return };
        self.icon_library.pick = None;
        if kind == PickKind::Folder
            && let Some(path) = answer.first_path()
        {
            if let Some(path) = path.to_str() {
                self.ui.icon_library_folder = Some(path.to_owned());
                self.icon_library.scan_folder(Some(path));
            } else {
                self.set_status(tl!("Der Ordnerpfad muss Unicode unterstützen."));
            }
            return;
        }
        match answer {
            Picked::Paths(paths) => {
                let mut error = None;
                for path in paths {
                    if self.ui.icon_library_sources.len() >= MAX_SOURCES {
                        error = Some(tl!("Die maximale Anzahl an Quellen ist erreicht.").to_owned());
                        break;
                    }
                    let Some(path) = path.to_str() else { continue };
                    let key = deckcraft_engine::io::same_file_key(path);
                    let Some(path) = key.to_str() else { continue };
                    if self.ui.icon_library_sources.iter().any(|existing| existing == path)
                        || self.icon_library.folder_packages.binary_search_by(|existing| existing.as_str().cmp(path)).is_ok()
                    {
                        continue;
                    }
                    let loaded = self.icon_library.sources.iter().filter_map(|(_, source)| source.as_ref().ok()).map(Source::byte_len).sum::<usize>();
                    match load(path, MAX_LOADED_BYTES.saturating_sub(loaded)) {
                        Ok(source) => {
                            self.ui.icon_library_sources.push(path.to_owned());
                            self.icon_library.sources.push((path.to_owned(), Ok(source)));
                        }
                        Err(e) => error = Some(e),
                    }
                }
                self.set_status(error.unwrap_or_else(|| tl!("Icon-Bibliothek aktualisiert.").to_owned()));
            }
            Picked::Unavailable(e) | Picked::Failed(e) => self.set_status(e),
            _ => {}
        }
    }
}

fn variant_name(variant: Variant) -> &'static str {
    match variant {
        Variant::Color => tl!("Farbig"),
        Variant::BlackWhite => tl!("Schwarz-Weiß"),
        Variant::Outline => tl!("Umriss"),
        Variant::Original => tl!("Original"),
    }
}

/// Asks for the folder of the icon library, starting at `current`.
pub(crate) fn folder_pick_request(current: Option<&Path>) -> PickRequest {
    let request = PickRequest::folder("iconLibraryFolder").title(tl!("Ordner für die Icon-Bibliothek auswählen"));
    match current.filter(|path| path.is_dir()) {
        Some(folder) => request.directory(folder),
        None => request,
    }
}

fn start_pick(app: &mut SlideApp, kind: PickKind) {
    if app.icon_library.pick.is_some() {
        return;
    }
    let folder = app.icon_library.folder(app.ui.icon_library_folder.as_deref()).filter(|path| path.is_dir());
    let request = match kind {
        PickKind::Folder => folder_pick_request(folder),
        PickKind::Package => PickRequest::open("iconPackage").filter("WCAP", &["wcap"]),
        PickKind::Images => PickRequest::open_many("iconImages").filter(tl!("Bilder"), &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"]),
    };
    let request = match folder {
        Some(folder) => request.directory(folder),
        None => request,
    };
    app.icon_library.pick = Some((app.host.files().pick(request), kind));
}

pub(crate) fn show(app: &mut SlideApp, ui: &mut Ui) {
    if cfg!(target_arch = "wasm32") {
        ui.label(tl!("Die lokale Icon-Bibliothek ist in der Desktop-App verfügbar."));
        return;
    }
    app.ui.icon_library_sources.truncate(MAX_SOURCES);
    let paths: Vec<_> = app
        .ui
        .icon_library_sources
        .iter()
        .chain(app.icon_library.folder_packages.iter().filter(|path| !app.ui.icon_library_sources.contains(path)))
        .take(MAX_SOURCES + 1)
        .collect();
    let source_limit = paths.len() > MAX_SOURCES;
    let paths = &paths[..paths.len().min(MAX_SOURCES)];
    if app.icon_library.sources.iter().map(|(path, _)| path).ne(paths.iter().copied()) {
        let mut remaining = MAX_LOADED_BYTES;
        app.icon_library.sources = paths
            .iter()
            .copied()
            .map(|path| {
                let source = load(path, remaining);
                if let Ok(source) = &source {
                    remaining -= source.byte_len();
                }
                (path.clone(), source)
            })
            .collect();
        app.icon_library.thumbnails.clear();
    }
    if app.icon_library.thumbnails.len() > 256 {
        app.icon_library.thumbnails.clear();
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(tl!("WCAP importieren…")).clicked() {
            start_pick(app, PickKind::Package);
        }
        if ui.button(tl!("Bilder hinzufügen…")).clicked() {
            start_pick(app, PickKind::Images);
        }
        if ui.button(tl!("Bibliotheksordner wählen…")).clicked() {
            start_pick(app, PickKind::Folder);
        }
        if app.icon_library.folder(app.ui.icon_library_folder.as_deref()).is_some() && ui.button(tl!("Ordner neu einlesen")).clicked() {
            app.icon_library.scan_folder(app.ui.icon_library_folder.as_deref());
        }
    });
    if let Some(folder) = app.icon_library.folder(app.ui.icon_library_folder.as_deref()) {
        ui.horizontal_wrapped(|ui| {
            let path = folder.to_string_lossy();
            ui.label(path.as_ref());
            if ui.button(tl!("Ordnerpfad kopieren")).clicked() {
                ui.ctx().copy_text(path.into_owned());
            }
        });
    }
    if let Some(error) = &app.icon_library.folder_error {
        ui.label(format!("{} {error}", tl!("Der Bibliotheksordner konnte nicht eingelesen werden.")));
    }
    if source_limit {
        ui.label(tl!("Die maximale Anzahl an Quellen ist erreicht."));
    }
    let library = &mut app.icon_library;
    if library.selected_source.as_ref().is_some_and(|selected| library.sources.iter().all(|(path, _)| path != selected)) {
        library.selected_source = None;
    }
    if library.sources.is_empty() {
        ui.label(tl!("Importiere ein Icon-Paket oder füge eigene Bilder hinzu."));
        return;
    }
    TextField::search(tl!("Icons suchen"), Bind::bound(&mut library.query)).placeholder(tl!("Icons suchen")).sizing(Sizing::FillWidth).show(ui);
    ui.horizontal_wrapped(|ui| {
        ComboBox::from_label(tl!("Bibliothek"))
            .selected_text(library.selected_source.as_deref().map(file_name).unwrap_or_else(|| tl!("Alle Bibliotheken").into()))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut library.selected_source, None, tl!("Alle Bibliotheken"));
                for (path, _) in &library.sources {
                    ui.selectable_value(&mut library.selected_source, Some(path.clone()), file_name(path)).on_hover_text(path);
                }
            });
        if let Some(selected) = &library.selected_source
            && app.ui.icon_library_sources.contains(selected)
            && ui.button(tl!("Aus Bibliothek entfernen")).clicked()
        {
            app.ui.icon_library_sources.retain(|path| path != selected);
            library.selected_source = None;
            library.category = None;
        }
    });
    for (path, source) in &library.sources {
        if let Err(error) = source
            && library.selected_source.as_ref().is_none_or(|selected| selected == path)
        {
            ui.label(format!("{}: {error}", file_name(path)));
        }
    }
    let category_names: BTreeSet<_> = library
        .sources
        .iter()
        .filter(|(path, _)| library.selected_source.as_ref().is_none_or(|p| p == path))
        .filter_map(|(_, source)| source.as_ref().ok())
        .flat_map(Source::icons)
        .map(|icon| icon.category.clone())
        .collect();
    if library.category.as_ref().is_some_and(|category| !category_names.contains(category)) {
        library.category = None;
    }
    ComboBox::from_label(tl!("Kategorie")).selected_text(library.category.as_deref().unwrap_or(tl!("Alle Kategorien"))).show_ui(ui, |ui| {
        ui.selectable_value(&mut library.category, None, tl!("Alle Kategorien"));
        for name in category_names {
            ui.selectable_value(&mut library.category, Some(name.clone()), name);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut library.variant, None, tl!("Alle Varianten"));
        for variant in [Variant::Color, Variant::BlackWhite, Variant::Outline, Variant::Original] {
            ui.selectable_value(&mut library.variant, Some(variant), variant_name(variant));
        }
    });
    ui.separator();

    let query = &library.query;
    let category = &library.category;
    let chosen_variant = library.variant;
    let visible: Vec<Tile> = library
        .sources
        .iter()
        .enumerate()
        .filter(|(_, (path, _))| library.selected_source.as_ref().is_none_or(|p| p == path))
        .filter_map(|(source_index, (_, source))| source.as_ref().ok().map(|s| (source_index, s)))
        .flat_map(|(source_index, source)| {
            source.icons().iter().enumerate().filter_map(move |(icon_index, icon)| {
                if !icon.matches(query) || category.as_ref().is_some_and(|category| category != &icon.category) {
                    return None;
                }
                let variant = chosen_variant.or_else(|| icon.variants.keys().next().copied())?;
                icon.variants.contains_key(&variant).then_some((source_index, icon_index, variant))
            })
        })
        .collect();
    if visible.is_empty() {
        ui.label(tl!("Keine passenden Icons gefunden."));
        return;
    }
    let mut clicked = None;
    let can_insert = app.session.active().is_some();
    let width = ui.available_width();
    ScrollArea::vertical().id_salt("iconLibrary.results").show_rows(ui, 51.0, visible.len(), |ui, rows| {
        for row in rows {
            let tile @ (source_index, icon_index, variant) = visible[row];
            let Ok(source) = &mut library.sources[source_index].1 else { continue };
            let icon = &source.icons()[icon_index];
            let title = icon.name.clone();
            let info = format!("{} · {}\n{}", icon.category, variant_name(variant), icon.description);
            let thumbnail = library.thumbnails.entry(tile).or_insert_with(|| {
                let (_, bytes) = source.image(icon_index, variant).ok()?;
                let small = icon_library::thumbnail(&bytes)?;
                let pixels = egui::ColorImage::from_rgba_unmultiplied([small.width() as usize, small.height() as usize], small.as_raw());
                Some(ui.ctx().load_texture("icon library thumbnail", pixels, egui::TextureOptions::LINEAR))
            });
            let button = if let Some(texture) = thumbnail {
                let image = egui::Image::from_texture(&*texture).max_size(Vec2::splat(40.0));
                egui::Button::image_and_text(image, title)
            } else {
                egui::Button::new(title)
            };
            let answer = ui
                .add_enabled_ui(can_insert, |ui| ui.add_sized([width, 51.0], button.wrap_mode(egui::TextWrapMode::Truncate)))
                .inner
                .on_hover_text(info);
            if answer.clicked() {
                clicked = Some(tile);
            }
        }
    });
    if let Some((source, icon, variant)) = clicked {
        let result = library.sources[source].1.as_mut().map_err(|e| e.clone()).and_then(|source| source.image(icon, variant));
        match result {
            Ok((name, data)) => {
                let _ = app.run("insert.picture", json!({"name": name, "data": deckcraft_engine::cmd::base64_encode(&data)}));
            }
            Err(error) => app.set_status(error),
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn icon_library_finds_packages_copied_into_its_startup_folder() -> Result<(), Box<dyn std::error::Error>> {
        let folder = std::env::temp_dir().join(format!("educraft-icon-autoload-{}", std::process::id()));
        std::fs::create_dir(&folder)?;
        struct TestFolder(PathBuf);
        impl Drop for TestFolder {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let folder = TestFolder(folder);
        let path = folder.0.to_str().ok_or("expected a Unicode temp directory")?;
        let library = Library::new(None, Some(path));
        assert!(library.folder_packages.is_empty());
        std::fs::write(folder.0.join("New collection.WCAP"), [])?;
        std::fs::write(folder.0.join("README.txt"), [])?;
        std::fs::create_dir(folder.0.join("Not an archive.wcap"))?;

        let mut restarted = Library::new(None, Some(path));
        let package_names: Vec<_> = restarted.folder_packages.iter().map(|path| file_name(path)).collect();
        assert_eq!(package_names, ["New collection.WCAP"]);

        std::fs::remove_file(folder.0.join("New collection.WCAP"))?;
        restarted.scan_folder(Some(path));
        assert!(restarted.folder_packages.is_empty());
        Ok(())
    }
}
