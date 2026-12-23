//! Asks before a PowerPoint file is written from a presentation with sign text, which only survives there as
//! ordinary pictures and text boxes.

use std::sync::Arc;

use craft::theme::variant::Tone;
use craft::ui::dialog::{DialogHost, DialogId, DialogResult, DialogStack, Prompt, StackDialog, dialog_id};
use craft::ui::sections::{DialogRole, FooterButton};
use egui::{Context, Ui};
use serde_json::Value;

use crate::SlideApp;
use crate::app::files::SaveOutcome;

/// The write that waits for the answer.
#[derive(Clone)]
pub(crate) enum Waiting {
    /// A copy; the presentation keeps its own file.
    Export { format: String, extra: Value, instance: Option<Arc<()>> },
    /// Save under a new name.
    SaveAs { format: String, suggested: String, instance: Option<Arc<()>> },
    /// Save to the presentation's own PowerPoint file.
    Save,
}

/// The one open question.
pub(crate) struct Question {
    pub uid: u64,
    pub waiting: Waiting,
    /// Whether its dialog has been opened.
    pub shown: bool,
}

#[derive(Clone, Copy)]
enum Answer {
    PowerPoint,
    EduCraft,
}

struct SignSplitDialog {
    copy: bool,
}

impl StackDialog for SignSplitDialog {
    type Result = Answer;

    fn id(&self) -> DialogId {
        dialog_id("signSplit")
    }

    fn key(&self) -> Option<&str> {
        Some("signSplit")
    }

    fn show(&mut self, ui: &mut Ui, _: &DialogStack) -> Option<DialogResult<Answer>> {
        let prompt = Prompt::new(
            tl!("Gebärdentext für PowerPoint zerlegen?"),
            tl!("PowerPoint kennt keinen Gebärdentext. In der PowerPoint-Datei wird er in einzelne Bilder und Textfelder zerlegt."),
        )
        .tone(Tone::Warn, tl!("Das lässt sich in der PowerPoint-Datei nicht rückgängig machen."));
        let cancel = FooterButton::new(tl!("Abbrechen"), DialogRole::Cancel);
        let (prompt, answers) = if self.copy {
            (
                prompt.paragraph(tl!("Deine geöffnete Präsentation bleibt unverändert.")),
                vec![(FooterButton::new(tl!("Exportieren"), DialogRole::Accept), Some(Answer::PowerPoint)), (cancel, None)],
            )
        } else {
            (
                prompt.paragraph(tl!("Speichere auch eine EduCraft-Datei, wenn du den Gebärdentext später noch bearbeiten möchtest.")),
                vec![
                    (FooterButton::new(tl!("Als EduCraft-Datei speichern"), DialogRole::Accept), Some(Answer::EduCraft)),
                    (FooterButton::new(tl!("Als PowerPoint speichern"), DialogRole::Alternative), Some(Answer::PowerPoint)),
                    (cancel, None),
                ],
            )
        };
        let (buttons, meanings): (Vec<_>, Vec<_>) = answers.into_iter().unzip();
        let picked = prompt.answers(buttons).show(ui).picked?;
        Some(meanings.get(picked).copied().flatten().map_or(DialogResult::Cancel, DialogResult::Ok))
    }
}

pub(crate) fn pump(app: &mut SlideApp, _ctx: &Context, host: &mut DialogHost) {
    let answer = host.take::<SignSplitDialog>();
    let open = host.get::<SignSplitDialog>().is_some();
    let Some(question) = app.dialogs.sign_split.as_mut() else { return };
    if !question.shown {
        question.shown = true;
        host.open(SignSplitDialog { copy: matches!(question.waiting, Waiting::Export { .. }) });
    } else if !open && let Some(question) = app.dialogs.sign_split.take() {
        // A dialog closed without an answer is a Cancel, so no save waits forever.
        settle(app, question, answer.and_then(DialogResult::ok));
    }
}

fn settle(app: &mut SlideApp, Question { uid, waiting, .. }: Question, answer: Option<Answer>) {
    let Some(answer) = answer else {
        app.save_settled(uid, SaveOutcome::Cancelled);
        return;
    };
    let instance = match &waiting {
        Waiting::Export { instance, .. } | Waiting::SaveAs { instance, .. } => instance.clone(),
        Waiting::Save => None,
    };
    let outcome = match (answer, waiting) {
        (Answer::PowerPoint, Waiting::Export { format, extra, instance }) => app.export_copies_now(uid, &format, extra, instance),
        (Answer::PowerPoint, Waiting::SaveAs { format, suggested, instance }) => {
            app.dialogs.sign_split_accepted.insert(uid);
            app.save_as_now(uid, &format, &suggested, instance)
        }
        (Answer::PowerPoint, Waiting::Save) => {
            app.dialogs.sign_split_accepted.insert(uid);
            app.save_document_now(uid)
        }
        (Answer::EduCraft, _) => {
            let title = app.session.documents().iter().find(|doc| doc.uid == uid).map(|doc| doc.title()).unwrap_or_default();
            app.save_as_now(uid, "deckcraft", &format!("{title}.deckcraft"), instance.clone())
        }
    };
    if crate::app::files::succeeded(&outcome)
        && let Some(instance) = &instance
    {
        app.close_backstage_of(uid, instance);
    }
    app.save_settled(uid, outcome);
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use craft::host::ScriptedFiles;
    use craft::quit::CloseScope;
    use craft::ui::shell::WindowDialogs;
    use deckcraft_engine::{Session, sign_export};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    use serde_json::json;

    use super::*;
    use crate::Services;
    use crate::app::files::succeeded;

    fn window(path: Option<&str>) -> (Harness<'static, SlideApp>, Arc<ScriptedFiles>) {
        let mut session = Session::with_new();
        session.execute("signtext.create", &json!({"text": "Hund", "width": 300})).unwrap();
        session.doc_mut().unwrap().path = path.map(str::to_owned);
        let files = Arc::new(ScriptedFiles::new().saving_suggested());
        let installed = files.clone();
        let builder = Harness::builder().with_size(egui::vec2(1440.0, 900.0));
        let mut h = crate::test_harness::harness_with(session, Services::default(), builder, move |platform| {
            platform.host = platform.host.with_files(installed);
        });
        h.run_steps(3);
        (h, files)
    }

    fn asked(h: &Harness<'_, SlideApp>) -> bool {
        WindowDialogs::of(&h.ctx, &craft::ui::runtime::env::WindowKey::main()).with(|host| host.get::<SignSplitDialog>().is_some())
    }

    fn answer(h: &mut Harness<'_, SlideApp>, button: &str) {
        h.run_steps(3);
        assert!(asked(h));
        h.get_by_label(button).click();
        h.run_steps(4);
        assert!(!asked(h));
    }

    fn sign_texts(h: &Harness<'_, SlideApp>) -> usize {
        sign_export::count(&h.state().session.active().unwrap().doc)
    }

    fn written(files: &ScriptedFiles) -> Vec<PathBuf> {
        files.written()
    }

    #[test]
    fn an_export_writes_only_after_the_answer_and_leaves_the_presentation_alone() {
        let (mut h, files) = window(None);
        assert!(!h.state_mut().export_as("pptx", json!({})));
        answer(&mut h, "Abbrechen");
        assert!(written(&files).is_empty());

        h.state_mut().export_as("pptx", json!({}));
        answer(&mut h, "Exportieren");
        assert_eq!(written(&files).len(), 1);
        assert_eq!(sign_texts(&h), 1);
        let doc = h.state().session.active().unwrap();
        assert!(doc.is_dirty() && doc.path.is_none(), "an export is a copy");

        assert!(h.state_mut().export_as("deckcraft", json!({})), "other formats keep the sign text and ask nothing");
    }

    #[test]
    fn saving_as_powerpoint_offers_the_file_that_keeps_the_sign_text() {
        let (mut h, files) = window(None);
        h.state_mut().save_as_dialog("pptx");
        answer(&mut h, "Als EduCraft-Datei speichern");
        let path = h.state().session.active().unwrap().path.clone().unwrap();
        assert!(path.ends_with(".deckcraft"));
        let kept = deckcraft_engine::cmd::file::open_presentation(&path, &files.file(Path::new(&path)).unwrap()).unwrap();
        assert_eq!(sign_export::count(&kept), 1);
    }

    #[test]
    fn save_to_a_powerpoint_file_asks_once() {
        let (mut h, files) = window(Some("deck.pptx"));
        h.state_mut().save();
        assert!(written(&files).is_empty());
        answer(&mut h, "Als PowerPoint speichern");
        assert_eq!(written(&files), [PathBuf::from("deck.pptx")]);
        h.state_mut().run("slide.new", json!({})).unwrap();
        let uid = h.state().session.active().unwrap().uid;
        assert!(succeeded(&h.state_mut().save_document(uid)));
    }

    /// Save in the Close question waits for this question too: Cancel must keep the presentation open.
    #[test]
    fn closing_waits_for_the_answer() {
        let (mut h, _files) = window(Some("deck.pptx"));
        h.state_mut().run("slide.new", json!({})).unwrap();
        let uid = h.state().session.active().unwrap().uid;
        for (button, open) in [("Abbrechen", true), ("Als PowerPoint speichern", false)] {
            h.state_mut().start_closing(CloseScope::Close, vec![uid]);
            h.run_steps(4);
            h.query_all_by_label("Save").find(|node| !node.accesskit_node().is_disabled()).unwrap().click();
            answer(&mut h, button);
            assert_eq!(h.state().session.documents().iter().any(|doc| doc.uid == uid), open, "{button}");
        }
    }
}
