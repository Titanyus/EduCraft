use craft::ui::contract::{ShowCollection as _, WordSetCx as _};
use craft::ui::dialog::{DialogHost, DialogId, DialogResult, DialogStack, StackDialog, dialog_id};
use craft::ui::list::{Finding, Findings, FindingsList, FindingsWords, Severity};
use craft::ui::patterns::form_dialogs::{FormButtons, FormDialog};
use egui::{Context, Ui};
use serde_json::{Value, json};

use crate::SlideApp;

/// The pictures of the sign folder that no text can show.
struct SignLibraryCheck {
    findings: Vec<Finding>,
}

impl StackDialog for SignLibraryCheck {
    type Result = ();

    fn id(&self) -> DialogId {
        dialog_id("signLibraryCheck")
    }

    fn key(&self) -> Option<&str> {
        Some("signLibraryCheck")
    }

    fn show(&mut self, ui: &mut Ui, _: &DialogStack) -> Option<DialogResult<()>> {
        let shown = FormDialog::<bool>::own(tl!("Gebärdenordner prüfen")).buttons(FormButtons::Close).show(ui, |ui, _, _| {
            let source = Findings::new(&self.findings);
            FindingsList::new("Bilder, die kein Text zeigen kann")
                .empty(tl!("Alle Bilder im Gebärdenordner sind lesbar und über ihren Namen erreichbar."))
                .max_rows(12)
                .show_items(ui, &source, &mut |key, icx| self.findings[*key as usize].row(&icx.words::<FindingsWords>()));
            true
        });
        shown.closed.map(|_| DialogResult::Ok(()))
    }
}

fn advice(reason: &str) -> &'static str {
    match reason {
        "unreadable" => "Das Bild ist beschädigt oder größer als 16 MB.",
        "letterName" => "Im Ordner für Buchstaben zählt nur ein einzelner Buchstabe als Name. Verschiebe das Bild oder benenne es um.",
        _ => "Der Dateiname enthält kein Wort. Benenne das Bild nach dem Wort, für das es steht.",
    }
}

/// Checks the chosen sign folder, or asks for one first.
pub(crate) fn open(app: &mut SlideApp, _ctx: &Context, host: &mut DialogHost, _params: &Value) -> Result<Option<DialogId>, String> {
    let params = app.with_sign_library(json!({})).ok_or_else(|| crate::i18n::t_flat("Wähle zuerst einen Gebärdenordner aus."))?;
    let result = app.session.execute("signtext.checkLibrary", &params).map_err(|e| e.to_string())?;
    let problems = result["problems"].as_array().into_iter().flatten();
    let findings = problems
        .zip(0..)
        .map(|(problem, id)| {
            let text = |field: &str| problem[field].as_str().unwrap_or_default();
            Finding::new(id, Severity::Warning, format!("{}: {}", text("key"), crate::i18n::t_flat(advice(text("reason")))))
        })
        .collect();
    Ok(Some(host.open(SignLibraryCheck { findings })))
}

pub(crate) fn pump(_app: &mut SlideApp, _ctx: &Context, host: &mut DialogHost) {
    let _ = host.take::<SignLibraryCheck>();
}
