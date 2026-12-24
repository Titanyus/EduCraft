//! The overview of the school's own choices of a sign for a word.

use craft::ui::buttons::IconButton;
use craft::ui::contract::{Bind, Props as _, Show as _, Sizing};
use craft::ui::dialog::{DialogHost, DialogId, DialogResult, DialogStack, StackDialog, dialog_id};
use craft::ui::patterns::form_dialogs::{FormButtons, FormDialog};
use craft::ui::text::TextField;
use egui::{Context, Role, Ui, Vec2, WidgetInfo};
use serde_json::{Value, json};

use crate::SlideApp;
use crate::canvas::sign_tools::{Choice, Search, choices, update_search};
use crate::icons::Icon;

const WIDTH: f32 = 440.0;
const WORD_WIDTH: f32 = 130.0;

struct Entry {
    word: String,
    sign: Choice,
}

/// The word being entered or given another picture.
#[derive(Default)]
struct Edit {
    /// The word as the list has it; `None` for a new one.
    old: Option<String>,
    word: String,
    search: Search,
}

/// What the window asks of [`pump`], which holds the app.
enum Task {
    Save { old: Option<String>, word: String, key: String },
    Remove(String),
}

#[derive(Default)]
struct SignExceptions {
    entries: Vec<Entry>,
    filter: String,
    edit: Option<Edit>,
    task: Option<Task>,
    error: Option<String>,
}

fn search_field(ui: &mut Ui, name: &'static str, text: &mut String, width: f32) -> bool {
    let before = text.clone();
    ui.allocate_ui(Vec2::new(width, ui.spacing().interact_size.y), |ui| {
        TextField::search(name, Bind::bound(text)).placeholder(name).sizing(Sizing::FillWidth).show(ui);
    });
    *text != before
}

fn picture(ui: &mut Ui, sign: &Choice, size: f32) -> egui::Response {
    let button = match &sign.preview {
        Some(preview) => egui::Button::image(egui::Image::from_texture(preview).max_size(Vec2::splat(size))),
        None => egui::Button::new("–"),
    };
    // Room for the button's padding: a wider button would shift what follows to the left.
    let padding = ui.spacing().button_padding * 2.0;
    ui.add_sized(Vec2::splat(size) + padding, button)
}

impl SignExceptions {
    fn edit_part(&mut self, ui: &mut Ui) {
        let Some(edit) = &mut self.edit else { return };
        let mut cancel = false;
        ui.horizontal(|ui| {
            let name = tl!("Wort");
            ui.allocate_ui(Vec2::new(WORD_WIDTH, ui.spacing().interact_size.y), |ui| {
                TextField::new(name, Bind::bound(&mut edit.word)).placeholder(name).sizing(Sizing::FillWidth).show(ui);
            });
            ui.label("→");
            let width = ui.available_width() - 36.0;
            if search_field(ui, tl!("Gebärde suchen"), &mut edit.search.query, width) {
                edit.search.typed = ui.input(|input| input.time);
            }
            cancel = IconButton::new(Icon::Close.id()).label(tl!("Eingabe abbrechen")).show(ui).clicked();
        });
        if edit.search.hits.is_empty() {
            ui.weak(tl!("Tippe das Wort und suche dann die passende Gebärde. Ein Klick auf das Bild speichert."));
        }
        ui.horizontal(|ui| {
            for hit in &edit.search.hits {
                ui.vertical(|ui| {
                    ui.set_width(96.0);
                    let response = picture(ui, hit, 80.0);
                    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &hit.name));
                    if response.clicked() {
                        self.task = Some(Task::Save { old: edit.old.clone(), word: edit.word.clone(), key: hit.key.clone() });
                    }
                    ui.add(egui::Label::new(&hit.name).truncate());
                });
            }
        });
        if cancel {
            self.edit = None;
            self.error = None;
        }
    }

    fn list_part(&mut self, ui: &mut Ui) {
        let wanted = self.filter.trim().to_lowercase();
        let fits = |entry: &&Entry| entry.word.to_lowercase().contains(&wanted) || entry.sign.name.to_lowercase().contains(&wanted);
        let mut change = None;
        egui::ScrollArea::vertical().max_height(330.0).auto_shrink([false, true]).show(ui, |ui| {
            if self.entries.is_empty() {
                ui.label(tl!("Noch keine Ausnahmen. Lege hier eine an oder klicke im Gebärdentext auf ein Wort und dort auf die Pinnadel."));
            }
            for entry in self.entries.iter().filter(fits) {
                let Entry { word, sign } = entry;
                ui.separator();
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(Vec2::new(WORD_WIDTH, 40.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(WORD_WIDTH);
                        ui.add(egui::Label::new(egui::RichText::new(word).strong()).truncate());
                    });
                    ui.label("→");
                    let response = picture(ui, sign, 36.0).on_hover_text(tl!("Andere Gebärde wählen"));
                    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{word}: {}", tl!("Andere Gebärde wählen"))));
                    if response.clicked() {
                        change = Some(word.clone());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = format!("{word}: {}", tl!("Zuordnung löschen"));
                        if IconButton::new(Icon::Close.id()).label(label).show(ui).clicked() {
                            self.task = Some(Task::Remove(word.clone()));
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let missing = format!("{} ({})", sign.name, tl!("Bild fehlt"));
                            ui.add(egui::Label::new(if sign.preview.is_some() { &sign.name } else { &missing }).truncate());
                        });
                    });
                });
            }
        });
        if let Some(word) = change {
            self.edit = Some(Edit { old: Some(word.clone()), word, search: Search::default() });
        }
    }
}

impl StackDialog for SignExceptions {
    type Result = ();

    fn id(&self) -> DialogId {
        dialog_id("signExceptions")
    }

    fn key(&self) -> Option<&str> {
        Some("signExceptions")
    }

    fn show(&mut self, ui: &mut Ui, _: &DialogStack) -> Option<DialogResult<()>> {
        let shown = FormDialog::<bool>::own(tl!("Eigene Zuordnungen")).buttons(FormButtons::Close).show(ui, |ui, _, _| {
            ui.set_width(WIDTH);
            if self.edit.is_some() {
                self.edit_part(ui);
            } else {
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 36.0;
                    search_field(ui, tl!("Wort oder Gebärde suchen"), &mut self.filter, width);
                    if IconButton::new(Icon::Plus.id()).label(tl!("Neue Zuordnung")).show(ui).clicked() {
                        self.edit = Some(Edit::default());
                    }
                });
            }
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            self.list_part(ui);
            true
        });
        shown.closed.map(|_| DialogResult::Ok(()))
    }
}

fn entries(app: &mut SlideApp, ctx: &Context) -> Result<Vec<Entry>, String> {
    let params = app.with_sign_library(json!({})).ok_or_else(|| crate::i18n::t_flat("Wähle zuerst einen Gebärdenordner aus."))?;
    let found = app.session.execute("signtext.exceptions", &params).map_err(|e| e.to_string())?;
    let words = found["exceptions"].as_array().into_iter().flatten().filter_map(|entry| entry["word"].as_str());
    Ok(words.zip(choices(ctx, &found["exceptions"])).map(|(word, sign)| Entry { word: word.to_owned(), sign }).collect())
}

pub(crate) fn open(app: &mut SlideApp, ctx: &Context, host: &mut DialogHost, _params: &Value) -> Result<Option<DialogId>, String> {
    let entries = entries(app, ctx)?;
    Ok(Some(host.open(SignExceptions { entries, ..Default::default() })))
}

fn carry_out(app: &mut SlideApp, task: &Task) -> Result<(), String> {
    let mut run = |command: &str, params: Value| {
        let params = app.with_sign_library(params).ok_or_else(|| crate::i18n::t_flat("Wähle zuerst einen Gebärdenordner aus."))?;
        app.session.execute(command, &params).map_err(|e| e.to_string())
    };
    match task {
        Task::Remove(word) => run("signtext.removeException", json!({"word": word})).map(|_| ()),
        Task::Save { old, word, key } => {
            let unchanged = old.as_ref() == Some(word);
            let saved = run("signtext.setException", json!({"word": word, "key": key, "exact": unchanged}))?;
            // The saved base form may be the old word again: `freuen` changed to `freut`.
            let same = |old: &&String| saved["word"].as_str().is_some_and(|saved| saved.to_lowercase() == old.to_lowercase());
            match old.as_ref().filter(|old| !same(old)) {
                Some(old) => run("signtext.removeException", json!({"word": old})).map(|_| ()),
                None => Ok(()),
            }
        }
    }
}

pub(crate) fn pump(app: &mut SlideApp, ctx: &Context, host: &mut DialogHost) {
    if let Some(dialog) = host.get_mut::<SignExceptions>() {
        if let Some(edit) = &mut dialog.edit {
            update_search(app, ctx, &mut edit.search, SlideApp::with_sign_library);
        }
        if let Some(task) = dialog.task.take() {
            match carry_out(app, &task).and_then(|()| entries(app, ctx)) {
                Ok(entries) => {
                    dialog.entries = entries;
                    dialog.error = None;
                    if matches!(task, Task::Save { .. }) {
                        dialog.edit = None;
                    }
                }
                Err(error) => dialog.error = Some(error),
            }
            ctx.request_repaint();
        }
    }
    let _ = host.take::<SignExceptions>();
}
