//! The app's live preferences transaction and its nested AutoCorrect form.

use craft::behavior::{ColumnKey, ColumnWidth, Validity, keyed};
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, CollectionEvent, ColumnSpec, Entry, Props as _, Show as _, ShowCollection as _, ShowContainer as _};
use craft::ui::dialog::{DialogHost, DialogId, DialogResult, DialogStack, FieldRefusal, StackDialog, dialog_id, serde_fields, set_serde_field};
use craft::ui::form::{FieldDecimals, SliderField, SliderFieldLayout};
use craft::ui::layout_components::Row;
use craft::ui::list::{ListRow, RowEvent, TrailingFace, TrailingPart};
use craft::ui::patterns::form_dialogs::{FormButtons, FormDialog, PathRow};
use craft::ui::patterns::preferences::{
    Closed, GroupSpec, PageSpec, PrefValue, PreferencesDraft, PreferencesLayout, PreferencesMode, PreferencesModel, PreferencesState,
    PreferencesWindow, RowKind, RowSpec,
};
use craft::ui::runtime::env::Message;
use craft::ui::table::Table;
use craft::ui::text::TextField;
use deckcraft_geom::Unit;
use egui::{Context, Ui};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::SlideApp;
use crate::state::Brightness;

/// The page with the folders the app reads from, a group for each kind.
pub(crate) const FOLDERS_PAGE: &str = "folders";

/// The settings restored together when Preferences is cancelled.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PrefDraft {
    dark: bool,
    ui_scale: f64,
    /// The unit shared with the automation preferences writer.
    pub(crate) units: Unit,
    smart_guides: bool,
    snap_to_grid: bool,
    smart_quotes: bool,
    autocorrect: bool,
    author: String,
    ac_two_initials: bool,
    ac_sentence_caps: bool,
    ac_days: bool,
    ac_caps_lock: bool,
    ac_fractions: bool,
    ac_ordinals: bool,
    ac_lists: bool,
    /// Interface language: [`crate::i18n::AUTO`] or a language code. Cancel writes back the saved
    /// value as it was, even a code this build doesn't offer (`UiState::sanitized` keeps it).
    language: String,
    /// The folder with a subfolder for each kind of file; empty while none is chosen.
    home_folder: String,
    sign_library: String,
    picture_library: String,
    sign_alphabet: String,
    /// Empty while the default folder is in use.
    icon_library_folder: String,
}

// One order serves the form, automation and both directions of the flags transaction.
macro_rules! autocorrect_flags {
    ($($field:ident => ($key:literal, $label:literal)),+ $(,)?) => {
        const FLAG_FIELDS: [(&str, &str); 8] = [$(($key, $label)),+];

        impl PrefDraft {
            fn flags(&self) -> [bool; 8] {
                [$(self.$field),+]
            }

            fn set_flags(&mut self, flags: [bool; 8]) {
                let [$($field),+] = flags;
                $(self.$field = $field;)+
            }
        }
    };
}

autocorrect_flags! {
    ac_two_initials => ("acTwoInitials", "Correct TWo INitial CApitals"),
    ac_sentence_caps => ("acSentenceCaps", "Capitalize first letter of sentences"),
    ac_days => ("acDays", "Capitalize names of days"),
    ac_caps_lock => ("acCapsLock", "Correct accidental use of cAPS LOCK key"),
    ac_fractions => ("acFractions", "Replace fractions (1/2) with fraction characters (½)"),
    ac_ordinals => ("acOrdinals", "Ordinals (1st) with superscript"),
    ac_lists => ("acLists", "Automatic bulleted and numbered lists"),
    autocorrect => ("autocorrect", "Replace text as you type"),
}

/// Copies the settings that Preferences owns, excluding immediate replacement-list edits.
pub(crate) fn of(app: &SlideApp) -> PrefDraft {
    let prefs = &app.session.prefs;
    PrefDraft {
        dark: app.ui.brightness == Brightness::Dark,
        ui_scale: f64::from(app.ui.ui_scale),
        units: prefs.units,
        smart_guides: prefs.smart_guides,
        snap_to_grid: prefs.snap_to_grid,
        smart_quotes: prefs.smart_quotes,
        autocorrect: prefs.autocorrect,
        author: prefs.author.clone(),
        ac_two_initials: prefs.ac_two_initials,
        ac_sentence_caps: prefs.ac_sentence_caps,
        ac_days: prefs.ac_days,
        ac_caps_lock: prefs.ac_caps_lock,
        ac_fractions: prefs.ac_fractions,
        ac_ordinals: prefs.ac_ordinals,
        ac_lists: prefs.ac_lists,
        language: app.ui.language.clone(),
        home_folder: app.ui.home_folder.clone().unwrap_or_default(),
        sign_library: app.ui.sign_library.clone().unwrap_or_default(),
        picture_library: app.ui.picture_library.clone().unwrap_or_default(),
        sign_alphabet: app.ui.sign_alphabet.clone(),
        icon_library_folder: app.ui.icon_library_folder.clone().unwrap_or_default(),
    }
}

/// Applies the shared preferences value; persistence belongs to the shell's settings store.
pub(crate) fn write(app: &mut SlideApp, draft: &PrefDraft) {
    if draft.dark != (app.ui.brightness == Brightness::Dark)
        && let Err(error) = app.run("view.dark", json!({ "on": draft.dark }))
    {
        app.set_status(error);
    }
    let scale = draft.ui_scale as f32;
    if app.ui.ui_scale != scale {
        app.ui.ui_scale = scale;
    }
    // Written as it is, like `app.language` does: the row and automation only offer codes this
    // build has, and Cancel restores the saved one even when this build doesn't offer it.
    if app.ui.language != draft.language {
        app.ui.language.clone_from(&draft.language);
    }
    app.ui.home_folder = (!draft.home_folder.is_empty()).then(|| draft.home_folder.clone());
    app.ui.sign_library = (!draft.sign_library.is_empty()).then(|| draft.sign_library.clone());
    app.ui.picture_library = (!draft.picture_library.is_empty()).then(|| draft.picture_library.clone());
    app.ui.sign_alphabet.clone_from(&draft.sign_alphabet);
    let icon_folder = (!draft.icon_library_folder.is_empty()).then(|| draft.icon_library_folder.clone());
    if app.ui.icon_library_folder != icon_folder {
        app.ui.icon_library_folder = icon_folder;
        app.icon_library.scan_folder(app.ui.icon_library_folder.as_deref());
    }
    let prefs = &mut app.session.prefs;
    macro_rules! assign {
        ($($field:ident),+ $(,)?) => {
            $(if prefs.$field != draft.$field {
                prefs.$field = draft.$field;
            })+
        };
    }
    assign!(
        units,
        smart_guides,
        snap_to_grid,
        smart_quotes,
        autocorrect,
        ac_two_initials,
        ac_sentence_caps,
        ac_days,
        ac_caps_lock,
        ac_fractions,
        ac_ordinals,
        ac_lists,
    );
    if prefs.author != draft.author {
        prefs.author.clone_from(&draft.author);
    }
}

struct AutoCorrectForm {
    /// Each opening of the form is its own: the dialog's session open state would keep the last close.
    open: bool,
    flags: [bool; 8],
    from: String,
    to: String,
    entries: Vec<(String, String)>,
}

impl AutoCorrectForm {
    fn new(draft: &PrefDraft, actions: &mut Vec<Value>) -> Self {
        actions.push(json!({}));
        Self { open: true, flags: draft.flags(), from: String::new(), to: String::new(), entries: Vec::new() }
    }

    fn show(&mut self, ui: &mut Ui, actions: &mut Vec<Value>) -> Option<Option<[bool; 8]>> {
        let Self { open, flags, from, to, entries } = self;
        let form = FormDialog::new(tl!("AutoCorrect"), Bind::bound(flags)).opened(Bind::bound(open)).buttons(FormButtons::OkCancel);
        let shown = form.show(ui, |ui, _, flags| {
            for ((_, label), flag) in FLAG_FIELDS.iter().zip(flags.iter_mut()) {
                Checkbox::new(Bind::bound(flag)).label(crate::i18n::t(label)).show(ui);
            }
            Row::new().show(ui, |ui, _| {
                TextField::new(tl!("Replace"), Bind::bound(&mut *from)).show(ui);
                TextField::new(tl!("With"), Bind::bound(&mut *to)).show(ui);
                let add = Button::new(tl!("Add")).enabled(!from.trim().is_empty()).show(ui).clicks;
                if add > 0 {
                    actions.push(json!({ "add": [from.trim(), to] }));
                    from.clear();
                    to.clear();
                }
            });
            let query = from.trim().to_lowercase();
            let visible: Vec<_> = entries.iter().filter(|(key, _)| key.to_lowercase().starts_with(&query)).collect();
            let source = keyed(&visible, |entry| entry.0.clone());
            const FROM: ColumnKey = ColumnKey::new("from");
            const TO: ColumnKey = ColumnKey::new("to");
            let columns = vec![ColumnSpec::new(FROM, tl!("Replace"), ColumnWidth::Content), ColumnSpec::new(TO, tl!("With"), ColumnWidth::fill(1.0))];
            const DELETE: TrailingPart = TrailingPart::new(0);
            // The replacement is the row's label, in the last column, so Delete ends the row after Replace and With.
            let shown = Table::new(tl!("Replacements"), columns).striped(true).max_rows(8).show_items(ui, &source, &mut |key, cx| {
                let replacement = entries.iter().find(|(from, _)| from == key).map(|(_, to)| to.clone()).unwrap_or_default();
                ListRow::new(replacement).cells(cx.cells()).striped(cx.row.striped).cell(FROM, key.clone()).trailing_part(
                    DELETE,
                    TrailingFace::Strong(tl!("Delete").into()),
                    tl!("Delete"),
                )
            });
            for event in shown.events {
                if let CollectionEvent::Item(key, RowEvent::Trailing { part: DELETE, .. }) = event {
                    actions.push(json!({ "remove": key }));
                }
            }
            true
        });
        if let Some(flags) = shown.accepted { Some(Some(flags)) } else { shown.closed.map(|_| None) }
    }
}

/// Preferences › KI-Zugriff: the agent settings, saved apart from the preferences where
/// `deckcraft-cli mcp` reads them (`app.agents`), and the link's state the page shows.
#[cfg(not(target_arch = "wasm32"))]
struct AgentsPart {
    /// The settings as the page edits them.
    draft: craft::automation::agents::AgentSettings,
    /// The settings last applied.
    saved: craft::automation::agents::AgentSettings,
    /// The settings when Preferences opened, which Cancel puts back.
    opening: craft::automation::agents::AgentSettings,
    /// Applied and not yet saved by [`pump`].
    applied: Option<craft::automation::agents::AgentSettings>,
    status: craft::automation::agents::AgentLinkStatus,
    /// Where agents save while no folder is chosen.
    default_folder: String,
}

#[cfg(not(target_arch = "wasm32"))]
impl AgentsPart {
    fn new(
        (settings, status, folder): (
            craft::automation::agents::AgentSettings,
            craft::automation::agents::AgentLinkStatus,
            Option<std::path::PathBuf>,
        ),
    ) -> Self {
        let default_folder = folder.map(|folder| folder.to_string_lossy().into_owned()).unwrap_or_default();
        Self { draft: settings.clone(), saved: settings.clone(), opening: settings, applied: None, status, default_folder }
    }

    /// The page's rows, drawn like those of the folders page.
    fn groups() -> Vec<GroupSpec<'static>> {
        let row = |key, label| RowSpec::new(key, label, RowKind::Custom).keywords("KI MCP Claude Agent Datenschutz AI");
        vec![
            GroupSpec::new(
                Some(tl!("KI-Programme")),
                vec![row("agentAllow", tl!("Zugriff")), row("agentStatus", tl!("Status")), row("agentPrivacy", tl!("Datenschutz"))],
            ),
            GroupSpec::new(Some(tl!("Ordner")), vec![row("agentFolder", tl!("Speicherordner")), row("agentReads", tl!("Lesezugriff"))]),
        ]
    }

    /// Draws row `key`; whether it changed the draft.
    fn row(&mut self, ui: &mut Ui, key: &str) -> bool {
        let before = self.draft.clone();
        let muted = |ui: &mut Ui, text: &str| {
            craft::ui::display::Text::new(text.to_owned()).shade(craft::ui::display::Shade::Muted).show(ui);
        };
        match key {
            "agentAllow" => {
                Checkbox::new(Bind::bound(&mut self.draft.allow_agent_control)).label(tl!("KI-Programme dürfen EduCraft bedienen")).show(ui);
            }
            "agentStatus" => {
                use craft::automation::agents::LinkProblem;
                match &self.status.problem {
                    _ if self.status.launch_flags => muted(ui, tl!("Von den Startoptionen gesteuert")),
                    Some(LinkProblem::NotAllowed) | None if self.status.port.is_none() => muted(ui, tl!("Aus")),
                    Some(problem) => {
                        let words = craft::ui::runtime::env::Env::of(ui).words::<craft::automation::ui::agents::AgentsWords>();
                        craft::ui::display::Text::new(words.problem(problem, "EduCraft")).show(ui);
                    }
                    None => muted(ui, tl!("Bereit, solange EduCraft geöffnet ist")),
                }
            }
            "agentPrivacy" => {
                muted(ui, tl!("Texte auf den Folien gehen an den Anbieter des KI-Programms. Bilder gibt EduCraft nicht weiter, nur ihre Namen."))
            }
            "agentFolder" => {
                let shown = if self.draft.write_root.is_empty() { self.default_folder.clone() } else { self.draft.write_root.clone() };
                let request = craft::host::PickRequest::folder("agentFolder").title(tl!("Speicherordner für KI-Programme auswählen"));
                let start = std::path::Path::new(&shown);
                let request = if start.is_dir() { request.directory(start) } else { request };
                let binding = Bind::given(shown.clone()).check(|value| match normalize_plain_folder(value) {
                    Ok(_) => Validity::Ok,
                    Err(error) => Validity::Refuse(Message::new(error)),
                });
                let row = PathRow::new(tl!("Speicherordner"), binding).pick(request).show(ui);
                if let Some(path) = row.picked.as_ref().or_else(|| row.edit.committed())
                    && *path != shown
                    && let Ok(path) = normalize_plain_folder(path)
                {
                    self.draft.write_root = path.filter(|path| *path != self.default_folder).unwrap_or_default();
                }
            }
            "agentReads" => muted(ui, tl!("Der Speicherordner und die Ordner unter „Verzeichnisse“")),
            _ => {}
        }
        before != self.draft
    }
}

/// What OK hands to [`pump`]: the preferences and, as the dialog leaves the host before `pump`
/// sees it again, the agent settings the KI-Zugriff page holds at that moment.
struct PreferencesOk {
    draft: PrefDraft,
    #[cfg(not(target_arch = "wasm32"))]
    agents: Option<craft::automation::agents::AgentSettings>,
}

/// What a button of the folders page asks of [`pump`], which holds the app.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FolderTask {
    CheckSigns,
    ScanIcons,
}

fn normalize_plain_folder(path: &str) -> Result<Option<String>, String> {
    super::sign_text::normalize_folder(path, "Gib den Pfad zu einem vorhandenen Ordner ein.")
}

fn home_pick_request(path: &str) -> craft::host::PickRequest {
    let request = craft::host::PickRequest::folder("homeFolder").title(tl!("Gemeinsamen Ordner auswählen"));
    let directory = std::path::Path::new(path);
    if directory.is_dir() { request.directory(directory) } else { request }
}

/// Whether the folder holds anything besides the files a file manager leaves in every folder.
fn has_files(folder: &std::path::Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            !name.starts_with('.') && name != "desktop.ini" && name != "thumbs.db"
        })
    })
}

/// The subfolder `name` of `home`, created when missing. `None` keeps `current`: it has files and the
/// subfolder is still empty, so switching would only make them disappear from the app.
fn subfolder(home: &str, name: &str, current: &str) -> Result<Option<String>, String> {
    let folder = std::path::Path::new(home).join(name);
    std::fs::create_dir_all(&folder).map_err(|error| format!("{} {name}: {error}", tl!("Der Unterordner konnte nicht angelegt werden.")))?;
    let keep = !current.is_empty() && has_files(std::path::Path::new(current)) && !has_files(&folder);
    // `home` is a string already, so its subfolder is one too.
    Ok((!keep).then(|| folder.to_string_lossy().into_owned()))
}

struct PreferencesDialog {
    state: PreferencesState,
    draft: PrefDraft,
    saved: PrefDraft,
    applied: Option<PrefDraft>,
    scale_shown: f64,
    autocorrect: Option<AutoCorrectForm>,
    actions: Vec<Value>,
    folder_task: Option<FolderTask>,
    default_icon_folder: String,
    /// What the subfolders of the shared folder could not take over.
    home_note: String,
    /// What the last read of the icon folder found.
    icon_summary: String,
    /// The AI Integrations page, where agents may use the window.
    #[cfg(not(target_arch = "wasm32"))]
    agents: Option<AgentsPart>,
}

impl PreferencesModel for PreferencesDialog {
    fn pages(&self) -> Vec<PageSpec<'_>> {
        let d = &self.draft;
        // The setting's code, or System language for `auto` and a code this build doesn't offer.
        let language = crate::i18n::Lang::from_code(&d.language).map_or(crate::i18n::AUTO, crate::i18n::Lang::code);
        let languages: Vec<Entry<&str>> = std::iter::once(Entry::new(crate::i18n::AUTO, tl!("System language")))
            .chain(crate::i18n::Lang::all().map(|lang| Entry::new(lang.code(), lang.name())))
            .collect();
        let general = GroupSpec::new(
            Some(tl!("General")),
            vec![
                RowSpec::new("dark", tl!("Dark appearance"), RowKind::Bool(d.dark)),
                RowSpec::new("uiScale", tl!("Interface size"), RowKind::Custom),
                RowSpec::new("language", tl!("Interface language"), RowKind::choice(language, languages)),
                RowSpec::new(
                    "units",
                    tl!("Measurement units"),
                    RowKind::choice(
                        match d.units {
                            Unit::Inches => "inches",
                            Unit::Centimeters => "centimeters",
                            Unit::Points => "points",
                            Unit::Pixels => "pixels",
                        },
                        vec![Entry::new("inches", tl!("Inches")), Entry::new("centimeters", tl!("Centimeters"))],
                    ),
                )
                .pills(true),
            ],
        );
        let editing = GroupSpec::new(
            Some(tl!("Editing")),
            vec![
                RowSpec::new("smartGuides", tl!("Show smart guides"), RowKind::Bool(d.smart_guides)),
                RowSpec::new("snapToGrid", tl!("Snap objects to grid"), RowKind::Bool(d.snap_to_grid)),
                RowSpec::new("smartQuotes", tl!("Replace straight quotes with smart quotes"), RowKind::Bool(d.smart_quotes)),
                RowSpec::new("autocorrect", tl!("AutoCorrect as you type"), RowKind::CustomRows).keywords("AutoCorrect Options"),
                RowSpec::new("author", tl!("Your name (comments)"), RowKind::Text(&d.author)),
            ],
        );
        let mut page = PageSpec::new("preferences", tl!("Preferences"), Vec::new()).resettable(false);
        page.groups = vec![general, editing];
        let mut pages = vec![page];
        if !cfg!(target_arch = "wasm32") {
            let mut folders = PageSpec::new(FOLDERS_PAGE, tl!("Verzeichnisse"), Vec::new()).resettable(false);
            folders.groups = vec![
                GroupSpec::new(
                    Some(tl!("Gemeinsamer Ordner")),
                    vec![
                        RowSpec::new("homeFolder", tl!("EduCraft-Ordner"), RowKind::Custom).keywords("Gebärden Icons Bilder Rezept Ordner Pfad"),
                        RowSpec::new("homeApply", tl!("Unterordner"), RowKind::Custom).keywords("Gebärden Icons Bilder übernehmen"),
                    ],
                ),
                GroupSpec::new(
                    Some(tl!("Gebärden")),
                    vec![
                        RowSpec::new("signLibrary", tl!("Gebärdenordner"), RowKind::Custom).keywords("Gebärden Bilder Ordner Pfad"),
                        RowSpec::new("signCheck", tl!("Bilder im Ordner"), RowKind::Custom).keywords("Gebärden Ordner prüfen"),
                        RowSpec::new(
                            "signAlphabet",
                            tl!("Anfangsbuchstaben von Namen"),
                            RowKind::choice(
                                super::sign_text::alphabet(&d.sign_alphabet),
                                vec![Entry::new("pms", tl!("PMS")), Entry::new("fingeralphabet", tl!("Fingeralphabet"))],
                            ),
                        )
                        .pills(true)
                        .keywords("Gebärden Namen Initialen PMS Fingeralphabet"),
                    ],
                ),
                GroupSpec::new(
                    Some(tl!("Icons")),
                    vec![
                        RowSpec::new("iconLibraryFolder", tl!("Icon-Ordner"), RowKind::Custom).keywords("Icon Bibliothek Pakete Ordner Pfad"),
                        RowSpec::new("iconScan", tl!("Pakete im Ordner"), RowKind::Custom).keywords("Icon Ordner neu einlesen"),
                    ],
                ),
                GroupSpec::new(
                    Some(tl!("Bilder")),
                    vec![RowSpec::new("pictureLibrary", tl!("Bilder-Ordner"), RowKind::Custom).keywords("Bilder Rezept Deckblatt Ordner Pfad")],
                ),
            ];
            pages.push(folders);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.agents.is_some() {
            let mut access = PageSpec::new(crate::agents::PAGE, crate::agents::PAGE_TITLE, Vec::new()).resettable(false);
            access.groups = AgentsPart::groups();
            pages.push(access);
        }
        pages
    }

    fn set(&mut self, key: &str, value: PrefValue) {
        let json = match value {
            PrefValue::Bool(value) => json!(value),
            PrefValue::Text(value) | PrefValue::Choice(value) => json!(value),
            PrefValue::Float(value) => json!(value),
            _ => return,
        };
        if set_serde_field(&mut self.draft, key, json).is_ok() && key == "uiScale" {
            self.scale_shown = self.draft.ui_scale;
        }
    }

    fn custom_row(&mut self, ui: &mut Ui, key: &str) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if key.starts_with("agent")
            && let Some(agents) = self.agents.as_mut()
        {
            return agents.row(ui, key);
        }
        match key {
            "homeFolder" => {
                let before = self.draft.home_folder.clone();
                let binding = Bind::given(before.clone()).check(|value| match normalize_plain_folder(value) {
                    Ok(_) => Validity::Ok,
                    Err(error) => Validity::Refuse(Message::new(error)),
                });
                let shown = PathRow::new(tl!("EduCraft-Ordner"), binding).pick(home_pick_request(&before)).show(ui);
                let Some(path) = shown.picked.as_ref().or_else(|| shown.edit.committed()) else { return false };
                match normalize_plain_folder(path) {
                    Ok(path) if path.as_deref().unwrap_or_default() != before => {
                        self.draft.home_folder = path.unwrap_or_default();
                        if let Err(error) = self.use_subfolders() {
                            self.home_note = error;
                        }
                        true
                    }
                    _ => false,
                }
            }
            "homeApply" => {
                let mut changed = false;
                Row::new().show(ui, |ui, _| {
                    if Button::new(tl!("Unterordner verwenden")).enabled(!self.draft.home_folder.is_empty()).show(ui).clicks > 0 {
                        let before = self.draft.clone();
                        if let Err(error) = self.use_subfolders() {
                            self.home_note = error;
                        }
                        changed = before != self.draft;
                    }
                    let note = if self.home_note.is_empty() { tl!("Gebärden, Icons, Bilder").to_owned() } else { self.home_note.clone() };
                    craft::ui::display::Text::new(note).shade(craft::ui::display::Shade::Muted).show(ui);
                });
                changed
            }
            "signLibrary" | "pictureLibrary" => {
                let (folder, label) = if key == "signLibrary" {
                    (&mut self.draft.sign_library, tl!("Gebärdenordner"))
                } else {
                    (&mut self.draft.picture_library, tl!("Bilder-Ordner"))
                };
                let before = folder.clone();
                let binding = Bind::given(before.clone()).check(|value| match super::sign_text::normalize_library_path(value) {
                    Ok(_) => Validity::Ok,
                    Err(error) => Validity::Refuse(Message::new(error)),
                });
                let shown = PathRow::new(label, binding).pick(super::sign_text::library_pick_request(&before)).show(ui);
                if let Some(path) = shown.picked.as_ref().or_else(|| shown.edit.committed())
                    && let Ok(path) = super::sign_text::normalize_library_path(path)
                {
                    *folder = path.unwrap_or_default();
                }
                before != *folder
            }
            "signCheck" => {
                let check = Button::new(tl!("Ordner prüfen")).icon(crate::icons::Icon::Check.id()).enabled(!self.draft.sign_library.is_empty());
                if check.show(ui).clicks > 0 {
                    self.folder_task = Some(FolderTask::CheckSigns);
                }
                false
            }
            "iconScan" => {
                Row::new().show(ui, |ui, _| {
                    if Button::new(tl!("Neu einlesen")).show(ui).clicks > 0 {
                        self.folder_task = Some(FolderTask::ScanIcons);
                    }
                    craft::ui::display::Text::new(self.icon_summary.clone()).shade(craft::ui::display::Shade::Muted).show(ui);
                });
                false
            }
            "iconLibraryFolder" => {
                let before = self.draft.icon_library_folder.clone();
                let folder = if before.is_empty() { self.default_icon_folder.clone() } else { before.clone() };
                let request = crate::panels::icon_library::folder_pick_request(Some(std::path::Path::new(&folder)));
                let binding = Bind::given(folder).check(|value| match normalize_plain_folder(value) {
                    Ok(_) => Validity::Ok,
                    Err(error) => Validity::Refuse(Message::new(error)),
                });
                let shown = PathRow::new(tl!("Icon-Ordner"), binding).pick(request).show(ui);
                if let Some(path) = shown.picked.as_ref().or_else(|| shown.edit.committed())
                    && let Ok(path) = normalize_plain_folder(path)
                {
                    self.draft.icon_library_folder = path.filter(|path| *path != self.default_icon_folder).unwrap_or_default();
                }
                before != self.draft.icon_library_folder
            }
            "uiScale" => {
                let response = SliderField::new(tl!("Interface size"), Bind::bound(&mut self.scale_shown), 0.75..=1.75)
                    .layout(SliderFieldLayout::Inline)
                    .field_decimals(FieldDecimals::Fixed(2))
                    .show(ui);
                // Applying Update would resize the track under the pointer.
                if let Some(value) = response.events.committed() {
                    let changed = self.draft.ui_scale != *value;
                    self.draft.ui_scale = *value;
                    changed
                } else {
                    false
                }
            }
            "autocorrect" => {
                let before = self.draft.autocorrect;
                Row::new().show(ui, |ui, _| {
                    Checkbox::new(Bind::bound(&mut self.draft.autocorrect)).label(tl!("AutoCorrect as you type")).show(ui);
                    if Button::new(tl!("AutoCorrect Options…")).show(ui).clicks > 0 {
                        self.autocorrect = Some(AutoCorrectForm::new(&self.draft, &mut self.actions));
                    }
                });
                before != self.draft.autocorrect
            }
            _ => false,
        }
    }

    fn custom_page(&mut self, _ui: &mut Ui, _page: &str) -> bool {
        false
    }

    fn reset_page(&mut self, _page: &str) {}

    fn nested(&mut self, ui: &mut Ui) {
        let answer = self.autocorrect.as_mut().and_then(|form| form.show(ui, &mut self.actions));
        if let Some(answer) = answer {
            if let Some(flags) = answer {
                self.draft.set_flags(flags);
            }
            self.autocorrect = None;
        }
    }

    fn nested_open(&self) -> bool {
        self.autocorrect.is_some()
    }
}

impl PreferencesDraft for PreferencesDialog {
    fn differs(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.agents.as_ref().is_some_and(|agents| agents.draft != agents.saved) {
            return true;
        }
        self.draft != self.saved
    }

    fn apply(&mut self) -> Result<(), String> {
        self.applied = Some(self.draft.clone());
        self.saved = self.draft.clone();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(agents) = self.agents.as_mut() {
            let edited = agents.draft.clone();
            if edited != agents.saved {
                agents.saved = edited.clone();
                agents.applied = Some(edited);
            }
        }
        Ok(())
    }

    fn cancel(&mut self) {
        self.draft = self.saved.clone();
        self.scale_shown = self.draft.ui_scale;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(agents) = self.agents.as_mut() {
            agents.draft = agents.saved.clone();
        }
    }
}

impl PreferencesDialog {
    /// Points signs, icons and pictures at the subfolders of the shared folder. No file is moved.
    fn use_subfolders(&mut self) -> Result<(), String> {
        self.home_note.clear();
        let home = self.draft.home_folder.clone();
        if home.is_empty() {
            return Ok(());
        }
        let icons = if self.draft.icon_library_folder.is_empty() { &self.default_icon_folder } else { &self.draft.icon_library_folder };
        let signs = subfolder(&home, "Gebärden", &self.draft.sign_library)?;
        let icons = subfolder(&home, "Icons", icons)?;
        let pictures = subfolder(&home, "Bilder", &self.draft.picture_library)?;
        let mut kept = Vec::new();
        for (name, folder, target) in [
            (tl!("Gebärden"), signs, &mut self.draft.sign_library),
            (tl!("Icons"), icons, &mut self.draft.icon_library_folder),
            (tl!("Bilder"), pictures, &mut self.draft.picture_library),
        ] {
            match folder {
                Some(folder) => *target = folder,
                None => kept.push(name),
            }
        }
        if !kept.is_empty() {
            self.home_note = format!("{} {}", tl!("Noch leer, der bisherige Ordner bleibt:"), kept.join(", "));
        }
        Ok(())
    }

    fn ok_result(&self) -> PreferencesOk {
        PreferencesOk {
            draft: self.draft.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            agents: self.agents.as_ref().map(|agents| agents.draft.clone()),
        }
    }
}

impl StackDialog for PreferencesDialog {
    type Result = PreferencesOk;

    fn id(&self) -> DialogId {
        dialog_id("preferences")
    }

    fn key(&self) -> Option<&str> {
        Some("preferences")
    }

    fn show(&mut self, ui: &mut Ui, _stack: &DialogStack) -> Option<DialogResult<Self::Result>> {
        let mut state = std::mem::take(&mut self.state);
        // On macOS Preferences is a window of its own, as in Keynote and PowerPoint; elsewhere it stays a layer over
        // the presentation.
        let mut window = PreferencesWindow::new(Bind::bound(&mut state)).layout(PreferencesLayout::Cards).mode(PreferencesMode::LiveCancel);
        if !cfg!(target_os = "macos") {
            window = window.embedded();
        }
        let output = window.show(ui, self);
        self.state = state;
        match output.closed {
            Some(Closed::Ok) => Some(DialogResult::Ok(self.ok_result())),
            Some(Closed::Cancel) => Some(DialogResult::Cancel),
            _ => None,
        }
    }

    fn confirm(&mut self, _ctx: &Context) -> Option<Self::Result> {
        (!self.nested_open()).then(|| self.ok_result())
    }

    fn take_actions(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.actions)
    }

    fn json_fields(&self) -> Option<Value> {
        let mut draft = self.draft.clone();
        if let Some(form) = &self.autocorrect {
            draft.set_flags(form.flags);
        }
        let mut fields = serde_fields(&draft)?;
        if let Some(form) = &self.autocorrect {
            fields["from"] = json!(form.from);
            fields["to"] = json!(form.to);
        }
        Some(fields)
    }

    fn set_json_field(&mut self, _ctx: &Context, field: &str, value: Value) -> Result<(), String> {
        if let Some(form) = &mut self.autocorrect {
            if let Some(index) = FLAG_FIELDS.iter().position(|(key, _)| *key == field) {
                form.flags[index] = value.as_bool().ok_or_else(|| FieldRefusal::Rejects(&value).message(field))?;
                return Ok(());
            }
            let text = match field {
                "from" => Some(&mut form.from),
                "to" => Some(&mut form.to),
                _ => None,
            };
            if let Some(text) = text {
                *text = value.as_str().ok_or_else(|| FieldRefusal::Rejects(&value).message(field))?.to_owned();
                return Ok(());
            }
        }
        // Only `auto` and the languages this build offers, as `app.language` takes them.
        let value = if field == "language" {
            let code = value.as_str().and_then(crate::i18n::normalize_pref).ok_or_else(|| FieldRefusal::Rejects(&value).message(field))?;
            json!(code)
        } else if field == "signAlphabet" {
            let name = value.as_str().filter(|name| super::sign_text::alphabet(name) == *name).map(str::to_owned);
            json!(name.ok_or_else(|| FieldRefusal::Rejects(&value).message(field))?)
        } else if matches!(field, "signLibrary" | "pictureLibrary") {
            let path = value.as_str().ok_or_else(|| FieldRefusal::Rejects(&value).message(field))?;
            json!(super::sign_text::normalize_library_path(path)?.unwrap_or_default())
        } else if matches!(field, "homeFolder" | "iconLibraryFolder") {
            let path = value.as_str().ok_or_else(|| FieldRefusal::Rejects(&value).message(field))?;
            json!(normalize_plain_folder(path)?.unwrap_or_default())
        } else {
            value
        };
        set_serde_field(&mut self.draft, field, value)?;
        if field == "homeFolder" {
            self.use_subfolders()?;
        }
        if field == "uiScale" {
            self.scale_shown = self.draft.ui_scale;
        }
        // A setting set through automation applies live, as one changed in the window does.
        self.apply()
    }
}

/// Opens Preferences, on the page `params` names, retaining an already-open transaction.
pub(crate) fn open(app: &mut SlideApp, ctx: &Context, host: &mut DialogHost, params: &Value) -> Result<Option<DialogId>, String> {
    pump(app, ctx, host);
    if host.get_mut::<PreferencesDialog>().is_none() {
        let draft = of(app);
        app.dialogs.preferences_opening = Some(draft.clone());
        host.open(PreferencesDialog {
            state: PreferencesState::default(),
            saved: draft.clone(),
            applied: None,
            scale_shown: draft.ui_scale,
            draft,
            autocorrect: None,
            actions: Vec::new(),
            folder_task: None,
            default_icon_folder: app.icon_library.default_folder().map(|path| path.to_string_lossy().into_owned()).unwrap_or_default(),
            home_note: String::new(),
            icon_summary: app.icon_library.folder_summary(),
            #[cfg(not(target_arch = "wasm32"))]
            agents: crate::agents::page_state(app).map(AgentsPart::new),
        });
    }
    if let (Some(page), Some(dialog)) = (params["page"].as_str(), host.get_mut::<PreferencesDialog>()) {
        dialog.state.selected = page.to_owned();
    }
    Ok(Some(dialog_id("preferences")))
}

/// Opens AutoCorrect over the current Preferences draft, creating its parent when needed.
pub(crate) fn open_autocorrect(app: &mut SlideApp, ctx: &Context, host: &mut DialogHost, params: &Value) -> Result<Option<DialogId>, String> {
    let id = open(app, ctx, host, params)?;
    if let Some(dialog) = host.get_mut::<PreferencesDialog>()
        && dialog.autocorrect.is_none()
    {
        dialog.autocorrect = Some(AutoCorrectForm::new(&dialog.draft, &mut dialog.actions));
    }
    pump(app, ctx, host);
    Ok(id)
}

/// Applies live settings and restores opening values for every external or window Cancel path.
pub(crate) fn pump(app: &mut SlideApp, ctx: &Context, host: &mut DialogHost) {
    for action in host.take_actions(dialog_id("preferences")) {
        match app.run("text.autocorrect", action) {
            Ok(reply) => {
                if let Some(form) = host.get_mut::<PreferencesDialog>().and_then(|dialog| dialog.autocorrect.as_mut()) {
                    form.entries = reply.get("entries").cloned().and_then(|entries| serde_json::from_value(entries).ok()).unwrap_or_default();
                }
            }
            Err(error) => app.set_status(error),
        }
    }
    let applied = host.get_mut::<PreferencesDialog>().and_then(|dialog| dialog.applied.take());
    if let Some(draft) = applied {
        write(app, &draft);
    }
    // After the live settings, so a button acts on the folder the page shows.
    let task = host.get_mut::<PreferencesDialog>().and_then(|dialog| dialog.folder_task.take());
    match task {
        Some(FolderTask::CheckSigns) => {
            if let Err(error) = super::sign_library_check::open(app, ctx, host, &Value::Null) {
                app.set_status(error);
            }
        }
        Some(FolderTask::ScanIcons) => app.icon_library.scan_folder(app.ui.icon_library_folder.as_deref()),
        None => {}
    }
    if let Some(dialog) = host.get_mut::<PreferencesDialog>() {
        dialog.icon_summary = app.icon_library.folder_summary();
    }
    #[cfg(not(target_arch = "wasm32"))]
    pump_agents(app, host);
    if let Some(result) = host.take_by_id::<PreferencesDialog>(dialog_id("preferences")) {
        match result {
            DialogResult::Ok(ok) => {
                write(app, &ok.draft);
                app.dialogs.preferences_opening = None;
                #[cfg(not(target_arch = "wasm32"))]
                {
                    // An edit applied in the closing pass never reached `pump_agents`.
                    if let Some(agents) = &ok.agents {
                        save_agents(app, agents);
                    }
                    app.dialogs.agents_opening = None;
                }
            }
            DialogResult::Cancel => {
                if let Some(opening) = app.dialogs.preferences_opening.take() {
                    write(app, &opening);
                }
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(opening) = app.dialogs.agents_opening.take() {
                    save_agents(app, &opening);
                }
            }
            _ => {}
        }
    }
}

/// Saves the agent settings the KI-Zugriff page applied, and shows the link's state as it is
/// now. A refused save (an agent's input clicked it) puts the page back to the saved settings.
#[cfg(not(target_arch = "wasm32"))]
fn pump_agents(app: &mut SlideApp, host: &mut DialogHost) {
    let Some(agents) = host.get_mut::<PreferencesDialog>().and_then(|dialog| dialog.agents.as_mut()) else { return };
    if app.dialogs.agents_opening.is_none() {
        app.dialogs.agents_opening = Some(agents.opening.clone());
    }
    if let Some(applied) = agents.applied.take() {
        save_agents(app, &applied);
    }
    if let Some((settings, status, _)) = crate::agents::page_state(app) {
        if settings != agents.saved {
            agents.saved = settings;
            agents.draft = agents.saved.clone();
        }
        agents.status = status;
    }
}

/// Saves `settings` as the agent settings (`app.agents`), unless they are saved already; a refusal
/// shows in the status bar.
#[cfg(not(target_arch = "wasm32"))]
fn save_agents(app: &mut SlideApp, settings: &craft::automation::agents::AgentSettings) {
    if crate::agents::page_state(app).is_none_or(|(saved, ..)| saved == *settings) {
        return;
    }
    let given = serde_json::to_value(settings).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    if let Err(error) = crate::agents::command(app, &Value::Object(given)) {
        app.set_status(error);
    }
}

// OK takes the dialog off the host before `pump` sees it again, so an agent edit that was not
// applied in an earlier pass reaches the agent settings only through the OK result.
#[cfg(all(test, not(target_arch = "wasm32")))]
mod agents_ok_tests {
    use std::sync::{Arc, Mutex};

    use craft::automation::agents::{AgentSettings, WhenAppClosed};
    use craft::ui::runtime::env::WindowKey;
    use craft::ui::shell::WindowDialogs;
    use serde_json::json;

    use super::PreferencesDialog;
    use crate::test_harness::harness;

    #[test]
    fn ok_saves_the_agent_settings_the_page_holds() {
        let base = std::env::temp_dir().join(format!("dc-ui-prefs-agents-ok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("settings")).unwrap();
        let mut h = harness(deckcraft_engine::Session::with_new(), crate::Services::default());
        let saved = Arc::new(Mutex::new(Vec::<AgentSettings>::new()));
        let into = saved.clone();
        let save: crate::agents::SaveFn = Box::new(move |settings| {
            into.lock().unwrap().push(settings.clone());
            Ok(())
        });
        let agents =
            crate::agents::Agents::new(Some(base.join("settings")), "EduCraft test".into(), AgentSettings::default(), save).with_default_folder(None);
        h.state_mut().with_agents(agents);
        h.run_steps(2);
        h.state_mut().open_dialog("preferences", json!({}));
        h.run_steps(3);

        let ctx = h.ctx.clone();
        let edited = WindowDialogs::of(&ctx, &WindowKey::main()).with(|host| {
            let part = host.get_mut::<PreferencesDialog>().and_then(|dialog| dialog.agents.as_mut()).expect("the KI-Zugriff page is there");
            let mut edited = part.draft.clone();
            edited.when_app_closed = if edited.when_app_closed == WhenAppClosed::Headless { WhenAppClosed::Launch } else { WhenAppClosed::Headless };
            part.draft = edited.clone();
            assert!(host.confirm::<PreferencesDialog>(&ctx), "OK closes the dialog");
            edited
        });
        h.run_steps(1);
        assert_eq!(saved.lock().unwrap().last().map(|s| s.when_app_closed), Some(edited.when_app_closed), "the edit is saved");
        let _ = std::fs::remove_dir_all(&base);
    }
}
