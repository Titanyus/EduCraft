//! The icon library: every package of the library folder with its title, and a search over all of them.
//! A background job reads the packages' metadata into a catalog. A picture is read when its row is on screen or
//! it is inserted.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use craft::behavior::{IconId, keyed};
use craft::host::queue::{JobQueue, Priority};
use craft::host::{Jobs, PickId, PickRequest, Picked, Wake};
use craft::ui::buttons::IconButton;
use craft::ui::contract::{
    ActivateOn, Bind, CollectionEvent, Entry, PopupKind, Props as _, SelectMode, Show as _, ShowCollection as _, ShowContainer as _, Sizing, Trigger,
};
use craft::ui::display::{Shade, Text};
use craft::ui::list::{ThumbAspect, ThumbPoints, ThumbSize};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::pickers::Select;
use craft::ui::primitives::{
    ContentPainterCx, LoadFailure, LoadedPicture, Revision, ThumbPaint, ThumbRender, ThumbRequest, ThumbSource, ThumbnailOptions, Thumbnails,
};
use craft::ui::style::DataColor;
use craft::ui::text::TextField;
use craft::ui::tile_grid::{CaptionPlace, ColumnRule, PictureEdge, Tile, TileGrid};
use deckcraft_engine::icon_library::{self, Icon, Package, Query, Variant};
use egui::{Rect, Ui, Vec2};
use serde_json::json;

use crate::SlideApp;
use crate::icons::Icon as Symbol;

/// How many packages and pictures from outside the library folder can be added.
const MAX_SOURCES: usize = 1024;
/// How many icons one list shows: a longer one makes every frame slow, and the best matches come first.
const MAX_SHOWN: usize = 500;
/// The least width of a tile in points: four fit beside each other in the pane as it opens.
const TILE: u16 = 56;
/// The side of an icon button in points, which is also the height of a row.
const BUTTON: f32 = 24.0;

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
type TileKey = (usize, usize, Variant);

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
    tiles: Vec<TileKey>,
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

impl ThumbSource<TileKey> for IconThumbs<'_> {
    fn revision(&self, _: &TileKey, _: &ThumbRequest) -> Revision {
        Revision::of(&self.catalog)
    }

    fn render(&self, &(source, index, variant): &TileKey, _: &ThumbRequest) -> ThumbRender {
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

fn paint(cx: &ContentPainterCx<'_>, rect: Rect, tile: TileKey, thumbs: &Thumbnails<TileKey>, source: &IconThumbs<'_>) {
    let request = ThumbRequest::for_cell(rect.width().max(rect.height()), cx.pixels_per_point());
    let state = thumbs.state(cx.painter.ctx(), source, &tile, &request, Priority::VISIBLE);
    // Outline pictures are black on transparent: they need the slide's paper in every theme.
    thumbs.paint(cx, rect, &state, &ThumbPaint::default().paper(DataColor::new(egui::Color32::WHITE)));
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
    pick: Option<PickId>,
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
        let Some(id) = self.icon_library.pick else { return };
        let Some(answer) = files.take_answer(id) else { return };
        self.icon_library.pick = None;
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

fn start_pick(app: &mut SlideApp, request: PickRequest) {
    if app.icon_library.pick.is_some() {
        return;
    }
    let folder = app.icon_library.folder(app.ui.icon_library_folder.as_deref()).filter(|path| path.is_dir());
    let request = match folder {
        Some(folder) => request.directory(folder),
        None => request,
    };
    app.icon_library.pick = Some(app.host.files().pick(request));
}

/// The room an icon button takes in a row, with the gap before it.
fn button_room(ui: &Ui) -> f32 {
    BUTTON + ui.spacing().item_spacing.x
}

pub(crate) fn show(app: &mut SlideApp, ui: &mut Ui) {
    if cfg!(target_arch = "wasm32") {
        ui.label(tl!("Die lokale Icon-Bibliothek ist in der Desktop-App verfügbar."));
        return;
    }
    app.ui.icon_library_sources.truncate(MAX_SOURCES);
    app.icon_library.refresh(&app.ui.icon_library_sources);
    ui.horizontal(|ui| {
        let library = &mut app.icon_library;
        let hint = if library.place.is_some() { tl!("In diesem Paket suchen") } else { tl!("In allen Paketen suchen") };
        let width = ui.available_width() - 2.0 * button_room(ui);
        ui.allocate_ui(Vec2::new(width, BUTTON), |ui| {
            TextField::search(hint, Bind::bound(&mut library.query))
                .id_salt("iconLibrary.search")
                .placeholder(hint)
                .sizing(Sizing::FillWidth)
                .show(ui);
        });
        add_menu(app, ui);
        manage_menu(app, ui);
    });
    if let Some(error) = &app.icon_library.folder_error {
        ui.label(format!("{} {error}", tl!("Der Bibliotheksordner konnte nicht eingelesen werden.")));
    }
    let library = &mut app.icon_library;
    if library.is_reading() {
        Text::new(tl!("Icon-Pakete werden eingelesen…")).shade(Shade::Muted).show(ui);
    } else if library.sources.iter().all(|source| source.icons().is_empty()) {
        ui.label(tl!("Füge über das Pluszeichen ein Icon-Paket oder eigene Bilder hinzu."));
    }
    if library.sources.is_empty() {
        return;
    }
    library.find();
    filters(library, ui);
    library.find();
    icons(app, ui);
}

/// The menu behind the plus: what can be added to the library.
fn add_menu(app: &mut SlideApp, ui: &mut Ui) {
    let name = tl!("Hinzufügen");
    let button = IconButton::new(Symbol::Plus.id()).label(name).popup(PopupKind::Menu).show(ui);
    Menu::new(name).opened_by(&button.response, Trigger::Click).show(ui, |ui, _| {
        if MenuItem::new(tl!("Icon-Paket…")).icon(Symbol::IconPackage.id()).show(ui).ran {
            start_pick(app, PickRequest::open("iconPackage").filter("WCAP", &["wcap"]));
        }
        if MenuItem::new(tl!("Eigene Bilder…")).icon(Symbol::Picture.id()).show(ui).ran {
            let types = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"];
            start_pick(app, PickRequest::open_many("iconImages").filter(tl!("Bilder"), &types));
        }
    });
}

/// The menu behind the three dots: what is needed only now and then.
fn manage_menu(app: &mut SlideApp, ui: &mut Ui) {
    let name = tl!("Bibliothek verwalten");
    let button = IconButton::new(Symbol::More.id()).label(name).popup(PopupKind::Menu).show(ui);
    Menu::new(name).opened_by(&button.response, Trigger::Click).show(ui, |ui, _| {
        let folder = app.icon_library.folder(app.ui.icon_library_folder.as_deref()).map(|path| path.to_string_lossy().into_owned());
        let mut settings = MenuItem::new(tl!("Ordner in den Einstellungen ändern…")).icon(Symbol::Folder.id());
        if let Some(folder) = &folder {
            settings = settings.detail(folder.clone());
        }
        if settings.show(ui).ran {
            app.open_dialog("preferences", json!({"page": crate::dialogs::preferences::FOLDERS_PAGE}));
        }
        if MenuItem::new(tl!("Neu einlesen")).icon(Symbol::Refresh.id()).enabled(folder.is_some()).show(ui).ran {
            app.icon_library.scan_folder(app.ui.icon_library_folder.as_deref());
        }
        if MenuItem::new(tl!("Ordnerpfad kopieren")).icon(Symbol::Copy.id()).enabled(folder.is_some()).show(ui).ran {
            ui.ctx().copy_text(folder.unwrap_or_default());
        }
        // A package of the folder leaves the library with its file; only one added by hand can be taken out here.
        let own = match &app.icon_library.place {
            Some(Place::Package(path)) if app.ui.icon_library_sources.contains(path) => Some(path.clone()),
            _ => None,
        };
        if MenuItem::new(tl!("Gewähltes Paket entfernen")).icon(IconId::new("trash")).enabled(own.is_some()).show(ui).ran
            && let Some(own) = own
        {
            app.ui.icon_library_sources.retain(|path| *path != own);
        }
        notices(&app.icon_library.sources, &mut app.ui.icon_library_sources, ui);
    });
}

/// A submenu with the packages that show no icons, and why. One that was added by hand can be removed there.
fn notices(sources: &[Source], own_sources: &mut Vec<String>, ui: &mut Ui) {
    let failed: Vec<_> = sources.iter().filter_map(|source| Some((&source.path, source.content.as_ref().err()?))).collect();
    let empty: Vec<_> =
        sources.iter().filter_map(|source| Some((&source.path, source.package()?))).filter(|(_, package)| package.icons.is_empty()).collect();
    let count = failed.len() + empty.len();
    if count == 0 {
        return;
    }
    let label = crate::i18n::fmt(tl!("Hinweise zu Paketen ({count})"), &[("count", &count.to_string())]);
    Menu::submenu_row(ui, label, |ui, _| {
        let mut row = |ui: &mut Ui, path: &String, name: &str, detail: &str| {
            let own = own_sources.contains(path);
            let label = if own { crate::i18n::fmt(tl!("{name} entfernen"), &[("name", name)]) } else { name.to_owned() };
            if ui.push_id(path, |ui| MenuItem::new(label.replace('&', "&&")).detail(detail.to_owned()).enabled(own).show(ui).ran).inner {
                own_sources.retain(|existing| existing != path);
            }
        };
        for (path, error) in &failed {
            row(ui, path, &file_name(path), error);
        }
        for (path, package) in &empty {
            row(ui, path, &package.title, tl!("Enthält keine Icons, zum Beispiel nur Schriften oder Geschichten"));
        }
    });
}

/// The row under the search: package, category and look of the icons.
fn filters(library: &mut Library, ui: &mut Ui) {
    let mut packages: Vec<_> = library
        .sources
        .iter()
        .filter_map(|source| Some((source, source.package()?)))
        .filter(|(_, package)| !package.icons.is_empty())
        .map(|(source, package)| (Some(Place::Package(source.path.clone())), package.title.clone(), package.icons.len()))
        .collect();
    packages.sort_by_cached_key(|(_, title, _)| title.to_lowercase());
    let own = library.sources.iter().filter(|source| Place::OwnImages.holds(source)).count();
    if own > 0 {
        packages.insert(0, (Some(Place::OwnImages), tl!("Eigene Bilder").to_owned(), own));
    }
    let total = packages.iter().map(|(.., count)| count).sum();
    packages.insert(0, (None, tl!("Alle Pakete").to_owned(), total));
    let entry = |(place, title, _): &(Option<Place>, String, usize)| {
        let entry = Entry::new(place.clone(), title.clone());
        if place.is_none() { entry.closed_label(tl!("Paket")) } else { entry }
    };
    let places: Vec<_> = packages.iter().map(entry).collect();
    let mut categories = vec![Entry::new(None, tl!("Alle Kategorien")).closed_label(tl!("Kategorie"))];
    categories.extend(library.found.categories.iter().map(|name| Entry::new(Some(name.clone()), name.clone())));

    ui.horizontal(|ui| {
        let size = Vec2::new((ui.available_width() - 3.0 * button_room(ui) - ui.spacing().item_spacing.x) / 2.0, BUTTON);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let list_width = ui.available_width();
        let place = ui.allocate_ui_with_layout(size, layout, |ui| {
            Select::new(tl!("Paket"), Bind::given(library.place.clone()), &places)
                .searchable()
                .search_label(tl!("Paket suchen"))
                .list_width(list_width)
                .decorate(|place, row| match packages.iter().find(|(existing, ..)| existing == place) {
                    Some((.., count)) => row.trailing(count.to_string()),
                    None => row,
                })
                .sizing(Sizing::FillWidth)
                .show(ui)
        });
        if let Some(place) = place.inner.events.committed() {
            library.open(place.clone());
        }
        let category = ui.allocate_ui_with_layout(size, layout, |ui| {
            Select::new(tl!("Kategorie"), Bind::given(library.category.clone()), &categories)
                .searchable()
                .search_label(tl!("Kategorie suchen"))
                .list_width(list_width)
                .enabled(categories.len() > 2 || library.category.is_some())
                .sizing(Sizing::FillWidth)
                .show(ui)
        });
        if let Some(category) = category.inner.events.committed() {
            library.category.clone_from(category);
        }
        for (variant, symbol) in
            [(Variant::Color, Symbol::VariantColor), (Variant::BlackWhite, Symbol::VariantBlackWhite), (Variant::Outline, Symbol::VariantOutline)]
        {
            let on = library.variant == Some(variant);
            if IconButton::new(symbol.id()).label(variant_name(variant)).selected(on).show(ui).clicked() {
                library.variant = (!on).then_some(variant);
            }
        }
    });
    ui.separator();
}

/// The icons the filters leave. A click inserts one.
fn icons(app: &mut SlideApp, ui: &mut Ui) {
    let library = &app.icon_library;
    let (tiles, sources) = (&library.found.tiles, &library.sources);
    if tiles.is_empty() {
        if sources.iter().any(|source| !source.icons().is_empty()) {
            ui.label(tl!("Keine passenden Icons gefunden."));
        }
        return;
    }
    let tiles = if tiles.len() > MAX_SHOWN {
        let text = tl!("Die ersten {shown} von {count} Icons. Mit einem Suchwort findest du die übrigen.");
        let text = crate::i18n::fmt(text, &[("shown", &MAX_SHOWN.to_string()), ("count", &tiles.len().to_string())]);
        Text::new(text).shade(Shade::Muted).show(ui);
        &tiles[..MAX_SHOWN]
    } else {
        tiles.as_slice()
    };
    if library.place == Some(Place::OwnImages) {
        Text::new(tl!("Rechtsklick auf ein Bild: aus der Bibliothek entfernen.")).shade(Shade::Muted).show(ui);
    }

    let thumbs = Thumbnails::in_context(ui.ctx(), "educraft.icons", ThumbnailOptions::new());
    let pictures = IconThumbs { catalog: library.shown, sources };
    let source = keyed(tiles, |tile| *tile).with_text(|&(source, icon, _)| Cow::Owned(sources[source].icons()[icon].name.clone()));
    let shown = TileGrid::<TileKey>::new(tl!("Icons"))
        .column_rule(ColumnRule::FillRow)
        .thumb_size(ThumbSize::Custom(ThumbPoints::new(TILE)))
        .caption(CaptionPlace::Below)
        .picture_edge(PictureEdge::Framed)
        .select(SelectMode::None)
        .activate(ActivateOn::Click)
        .sizing(Sizing::Fill)
        .show_items(ui, &source, &mut |&tile, _| {
            let (source, icon, variant) = tile;
            let icon = &sources[source].icons()[icon];
            let title = sources[source].package().map_or("", |package| package.title.as_str());
            let info = [icon.name.as_str(), title, &icon.category, variant_name(variant), &icon.description];
            let info: Vec<_> = info.into_iter().filter(|line| !line.is_empty()).collect();
            let (thumbs, pictures) = (&thumbs, &pictures);
            Tile::new(icon.name.clone()).tooltip(info.join("\n")).thumb(ThumbAspect::SQUARE, move |cx, rect| paint(cx, rect, tile, thumbs, pictures))
        });
    if let Some(request) = &shown.response.menu
        && let Some(source) = sources.get(request.key.0)
        && Place::OwnImages.holds(source)
    {
        Menu::context(tl!("Eigenes Bild"), &shown.response.response).show(ui, |ui, _| {
            if MenuItem::new(tl!("Aus Bibliothek entfernen")).icon(IconId::new("trash")).show(ui).ran {
                app.ui.icon_library_sources.retain(|path| *path != source.path);
            }
        });
    }
    let mut result = None;
    for event in shown.response.events {
        if let CollectionEvent::Activate((source, icon, variant)) = event {
            result = Some(sources[source].image(icon, variant));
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
        let icon = |h: &egui_kittest::Harness<'static, SlideApp>, name: &str| h.query_by_role_and_label(Role::ListItem, name).is_some();
        assert!(icon(&h, "Igel") && icon(&h, "Rose"), "all packages show together");
        let window = h.ctx.content_rect();
        for name in ["Bibliothek verwalten", "Umriss"] {
            assert!(window.contains_rect(h.get_by_label(name).rect()), "{name} fits in the pane as it opens");
        }

        h.get_by_role_and_label(Role::ComboBox, "Paket").click();
        h.run_steps(3);
        assert!(h.query_by_role_and_label(Role::ListBoxOption, "Schriften").is_none(), "a package without icons is not on offer");
        h.get_by_role_and_label(Role::ListBoxOption, "Wald").click();
        h.run_steps(5);
        assert!(icon(&h, "Igel") && icon(&h, "Eiche") && !icon(&h, "Rose"));
        let shapes = |h: &egui_kittest::Harness<'static, SlideApp>| h.state().session.active().map(|doc| doc.shapes().len());
        let before = shapes(&h);
        h.get_by_role_and_label(Role::ListItem, "Igel").click();
        h.run_steps(3);
        assert!(shapes(&h) > before, "a click inserts the picture");

        h.state_mut().icon_library.open(None);
        h.state_mut().icon_library.query = "igel".into();
        h.run_steps(3);
        assert!(icon(&h, "Igel") && icon(&h, "Igelhaus") && !icon(&h, "Rose"));

        // The packages hold coloured pictures only; a second click on the filter shows them again.
        h.get_by_label("Umriss").click();
        h.run_steps(3);
        assert!(!icon(&h, "Igel"));
        h.get_by_label("Umriss").click();
        h.run_steps(3);
        assert!(icon(&h, "Igel"));

        h.get_by_label("Bibliothek verwalten").click();
        h.run_steps(3);
        assert!(h.query_by_label("Hinweise zu Paketen (1)").is_some(), "the package without icons is named there");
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

    #[test]
    fn an_own_picture_leaves_the_library_through_its_menu() -> Result<(), Box<dyn std::error::Error>> {
        let folder = TestFolder::new("own-icon")?;
        let picture = folder.0.join("Laterne.png");
        std::fs::write(&picture, deckcraft_render::Image { width: 2, height: 2, pixels: [19, 50, 182, 255].repeat(4) }.to_png())?;
        let mut h = harness_for(&folder.0);
        h.state_mut().ui.icon_library_sources.push(picture.to_str().ok_or("expected a Unicode temp directory")?.to_owned());
        for _ in 0..500 {
            h.run_steps(1);
            if !h.state().icon_library.is_reading() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.run_steps(3);
        h.get_by_role_and_label(Role::ListItem, "Laterne").click_secondary();
        h.run_steps(5);
        h.get_by_label("Aus Bibliothek entfernen").click();
        h.run_steps(5);
        assert!(h.state().ui.icon_library_sources.is_empty());
        assert!(picture.exists(), "the file itself stays");
        Ok(())
    }
}
