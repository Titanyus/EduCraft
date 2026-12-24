use craft::host::{PickRequest, Picked};
use craft::ui::contract::Bind;
use craft::ui::dialog::DialogHost;
use craft::ui::patterns::form_dialogs::{DialogFields, HostedParamDialog, Param, ParamDialog, ParamKind, ParamLayout, ParamResult};
use craft::ui::runtime::env::Label;
use craft::ui::runtime::requests::PathKind;
use deckcraft_model::ShapeId;
use egui::Context;
use serde_json::{Value, json};

use crate::SlideApp;

pub(crate) fn open(app: &SlideApp, ctx: &Context, params: &Value) -> HostedParamDialog {
    let id = params["shapeId"].as_u64().and_then(|n| u32::try_from(n).ok()).map(ShapeId);
    let st = app.session.active();
    let sign = st.and_then(|st| st.shape(id?)).and_then(|sh| sh.sign_text.as_ref());
    let mut fields = DialogFields::new();
    if let Some(id) = id {
        fields.set("id", id.0.to_string());
    }
    fields.set("text", sign.map(|s| s.text.clone()).unwrap_or_default());
    fields.set("width", sign.map(|s| s.width).unwrap_or(360.0));
    fields.set("framed", sign.is_some_and(|s| s.framed));
    let mut images = vec![(String::new(), Label::from(tl!("Kein Bild")))];
    if let Some(st) = st {
        images.extend(
            st.doc
                .media
                .iter()
                .filter(|m| m.link.is_none() && m.content_type.starts_with("image/"))
                .map(|m| (m.id.0.to_string(), format!("{} ({})", m.name, m.id.0).into())),
        );
    }
    HostedParamDialog::new(ctx, "signText", fields, move |fields| {
        let rows = vec![
            Param::new("text", tl!("Text"), ParamKind::text("")).multiline(6).full_width(),
            Param::new("width", tl!("Breite (pt)"), ParamKind::number(Some(60.0), Some(4000.0), 360.0, 1.0, 1)),
            Param::new("framed", tl!("Rahmen anzeigen"), ParamKind::bool(false)),
            Param::new("phrase", tl!("Wort oder Wortgruppe für das Bild"), ParamKind::text("")).full_width(),
            Param::new("image", tl!("Eingebettetes Gebärdenbild"), ParamKind::choice(images.clone(), Some(String::new()))),
        ];
        let title = if id.is_some() { tl!("Gebärdentext bearbeiten") } else { tl!("Gebärdentext einfügen") };
        ParamDialog::new("signText", title, rows).values(Bind::bound(fields)).layout(ParamLayout::Document)
    })
}

pub(crate) fn finish(app: &mut SlideApp, result: &ParamResult, _host: &mut DialogHost) -> Result<(), String> {
    let fields = &result.fields;
    let id = fields.text("id").and_then(|s| s.parse::<u32>().ok()).map(ShapeId);
    let width = fields.number("width").unwrap_or(360.0);
    let mut params = json!({"text": fields.text("text").unwrap_or_default(), "framed": fields.bool("framed").unwrap_or(false)});
    if let Some(media) = fields.text("image").and_then(|s| s.parse::<u32>().ok()) {
        params["assign"] = json!({"phrase": fields.text("phrase").unwrap_or_default(), "media": media});
    }
    if let Some(id) = id {
        let sign = app
            .session
            .active()
            .and_then(|st| st.shape(id))
            .and_then(|sh| sh.sign_text.as_ref())
            .ok_or_else(|| "Das Gebärdenobjekt ist nicht mehr auf der Folie.".to_string())?;
        if params["text"].as_str() != Some(&sign.text)
            && let Some(folder) = app.ui.sign_library.as_deref().filter(|folder| std::path::Path::new(folder).is_dir())
        {
            params["library"] = json!(folder);
            params["alphabet"] = json!(alphabet(&app.ui.sign_alphabet));
        }
        if sign.width != width {
            params["width"] = json!(width);
        }
        params["id"] = json!(id);
        app.run("signtext.set", params).map(|_| ())
    } else {
        params["width"] = json!(width);
        app.run("signtext.create", params).map(|_| ())
    }
}

/// A saved alphabet name this build knows; anything else is the default.
pub(crate) fn alphabet(name: &str) -> &'static str {
    if name == "fingeralphabet" { "fingeralphabet" } else { "pms" }
}

impl SlideApp {
    pub(crate) fn convert_sign_text(&mut self, id: ShapeId, path: &str) -> Result<Value, String> {
        let result = self.run("signtext.convert", json!({"id": id, "library": path, "alphabet": alphabet(&self.ui.sign_alphabet)}))?;
        let spans = result["unresolved"].as_array().map(Vec::as_slice).unwrap_or_default();
        if spans.iter().any(|span| span["ambiguous"] == true) {
            self.set_status(crate::i18n::t_flat(
                "Für einige Wörter passen mehrere Gebärden. Sie tragen ein Fragezeichen; klicke darauf, um zu wählen.",
            ));
        } else if !spans.is_empty() {
            self.set_status(crate::i18n::t_flat("Für einige Wörter fehlt eine Gebärde. Sie bleiben als Text stehen."));
        }
        Ok(result)
    }

    /// `params` with the chosen sign folder and alphabet; `None` while no folder is chosen.
    pub(crate) fn with_sign_library(&self, mut params: Value) -> Option<Value> {
        params["library"] = json!(self.ui.sign_library.as_ref()?);
        params["alphabet"] = json!(alphabet(&self.ui.sign_alphabet));
        Some(params)
    }
}

pub(crate) fn library_open(app: &SlideApp, ctx: &Context, params: &Value) -> HostedParamDialog {
    let mut fields = DialogFields::new();
    if let Some(id) = params["shapeId"].as_u64() {
        fields.set("shapeId", id.to_string());
    }
    fields.set("path", app.ui.sign_library.clone().unwrap_or_default());
    let can_pick = app.host.files().can_pick();
    HostedParamDialog::new(ctx, "signLibrary", fields, move |fields| {
        let mut path = Param::new("path", tl!("Lokaler Ordner mit Gebärdenbildern"), ParamKind::text("")).full_width();
        if can_pick {
            path = path.browse(PathKind::Folder);
        }
        let rows = vec![path];
        ParamDialog::new("signLibrary", tl!("Gebärdenordner"), rows).values(Bind::bound(fields)).layout(ParamLayout::Document)
    })
}

pub(crate) fn library_pick_request(path: &str) -> PickRequest {
    let request = PickRequest::folder("signLibrary").title(tl!("Gebärdenordner auswählen"));
    let directory = std::path::Path::new(path);
    if directory.is_dir() { request.directory(directory) } else { request }
}

pub(crate) fn library_each_pass(app: &mut SlideApp, _ctx: &Context, dialog: &mut HostedParamDialog) {
    let files = app.host.files();
    if dialog.pick_path().is_some() && app.dialogs.sign_library_pick.is_none() && files.can_pick() {
        let path = dialog.fields().text("path").unwrap_or_default();
        app.dialogs.sign_library_pick = Some(files.pick(library_pick_request(path)));
    }
    if let Some(answer) = app.dialogs.sign_library_pick.and_then(|id| files.take_answer(id)) {
        app.dialogs.sign_library_pick = None;
        if let Some(path) = answer.first_path() {
            dialog.set_notes(Vec::new());
            dialog.answer_path("path", path);
        } else if matches!(answer, Picked::Unavailable(_) | Picked::Failed(_)) {
            dialog.set_notes(vec![Label::from(tl!("Die Ordnerauswahl konnte nicht geöffnet werden. Gib den Pfad direkt ein."))]);
        }
    }
}

pub(crate) fn forget_library_pick(app: &mut SlideApp) {
    if let Some(id) = app.dialogs.sign_library_pick.take() {
        app.host.files().forget(id);
    }
}

pub(crate) fn normalize_library_path(path: &str) -> Result<Option<String>, String> {
    normalize_folder(path, "Gib den Pfad zu einem vorhandenen Gebärdenordner ein.")
}

/// The absolute path of an existing folder, `None` for an empty one, or `error` in the interface language.
pub(crate) fn normalize_folder(path: &str, error: &str) -> Result<Option<String>, String> {
    let path = path.trim().trim_matches('"');
    if path.is_empty() {
        return Ok(None);
    }
    let invalid = || crate::i18n::t_flat(error).to_string();
    let path = std::path::absolute(path).map_err(|_| invalid())?;
    if !path.is_dir() {
        return Err(invalid());
    }
    path.into_os_string().into_string().map(Some).map_err(|_| invalid())
}

pub(crate) fn library_finish(app: &mut SlideApp, result: &ParamResult, _host: &mut DialogHost) -> Result<(), String> {
    let path = normalize_library_path(result.fields.text("path").unwrap_or_default())?;
    if let Some(id) = result.fields.text("shapeId").and_then(|s| s.parse::<u32>().ok()) {
        let folder = path.as_deref().ok_or_else(|| crate::i18n::t_flat("Wähle für die Umwandlung einen Gebärdenordner aus.").to_string())?;
        app.convert_sign_text(ShapeId(id), folder)?;
    }
    app.ui.sign_library = path;
    Ok(())
}
