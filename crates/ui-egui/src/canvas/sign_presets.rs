//! Templates (Vorlagen) for sign text: named looks kept in the app settings, so they serve every
//! presentation. One of them can have a star: new sign objects start with it.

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
const WIDTH: f32 = 250.0;

/// A named look of sign text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SignPreset {
    /// The name the user gave it.
    pub name: String,
    /// The values, as `signtext.look` returns them.
    pub look: Value,
    /// New sign objects get this look. At most one preset has the star.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub starred: bool,
}

/// Drop what no build could have saved.
pub(crate) fn sanitize(presets: &mut Vec<SignPreset>) {
    presets.retain(|preset| !preset.name.trim().is_empty() && preset.name.chars().count() <= MAX_NAME && preset.look.is_object());
    presets.truncate(MAX_PRESETS);
    let first = presets.iter().position(|preset| preset.starred);
    star(presets, first);
}

fn star(presets: &mut [SignPreset], place: Option<usize>) {
    for (index, preset) in presets.iter_mut().enumerate() {
        preset.starred = place == Some(index);
    }
}

/// `params` of command `id` with the look of the starred preset, if that command makes a sign
/// object and got no look of its own.
pub(crate) fn with_starred(presets: &[SignPreset], id: &str, mut params: Value) -> Value {
    if !matches!(id, "signtext.create" | "signtext.convert" | "signtable.create" | "signcover.create") || params.get("look").is_some() {
        return params;
    }
    // A look this build cannot read must not keep new objects from being made.
    let Some(preset) = presets.iter().find(|preset| preset.starred && deckcraft_engine::cmd::is_look(&preset.look)) else { return params };
    if params.is_null() {
        params = json!({});
    }
    if let Some(params) = params.as_object_mut() {
        params.insert("look".into(), preset.look.clone());
    }
    params
}

/// `app.signPreset`: `{save: name, id?} | {apply: name, id?} | {star: name or null} | {remove: name}` →
/// `{names, starred}`. Saving under a known name updates that preset, which keeps its star.
pub(crate) fn command(app: &mut SlideApp, p: &Value) -> Result<Value, String> {
    let name = |key: &str| p.get(key).and_then(Value::as_str).map(str::trim);
    let place = |app: &SlideApp, name: &str| app.ui.sign_presets.iter().position(|preset| preset.name == name);
    let known = |app: &SlideApp, name: &str| {
        place(app, name).ok_or_else(|| crate::i18n::fmt(tl!("Es gibt keine Vorlage „{name}“."), &[("name", name)]).to_string())
    };
    let mut target = json!({});
    if let Some(id) = p.get("id") {
        target["id"] = id.clone();
    }
    if let Some(name) = name("save") {
        if name.is_empty() || name.chars().count() > MAX_NAME {
            return Err(crate::i18n::t_flat("Der Name einer Vorlage braucht 1 bis 60 Zeichen.").to_string());
        }
        let look = app.run("signtext.look", target)?;
        match place(app, name) {
            Some(at) => app.ui.sign_presets[at].look = look,
            None if app.ui.sign_presets.len() >= MAX_PRESETS => {
                return Err(crate::i18n::t_flat("Es sind schon 100 Vorlagen gespeichert. Lösche zuerst eine.").to_string());
            }
            None => app.ui.sign_presets.push(SignPreset { name: name.to_owned(), look, starred: false }),
        }
    } else if let Some(name) = name("apply") {
        target["look"] = app.ui.sign_presets[known(app, name)?].look.clone();
        app.run("signtext.applyLook", target)?;
    } else if let Some(name) = name("star") {
        let at = known(app, name)?;
        star(&mut app.ui.sign_presets, Some(at));
    } else if p.get("star").is_some_and(Value::is_null) {
        star(&mut app.ui.sign_presets, None);
    } else if let Some(name) = name("remove") {
        let at = known(app, name)?;
        app.ui.sign_presets.remove(at);
    }
    let presets = &app.ui.sign_presets;
    let starred = presets.iter().find(|preset| preset.starred).map(|preset| &preset.name);
    Ok(json!({"names": presets.iter().map(|preset| &preset.name).collect::<Vec<_>>(), "starred": starred}))
}

/// The button of the sign tools that opens the presets for `shape`.
pub(super) fn button(app: &mut SlideApp, ui: &mut Ui, shape: ShapeId) {
    let opener = IconButton::new(Icon::SignPreset.id()).label(tl!("Vorlagen für Gebärdentext")).popup(PopupKind::Dialog).show(ui);
    Popover::new(tl!("Vorlagen für Gebärdentext"), Bind::kept()).overlay(|overlay| overlay.opened_by(&opener.response, Trigger::Click)).show(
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
    let mut updated = None;
    if app.ui.sign_presets.is_empty() {
        ui.add(egui::Label::new(tl!("Noch keine Vorlage. Gib den jetzigen Werten einen Namen, um sie immer wieder zu verwenden.")).wrap());
    }
    egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
        for (index, preset) in app.ui.sign_presets.iter().enumerate() {
            ui.push_id(index, |ui| {
                let row = egui::vec2(WIDTH, ui.spacing().interact_size.y);
                ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    // The one the object already has is marked.
                    let same = current.as_ref() == Some(&preset.look);
                    let remove = crate::i18n::fmt(tl!("Vorlage „{name}“ löschen"), &[("name", &preset.name)]);
                    if IconButton::new(Icon::Close.id()).label(remove).show(ui).clicked() {
                        run = Some(json!({"remove": preset.name}));
                    }
                    let update = crate::i18n::fmt(tl!("„{name}“ mit den Werten dieses Objekts aktualisieren"), &[("name", &preset.name)]);
                    if IconButton::new(Icon::Refresh.id()).label(update).enabled(!same && current.is_some()).show(ui).clicked() {
                        run = Some(json!({"save": preset.name, "id": shape}));
                        updated = Some(preset.name.clone());
                    }
                    let button = egui::Button::selectable(same, &preset.name).truncate();
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let star = crate::i18n::fmt(tl!("„{name}“ für neue Gebärdenobjekte verwenden"), &[("name", &preset.name)]);
                        let icon = if preset.starred { Icon::Star } else { Icon::StarOutline };
                        if IconButton::new(icon.id()).label(star).selected(preset.starred).show(ui).clicked() {
                            run = Some(json!({"star": (!preset.starred).then_some(&preset.name)}));
                        }
                        if ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| ui.add(button)).inner.clicked() {
                            run = Some(json!({"apply": preset.name, "id": shape}));
                            cx.request_close();
                        }
                    });
                });
            });
        }
    });
    Divider::horizontal().show(ui);
    let memory = Id::unique("educraft.sign-preset-name");
    let mut name = ui.ctx().data(|data| data.get_temp::<String>(memory)).unwrap_or_default();
    let label = tl!("Name der Vorlage");
    let typed = TextField::new(label, Bind::bound(&mut name)).placeholder(label).sizing(Sizing::FillWidth).submits().show(ui);
    let known = app.ui.sign_presets.iter().any(|preset| preset.name == name.trim());
    let save = if known { tl!("Vorlage aktualisieren") } else { tl!("Werte als Vorlage speichern") };
    let pressed = Button::new(save).enabled(!name.trim().is_empty()).show(ui).clicked();
    if (pressed || typed.submitted) && !name.trim().is_empty() {
        run = Some(json!({"save": name, "id": shape}));
    }
    if let Some(params) = run {
        let saved = params.get("save").is_some() && updated.is_none();
        match app.run("app.signPreset", params) {
            Ok(_) if saved => name.clear(),
            Ok(_) => {
                if let Some(name) = updated {
                    app.set_status(crate::i18n::fmt(tl!("Vorlage „{name}“ hat jetzt die Werte dieses Objekts."), &[("name", &name)]).to_string());
                }
            }
            Err(error) => app.set_status(error),
        }
    }
    ui.ctx().data_mut(|data| data.insert_temp(memory, name));
}
