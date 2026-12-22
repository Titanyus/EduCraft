use craft::ui::contract::Bind;
use craft::ui::dialog::DialogHost;
use craft::ui::patterns::form_dialogs::{DialogFields, HostedParamDialog, Param, ParamDialog, ParamKind, ParamLayout, ParamResult};
use craft::ui::runtime::env::Label;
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
    let mut images = vec![(String::new(), Label::from(tl!("No image")))];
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
            Param::new("width", tl!("Width (pt)"), ParamKind::number(Some(60.0), Some(4000.0), 360.0, 1.0, 1)),
            Param::new("framed", tl!("Show frame"), ParamKind::bool(false)),
            Param::new("phrase", tl!("Word or phrase to illustrate"), ParamKind::text("")).full_width(),
            Param::new("image", tl!("Embedded sign image"), ParamKind::choice(images.clone(), Some(String::new()))),
        ];
        let title = if id.is_some() { tl!("Edit Sign Text") } else { tl!("Insert Sign Text") };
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
            .ok_or_else(|| "The sign-text object is no longer on the slide.".to_string())?;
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
