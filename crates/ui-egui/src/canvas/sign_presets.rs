//! Presets for sign text: named looks kept in the app settings, so they serve every presentation.

use craft::ui::buttons::{Button, IconButton};
use craft::ui::contract::{Bind, BodyCx, Props as _, Show as _, ShowContainer as _, Sizing, Trigger};
use craft::ui::display::Divider;
use craft::ui::popover::Popover;
use craft::ui::runtime::access::PopupKind;
use craft::ui::text::TextField;
use deckcraft_model::ShapeId;
use egui::{Id, Ui};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::SlideApp;
use crate::icons::Icon;

/// How many presets the settings keep.
const MAX_PRESETS: usize = 100;
const MAX_NAME: usize = 60;
const WIDTH: f32 = 230.0;

/// A named look of sign text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SignPreset {
    /// The name the user gave it.
    pub name: String,
    /// The values, as `signtext.look` returns them.
    pub look: Value,
}

/// Drop what no build could have saved.
pub(crate) fn sanitize(presets: &mut Vec<SignPreset>) {
    presets.retain(|preset| !preset.name.trim().is_empty() && preset.name.chars().count() <= MAX_NAME && preset.look.is_object());
    presets.truncate(MAX_PRESETS);
}

/// `app.signPreset`: `{save: name, id?} | {apply: name, id?} | {remove: name}` → the names of all presets.
pub(crate) fn command(app: &mut SlideApp, p: &Value) -> Result<Value, String> {
    let name = |key: &str| p.get(key).and_then(Value::as_str).map(str::trim);
    let place = |app: &SlideApp, name: &str| app.ui.sign_presets.iter().position(|preset| preset.name == name);
    let known = |app: &SlideApp, name: &str| {
        place(app, name).ok_or_else(|| crate::i18n::fmt(tl!("Es gibt kein Preset „{name}“."), &[("name", name)]).to_string())
    };
    let mut target = json!({});
    if let Some(id) = p.get("id") {
        target["id"] = id.clone();
    }
    if let Some(name) = name("save") {
        if name.is_empty() || name.chars().count() > MAX_NAME {
            return Err(crate::i18n::t_flat("Der Name eines Presets braucht 1 bis 60 Zeichen.").to_string());
        }
        let preset = SignPreset { name: name.to_owned(), look: app.run("signtext.look", target)? };
        match place(app, name) {
            Some(at) => app.ui.sign_presets[at] = preset,
            None if app.ui.sign_presets.len() >= MAX_PRESETS => {
                return Err(crate::i18n::t_flat("Es sind schon 100 Presets gespeichert. Lösche zuerst eines.").to_string());
            }
            None => app.ui.sign_presets.push(preset),
        }
    } else if let Some(name) = name("apply") {
        target["look"] = app.ui.sign_presets[known(app, name)?].look.clone();
        app.run("signtext.applyLook", target)?;
    } else if let Some(name) = name("remove") {
        let at = known(app, name)?;
        app.ui.sign_presets.remove(at);
    }
    Ok(json!(app.ui.sign_presets.iter().map(|preset| &preset.name).collect::<Vec<_>>()))
}

/// The button of the sign tools that opens the presets for `shape`.
pub(super) fn button(app: &mut SlideApp, ui: &mut Ui, shape: ShapeId) {
    let opener = IconButton::new(Icon::SignPreset.id()).label(tl!("Presets für Gebärdentext")).popup(PopupKind::Dialog).show(ui);
    Popover::new(tl!("Presets für Gebärdentext"), Bind::kept()).overlay(|overlay| overlay.opened_by(&opener.response, Trigger::Click)).show(
        ui,
        |ui, cx| {
            list(app, ui, cx, shape);
        },
    );
}

fn list(app: &mut SlideApp, ui: &mut Ui, cx: &mut BodyCx<'_>, shape: ShapeId) {
    ui.set_width(WIDTH);
    let current = app.run("signtext.look", json!({"id": shape})).ok();
    let mut run = None;
    if app.ui.sign_presets.is_empty() {
        ui.add(egui::Label::new(tl!("Noch kein Preset. Gib den jetzigen Werten einen Namen, um sie immer wieder zu verwenden.")).wrap());
    }
    egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
        for (index, preset) in app.ui.sign_presets.iter().enumerate() {
            ui.push_id(index, |ui| {
                let row = egui::vec2(WIDTH, ui.spacing().interact_size.y);
                ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let remove = crate::i18n::fmt(tl!("Preset „{name}“ löschen"), &[("name", &preset.name)]);
                    if IconButton::new(Icon::Close.id()).label(remove).show(ui).clicked() {
                        run = Some(json!({"remove": preset.name}));
                    }
                    // The one the object already has is marked.
                    let same = current.as_ref() == Some(&preset.look);
                    let button = egui::Button::selectable(same, &preset.name).truncate();
                    if ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| ui.add(button)).inner.clicked() {
                        run = Some(json!({"apply": preset.name, "id": shape}));
                        cx.request_close();
                    }
                });
            });
        }
    });
    Divider::horizontal().show(ui);
    let memory = Id::unique("educraft.sign-preset-name");
    let mut name = ui.ctx().data(|data| data.get_temp::<String>(memory)).unwrap_or_default();
    let label = tl!("Name des Presets");
    let typed = TextField::new(label, Bind::bound(&mut name)).placeholder(label).sizing(Sizing::FillWidth).submits().show(ui);
    let known = app.ui.sign_presets.iter().any(|preset| preset.name == name.trim());
    let save = if known { tl!("Preset überschreiben") } else { tl!("Werte als Preset speichern") };
    let pressed = Button::new(save).enabled(!name.trim().is_empty()).show(ui).clicked();
    if (pressed || typed.submitted) && !name.trim().is_empty() {
        run = Some(json!({"save": name, "id": shape}));
    }
    if let Some(params) = run {
        let saved = params.get("save").is_some();
        match app.run("app.signPreset", params) {
            Ok(_) if saved => name.clear(),
            Ok(_) => {}
            Err(error) => app.set_status(error),
        }
    }
    ui.ctx().data_mut(|data| data.insert_temp(memory, name));
}
