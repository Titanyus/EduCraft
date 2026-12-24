//! The icon library: every package of the library folder with its title, and a search over all of them.
//! A background job reads the packages' metadata into a catalog. A picture is read when its row is on screen or
//! it is inserted.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use craft::behavior::keyed;
use craft::host::queue::{JobQueue, Priority};
use craft::host::{Jobs, PickId, PickRequest, Picked, Wake};
use craft::ui::buttons::Button;
use craft::ui::contract::{ActivateOn, Bind, CollectionEvent, Props as _, SelectMode, Show as _, ShowCollection as _, Sizing};
use craft::ui::display::{Shade, Text};
use craft::ui::list::{List, ListRow, RowEvent, ThumbSize, TrailingFace, TrailingPart};
use craft::ui::primitives::{
    ContentPainterCx, LoadFailure, LoadedPicture, Revision, ThumbPaint, ThumbRender, ThumbRequest, ThumbSource, ThumbnailOptions, Thumbnails,
};
use craft::ui::style::DataColor;
use craft::ui::text::TextField;
use deckcraft_engine::icon_library::{self, Icon, Package, Query, Variant};
use egui::{ComboBox, Rect, Ui};
use serde_json::json;

use crate::SlideApp;

/// How many packages and pictures from outside the library folder can be added.
const MAX_SOURCES: usize = 1024;
/// How many icons one list shows: a longer one makes every frame slow, and the best matches come first.
const MAX_SHOWN: usize = 500;

enum Content {
    Package(Package),
    Image(Icon),
}

/// A package or a picture of the user's own.
struct Source {
    path: String,
    content: Result<Content, String>,
}

impl Source {
    fn load(path: String) -> Self {
        Self { content: load(&path), path }
    }

    fn icons(&self) -> &[Icon] {
        match &self.content {
            Ok(Content::Package(package)) => &package.icons,
            Ok(Content::Image(icon)) => std::slice::from_ref(icon),
            Err(_) => &[],
        }
    }

    fn package(&self) -> Option<&Package> {
        match &self.content {
            Ok(Content::Package(package)) => Some(package),
            _ => None,
        }
    }

    fn image(&self, index: usize, variant: Variant) -> Result<(String, Vec<u8>), String> {
        match &self.content {
            Ok(Content::Package(package)) => package.image(index, variant),
            Ok(Content::Image(_)) => Ok((file_name(&self.path), icon_library::read_image(&self.path)?)),
            Err(error) => Err(error.clone()),
        }
    }
}

/// What the panel shows the icons of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Place {
    Package(String),
    OwnImages,
}

impl Place {
    fn holds(&self, source: &Source) -> bool {
        match self {
            Self::Package(path) => *path == source.path,
            Self::OwnImages => matches!(source.content, Ok(Content::Image(_))),
        }
    }
}

/// An icon in one variant: its source, its index there and the variant.
type Tile = (usize, usize, Variant);

#[derive(Clone, Default, PartialEq)]
struct Filter {
    catalog: u64,
    query: String,
    place: Option<Place>,
    category: Option<String>,
    variant: Option<Variant>,
}

/// The icons a filter leaves, kept until the filter changes.
#[derive(Default)]
struct Found {
    filter: Filter,
    tiles: Vec<Tile>,
    categories: BTreeSet<String>,
}

impl Found {
    fn new(filter: Filter, sources: &[Source]) -> Self {
        let query = Query::new(&filter.query);
        let mut categories = BTreeSet::new();
        let mut ranked = Vec::new();
        for (at, source) in sources.iter().enumerate().filter(|(_, source)| filter.place.as_ref().is_none_or(|place| place.holds(source))) {
            for (index, icon) in source.icons().iter().enumerate() {
                let Some(rank) = query.rank(icon) else { continue };
                if !categories.contains(&icon.category) {
                    categories.insert(icon.category.clone());
                }
                if filter.category.as_ref().is_some_and(|category| *category != icon.category) {
                    continue;
                }
                let variant = filter.variant.or_else(|| icon.variants.keys().next().copied());
                if let Some(variant) = variant.filter(|variant| icon.variants.contains_key(variant)) {
                    ranked.push((rank, (at, index, variant)));
                }
            }
        }
        if !query.is_empty() {
            ranked.sort_by_key(|(rank, _)| *rank);
        }
        Self { filter, tiles: ranked.into_iter().map(|(_, tile)| tile).collect(), categories }
    }
}

struct IconThumbs<'a> {
    catalog: u64,
    sources: &'a [Source],
}

impl ThumbSource<Tile> for IconThumbs<'_> {
    fn revision(&self, _: &Tile, _: &ThumbRequest) -> Revision {
        Revision::of(&self.catalog)
    }

    fn render(&self, &(source, index, variant): &Tile, _: &ThumbRequest) -> ThumbRender {
        let Some(source) = self.sources.get(source) else { return ThumbRender::Blank };
        let Some(entry) = source.icons().get(index).and_then(|icon| icon.variants.get(&variant)).cloned() else { return ThumbRender::Blank };
        let package = source.package().map(|_| source.path.clone());
        ThumbRender::Later(Box::new(move |cancel| {
            if cancel.is_cancelled() {
                return Ok(LoadedPicture::Blank);
            }
            let small = match package {
                Some(package) => icon_library::package_thumbnail(&package, &entry).ok(),
                None => icon_library::read_image(&entry).ok().and_then(|bytes| icon_library::thumbnail(&bytes)),
            }
            .ok_or(LoadFailure::Unreadable)?;
            let size = [small.width() as usize, small.height() as usize];
            Ok(LoadedPicture::Image(egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw())))
        }))
    }
}

fn paint(cx: &ContentPainterCx<'_>, rect: Rect, tile: Tile, thumbs: &Thumbnails<Tile>, source: &IconThumbs<'_>) {
    let request = ThumbRequest::for_cell(rect.width().max(rect.height()), cx.pixels_per_point());
    let state = thumbs.state(cx.painter.ctx(), source, &tile, &request, Priority::VISIBLE);
    // Outline pictures are black on transparent: they need the slide's paper in every theme.
    thumbs.paint(cx, rect, &state, &ThumbPaint::default().paper(DataColor::new(egui::Color32::WHITE)));
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PickKind {
    Folder,
    Package,
    Images,
}

pub(crate) struct Library {
    default_folder: Option<PathBuf>,
    folder_packages: Vec<String>,
    folder_error: Option<String>,
    sources: Vec<Source>,
    /// The number of the catalog in `sources`, and of the one asked for last with its paths.
    shown: u64,
    asked: u64,
    asked_paths: Vec<String>,
    reading: JobQueue<u64, Vec<Source>>,
    found: Found,
    query: String,
    category: Option<String>,
    variant: Option<Variant>,
    place: Option<Place>,
    pick: Option<(PickId, PickKind)>,
}

impl Library {
    pub(crate) fn new(default_folder: Option<PathBuf>, configured: Option<&str>, jobs: Arc<dyn Jobs>, wake: Wake) -> Self {
        let mut library = Self {
            default_folder,
            folder_packages: Vec::new(),
            folder_error: None,
            sources: Vec::new(),
            shown: 0,
            asked: 0,
            asked_paths: Vec::new(),
            reading: JobQueue::new(jobs, wake, Default::default()),
            found: Found::default(),
            query: String::new(),
            category: None,
            variant: None,
            place: None,
            pick: None,
        };
        library.scan_folder(configured);
        library
    }

    /// Reads the metadata of `paths` in the background when they changed, and takes a catalog that is ready.
    fn refresh(&mut self, own: &[String]) {
        let folder = self.folder_packages.iter().filter(|path| !own.contains(path));
        if !own.iter().chain(folder.clone()).eq(&self.asked_paths) {
            self.asked_paths = own.iter().chain(folder).cloned().collect();
            self.asked += 1;
            let paths = self.asked_paths.clone();
            self.reading.submit(self.asked, Priority::VISIBLE, move |_| paths.into_iter().map(Source::load).collect());
        }
        while let Some(done) = self.reading.try_recv() {
            if done.key == self.asked {
                self.sources = done.result;
                self.shown = done.key;
                if self.place.as_ref().is_some_and(|place| !self.sources.iter().any(|source| place.holds(source))) {
                    self.open(None);
                }
            }
        }
    }

    fn is_reading(&self) -> bool {
        self.shown != self.asked
    }

    fn open(&mut self, place: Option<Place>) {
        self.place = place;
        self.category = None;
    }

    /// Brings the icons the filters leave up to date.
    fn find(&mut self) {
        let mut filter = Filter {
            catalog: self.shown,
            query: self.query.clone(),
            place: self.place.clone(),
            category: self.category.clone(),
            variant: self.variant,
        };
        if filter == self.found.filter {
            return;
        }
        self.found = Found::new(filter.clone(), &self.sources);
        if self.category.as_ref().is_some_and(|category| !self.found.categories.contains(category)) {
            self.category = None;
            filter.category = None;
            self.found = Found::new(filter, &self.sources);
        }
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
            // A replaced package keeps its path, so everything is read again.
            self.asked_paths.clear();
        }
        #[cfg(target_arch = "wasm32")]
        let _ = configured;
    }
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path).to_owned()
}

fn load(path: &str) -> Result<Content, String> {
    if icon_library::is_package(Path::new(path)) {
        return Package::load(path).map(Content::Package);
    }
    if !icon_library::supported_image(path) {
        return Err("Wähle ein unterstütztes Bild oder ein WCAP-Paket aus.".into());
    }
    if !icon_library::readable_image(path, &icon_library::read_image(path)?) {
        return Err("Das ausgewählte Bild konnte nicht gelesen werden.".into());
    }
    Ok(Content::Image(Icon::from_image(path, "Eigene Icons")))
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
                    match load(path) {
                        Ok(Content::Package(package)) if package.icons.is_empty() => {
                            error = Some(tl!("Das WCAP-Paket enthält keine unterstützten Icons.").to_owned());
                        }
                        Ok(_) => self.ui.icon_library_sources.push(path.to_owned()),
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
    app.icon_library.refresh(&app.ui.icon_library_sources);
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
    let library = &mut app.icon_library;
    if library.is_reading() {
        Text::new(tl!("Icon-Pakete werden eingelesen…")).shade(Shade::Muted).show(ui);
    } else if library.sources.is_empty() {
        ui.label(tl!("Importiere ein Icon-Paket oder füge eigene Bilder hinzu."));
    }
    if library.sources.is_empty() {
        return;
    }
    let hint = if library.place.is_some() { tl!("In diesem Paket suchen") } else { tl!("In allen Paketen suchen") };
    TextField::search(hint, Bind::bound(&mut library.query)).id_salt("iconLibrary.search").placeholder(hint).sizing(Sizing::FillWidth).show(ui);
    if library.place.is_none() && Query::new(&library.query).is_empty() {
        packages(library, &mut app.ui.icon_library_sources, ui);
    } else {
        icons(app, ui);
    }
}

/// The list of all packages. A click opens one.
fn packages(library: &mut Library, own_sources: &mut Vec<String>, ui: &mut Ui) {
    let own_images = library.sources.iter().filter(|source| Place::OwnImages.holds(source)).count();
    let own = (own_images > 0).then(|| (Place::OwnImages, tl!("Eigene Bilder").to_owned(), own_images));
    let mut rows: Vec<_> = library
        .sources
        .iter()
        .filter_map(|source| Some((source, source.package()?)))
        .filter(|(_, package)| !package.icons.is_empty())
        .map(|(source, package)| (Place::Package(source.path.clone()), package.title.clone(), package.icons.len()))
        .collect();
    rows.sort_by_cached_key(|(_, title, _)| title.to_lowercase());
    let rows: Vec<_> = own.into_iter().chain(rows).collect();
    for source in &library.sources {
        if let Err(error) = &source.content {
            ui.label(format!("{}: {error}", file_name(&source.path)));
            if own_sources.contains(&source.path) && ui.push_id(&source.path, |ui| ui.button(tl!("Aus Bibliothek entfernen"))).inner.clicked() {
                own_sources.retain(|path| *path != source.path);
            }
        }
    }
    let without: Vec<_> =
        library.sources.iter().filter_map(Source::package).filter(|package| package.icons.is_empty()).map(|package| package.title.as_str()).collect();
    if !without.is_empty() {
        let text = crate::i18n::fmt(
            tl!("Pakete ohne Icons, zum Beispiel mit Schriften oder Geschichten: {count}"),
            &[("count", &without.len().to_string())],
        );
        Text::new(text).shade(Shade::Muted).show(ui).on_hover_text(without.join("\n"));
    }
    let source = keyed(&rows, |row| row.0.clone()).with_text(|row| Cow::Borrowed(row.1.as_str()));
    let shown = List::<Place>::new(tl!("Icon-Pakete"))
        .select(SelectMode::None)
        .activate(ActivateOn::Click)
        .natural_height(true)
        .sizing(Sizing::Fill)
        .show_items(ui, &source, &mut |_, item| {
            let (place, title, count) = &rows[item.at];
            let row = ListRow::new(title.clone()).trailing(count.to_string());
            match place {
                Place::Package(path) => row.tooltip(format!("{title}\n{}", file_name(path))),
                Place::OwnImages => row,
            }
        });
    for event in shown.events {
        if let CollectionEvent::Activate(place) = event {
            library.open(Some(place));
        }
    }
}

/// The icons of the open package, or of all packages that match the search. A click inserts one.
fn icons(app: &mut SlideApp, ui: &mut Ui) {
    let library = &mut app.icon_library;
    if let Some(place) = library.place.clone() {
        let title = match &place {
            Place::OwnImages => tl!("Eigene Bilder").to_owned(),
            Place::Package(path) => {
                let package = library.sources.iter().find(|source| source.path == *path).and_then(Source::package);
                package.map_or_else(|| file_name(path), |package| package.title.clone())
            }
        };
        if Button::new(tl!("Alle Pakete anzeigen")).show(ui).clicked() {
            library.open(None);
            library.query.clear();
            return;
        }
        ui.strong(title);
        if let Place::Package(path) = &place
            && app.ui.icon_library_sources.contains(path)
            && ui.button(tl!("Aus Bibliothek entfernen")).clicked()
        {
            app.ui.icon_library_sources.retain(|existing| existing != path);
            library.open(None);
            return;
        }
    }
    library.find();
    if library.found.categories.len() > 1 || library.category.is_some() {
        ComboBox::from_label(tl!("Kategorie")).selected_text(library.category.as_deref().unwrap_or(tl!("Alle Kategorien"))).show_ui(ui, |ui| {
            ui.selectable_value(&mut library.category, None, tl!("Alle Kategorien"));
            for name in &library.found.categories {
                ui.selectable_value(&mut library.category, Some(name.clone()), name);
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut library.variant, None, tl!("Alle Varianten"));
        for variant in [Variant::Color, Variant::BlackWhite, Variant::Outline, Variant::Original] {
            ui.selectable_value(&mut library.variant, Some(variant), variant_name(variant));
        }
    });
    library.find();
    let (tiles, sources) = (&library.found.tiles, &library.sources);
    if tiles.is_empty() {
        ui.label(tl!("Keine passenden Icons gefunden."));
        return;
    }
    Text::new(crate::i18n::fmt(tl!("Gefundene Icons: {count}"), &[("count", &tiles.len().to_string())])).shade(Shade::Muted).show(ui);
    let tiles = if tiles.len() > MAX_SHOWN {
        let text = tl!("Angezeigt werden die ersten {count}. Mit weiteren Suchwörtern findest du die übrigen.");
        Text::new(crate::i18n::fmt(text, &[("count", &MAX_SHOWN.to_string())])).shade(Shade::Muted).show(ui);
        &tiles[..MAX_SHOWN]
    } else {
        tiles.as_slice()
    };

    const REMOVE: TrailingPart = TrailingPart::new(0);
    let thumbs = Thumbnails::in_context(ui.ctx(), "educraft.icons", ThumbnailOptions::new());
    let pictures = IconThumbs { catalog: library.shown, sources };
    let everywhere = library.place.is_none();
    let source = keyed(tiles, |tile| *tile).with_text(|&(source, icon, _)| Cow::Owned(sources[source].icons()[icon].name.clone()));
    let shown = List::<Tile>::new(tl!("Icons"))
        .select(SelectMode::None)
        .activate(ActivateOn::Click)
        .natural_height(true)
        .sizing(Sizing::Fill)
        .show_items(ui, &source, &mut |&tile, _| {
            let (source, icon, variant) = tile;
            let icon = &sources[source].icons()[icon];
            let title = sources[source].package().map_or("", |package| package.title.as_str());
            let info = [icon.name.as_str(), title, &icon.category, variant_name(variant), &icon.description];
            let info: Vec<_> = info.into_iter().filter(|line| !line.is_empty()).collect();
            let (thumbs, pictures) = (&thumbs, &pictures);
            let mut row = ListRow::new(icon.name.clone())
                .tooltip(info.join("\n"))
                .thumb(ThumbSize::Large, move |cx, rect| paint(cx, rect, tile, thumbs, pictures));
            if everywhere && !title.is_empty() {
                row = row.optional(title.to_owned());
            }
            if library.place == Some(Place::OwnImages) {
                row = row.trailing_part(REMOVE, TrailingFace::Strong(tl!("Entfernen").into()), tl!("Aus Bibliothek entfernen"));
            }
            row
        });
    let mut result = None;
    for event in shown.events {
        match event {
            CollectionEvent::Activate((source, icon, variant)) => result = Some(sources[source].image(icon, variant)),
            CollectionEvent::Item((source, ..), RowEvent::Trailing { part: REMOVE, .. }) => {
                app.ui.icon_library_sources.retain(|path| *path != sources[source].path);
            }
            _ => {}
        }
    }
    drop(source);
    match result {
        Some(_) if app.session.active().is_none() => app.set_status(tl!("Öffne zuerst eine Präsentation.")),
        Some(Ok((name, data))) => {
            let _ = app.run("insert.picture", json!({"name": name, "data": deckcraft_engine::cmd::base64_encode(&data)}));
        }
        Some(Err(error)) => app.set_status(error),
        None => {}
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use std::io::Write;

    struct TestFolder(PathBuf);

    impl TestFolder {
        fn new(name: &str) -> std::io::Result<Self> {
            let folder = std::env::temp_dir().join(format!("educraft-{name}-{}", std::process::id()));
            std::fs::create_dir(&folder)?;
            Ok(Self(folder))
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn harness_for(folder: &Path) -> egui_kittest::Harness<'static, SlideApp> {
        let mut h = crate::test_harness::harness(deckcraft_engine::Session::with_new(), crate::Services::default());
        let folder = folder.to_str().map(str::to_owned);
        h.state_mut().icon_library.scan_folder(folder.as_deref());
        h.state_mut().ui.icon_library_folder = folder;
        h.state_mut().ui.pane = Some("icons".into());
        for _ in 0..500 {
            h.run_steps(1);
            if !h.state().icon_library.is_reading() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run_steps(3);
        h
    }

    #[test]
    fn a_package_shows_only_its_icons_and_the_search_covers_all_packages() -> Result<(), Box<dyn std::error::Error>> {
        let folder = TestFolder::new("icon-packages")?;
        let png = deckcraft_render::Image { width: 2, height: 2, pixels: [19, 50, 182, 255].repeat(4) }.to_png();
        for (id, title, icons) in [("1", "Wald", &["Igel", "Eiche"][..]), ("2", "Garten", &["Igelhaus", "Rose"]), ("3", "Schriften", &[])] {
            let mut archive = zip::ZipWriter::new(std::fs::File::create(folder.0.join(format!("{id}.wcap")))?);
            let options = zip::write::SimpleFileOptions::default();
            archive.start_file("asset.xml", options)?;
            write!(archive, r#"<assetPackage><description langCode="de"><shortTitle>{title}</shortTitle></description></assetPackage>"#)?;
            for icon in icons {
                archive.start_file(format!("resources/Bilder/colored/{icon}.png"), options)?;
                archive.write_all(&png)?;
            }
            archive.finish()?;
        }
        let mut h = harness_for(&folder.0);
        let row = |h: &egui_kittest::Harness<'static, SlideApp>, name: &str| h.query_by_role_and_label(Role::ListItem, name).is_some();
        assert!(row(&h, "Wald") && row(&h, "Garten"));
        assert!(!row(&h, "Schriften"), "a package without icons is not on offer");
        assert!(!row(&h, "Igel"), "no icons before a package is chosen");

        h.get_by_role_and_label(Role::ListItem, "Wald").click();
        h.run_steps(3);
        assert!(row(&h, "Igel") && row(&h, "Eiche") && !row(&h, "Rose"));
        let shapes = |h: &egui_kittest::Harness<'static, SlideApp>| h.state().session.active().map(|doc| doc.shapes().len());
        let before = shapes(&h);
        h.get_by_role_and_label(Role::ListItem, "Igel").click();
        h.run_steps(3);
        assert!(shapes(&h) > before, "a click inserts the picture");

        h.get_by_label("Alle Pakete anzeigen").click();
        h.run_steps(3);
        assert!(row(&h, "Garten"));
        h.state_mut().icon_library.query = "igel".into();
        h.run_steps(3);
        assert!(row(&h, "Igel") && row(&h, "Igelhaus") && !row(&h, "Rose"));
        Ok(())
    }

    #[test]
    fn icon_library_finds_packages_copied_into_its_startup_folder() -> Result<(), Box<dyn std::error::Error>> {
        let folder = TestFolder::new("icon-autoload")?;
        let path = folder.0.to_str().ok_or("expected a Unicode temp directory")?;
        let library = Library::new(None, Some(path), Arc::new(craft::host::InlineJobs), Wake::new(|| {}));
        assert!(library.folder_packages.is_empty());
        std::fs::write(folder.0.join("New collection.WCAP"), [])?;
        std::fs::write(folder.0.join("README.txt"), [])?;
        std::fs::create_dir(folder.0.join("Not an archive.wcap"))?;

        let mut restarted = Library::new(None, Some(path), Arc::new(craft::host::InlineJobs), Wake::new(|| {}));
        let package_names: Vec<_> = restarted.folder_packages.iter().map(|path| file_name(path)).collect();
        assert_eq!(package_names, ["New collection.WCAP"]);

        std::fs::remove_file(folder.0.join("New collection.WCAP"))?;
        restarted.scan_folder(Some(path));
        assert!(restarted.folder_packages.is_empty());
        Ok(())
    }
}
