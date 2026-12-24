//! Preferences applies live and restores its opening settings through both Cancel paths.

use deckcraft_engine::Session;
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, Node};
use serde_json::{Value, json};

use craft::automation::control::{ControlRequest, Reply};

use crate::control::handle;
use crate::state::Brightness;
use crate::test_harness::harness;
use crate::{Services, SlideApp};

/// The slider itself, not the label drawn beside it.
fn interface_size<'a>(h: &'a Harness<'_, SlideApp>) -> Node<'a> {
    let mut sliders = h.query_all_by_role_and_label(egui::accesskit::Role::Slider, "Interface size");
    let slider = sliders.next().expect("the slider is there");
    assert!(sliders.next().is_none(), "exactly one Interface size slider");
    slider
}

fn open_options(h: &mut Harness<'_, SlideApp>) {
    h.state_mut().open_dialog("preferences", json!({}));
    h.run_steps(3);
}

fn open_folders(h: &mut Harness<'_, SlideApp>) {
    h.state_mut().open_dialog("preferences", json!({"page": super::preferences::FOLDERS_PAGE}));
    h.run_steps(4);
}

/// Presses the Browse button of the folder row at `index`: the shared folder, signs, then icons.
fn browse(h: &Harness<'_, SlideApp>, index: usize) {
    let button = h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Browse…").nth(index);
    button.expect("a Browse button for the folder").click_accesskit();
}

fn dark(app: &SlideApp) -> bool {
    app.ui.brightness == Brightness::Dark
}

fn request(h: &mut Harness<'_, SlideApp>, method: &str, params: Value) {
    let (request, _reply) = ControlRequest::new(method, params);
    let ctx = h.ctx.clone();
    let Reply::Done(answer) = handle(h.state_mut(), &ctx, &request) else { panic!("{method} must reply") };
    assert_eq!(answer["ok"], true, "{method}: {answer}");
}

fn set(h: &mut Harness<'_, SlideApp>, field: &str, value: Value) {
    request(h, "ui.dialog.set", json!({ "dialog": "top", "field": field, "value": value }));
    h.run_steps(1);
}

#[test]
fn sign_library_folder_picker_and_preferences_share_the_saved_path() {
    use craft::host::{PickKind, Picked, ScriptedFiles};
    use std::sync::Arc;

    let folder = std::env::temp_dir();
    let path = std::path::absolute(&folder).expect("absolute folder");
    let another = std::env::current_dir().expect("another existing directory");
    let paths = Arc::new(ScriptedFiles::answering([Picked::Paths(vec![folder]), Picked::Paths(vec![another.clone()])]));
    let service = paths.clone();
    let mut h = crate::test_harness::harness_with(
        Session::with_new(),
        Services::default(),
        Harness::<SlideApp>::builder().with_size(egui::vec2(1440.0, 900.0)),
        move |platform| platform.host = platform.host.with_files(service),
    );
    h.state_mut().open_dialog("signLibrary", json!({}));
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Browse…").click_accesskit();
    h.run_steps(5);
    assert_eq!(paths.requests()[0].kind, PickKind::Folder);
    request(&mut h, "ui.dialog.confirm", json!({"dialog": "top"}));
    h.run_steps(3);
    assert_eq!(h.state().ui.sign_library.as_deref(), path.to_str());

    open_folders(&mut h);
    assert!(h.query_all_by_label("Gebärdenordner").next().is_some());
    browse(&h, 1);
    h.run_steps(5);
    assert_eq!(paths.requests()[1].kind, PickKind::Folder);
    assert_eq!(paths.requests()[1].directory.as_deref(), Some(path.as_path()));
    assert_eq!(h.state().ui.sign_library.as_deref(), another.to_str());
    set(&mut h, "signLibrary", json!(""));
    assert!(h.state().ui.sign_library.is_none());
    request(&mut h, "ui.dialog.cancel", json!({"dialog": "top"}));
    h.run_steps(2);
    assert_eq!(h.state().ui.sign_library.as_deref(), path.to_str());

    open_options(&mut h);
    set(&mut h, "signLibrary", json!(""));
    request(&mut h, "ui.dialog.confirm", json!({"dialog": "top"}));
    h.run_steps(2);
    assert!(h.state().ui.sign_library.is_none());
}

/// The icon library reads the folder chosen in Preferences at once, and Cancel reads the former one again.
#[test]
fn the_icon_folder_of_preferences_applies_live_and_cancels() {
    use craft::host::{Picked, ScriptedFiles};

    let folder = std::env::temp_dir().join(format!("educraft-icon-folder-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a test folder");
    std::fs::write(folder.join("Tiere.wcap"), b"").expect("a package file");
    let files = std::sync::Arc::new(ScriptedFiles::answering([Picked::Paths(vec![folder.clone()])]));
    let mut h = crate::test_harness::harness_with(
        Session::with_new(),
        Services::default(),
        Harness::<SlideApp>::builder().with_size(egui::vec2(1440.0, 900.0)),
        move |platform| platform.host = platform.host.with_files(files),
    );
    let before = h.state().icon_library.folder_summary();
    open_folders(&mut h);
    browse(&h, 2);
    h.run_steps(5);
    assert_eq!(h.state().ui.icon_library_folder.as_deref(), folder.to_str());
    assert!(h.query_by_label("1 Paket gefunden").is_some());
    std::fs::write(folder.join("Obst.wcap"), b"").expect("a second package file");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Neu einlesen").click_accesskit();
    h.run_steps(3);
    let reread = h.query_by_label("2 Pakete gefunden").is_some();
    std::fs::remove_dir_all(&folder).expect("the test folder is removed");
    assert!(reread, "the button reads the folder again");
    request(&mut h, "ui.dialog.cancel", json!({"dialog": "top"}));
    h.run_steps(3);
    assert!(h.state().ui.icon_library_folder.is_none());
    assert_eq!(h.state().icon_library.folder_summary(), before);
}

/// Choosing the shared folder switches to its subfolders, except where that would hide files still kept elsewhere.
#[test]
fn the_shared_folder_sets_its_subfolders_without_losing_filled_ones() {
    let root = std::env::temp_dir().join(format!("educraft-home-{}", std::process::id()));
    let (old, home) = (root.join("alt"), root.join("EduCraft"));
    std::fs::create_dir_all(&old).expect("a former sign folder");
    std::fs::write(old.join("Ei.png"), b"").expect("a sign");
    std::fs::create_dir_all(home.join("Icons")).expect("an icon folder");
    std::fs::write(home.join("Icons").join("Tiere.wcap"), b"").expect("a package file");
    let mut h = harness(Session::with_new(), Services::default());
    h.state_mut().ui.sign_library = old.to_str().map(str::to_owned);
    open_folders(&mut h);
    set(&mut h, "homeFolder", json!(home));
    h.run_steps(3);
    let first = h.state().ui.clone();
    let summary = h.state().icon_library.folder_summary();
    let pictures_made = home.join("Bilder").is_dir();
    if let Ok(path) = std::env::var("EDUCRAFT_SHOT") {
        h.render().expect("a picture").save(path).expect("saved");
    }

    std::fs::copy(old.join("Ei.png"), home.join("Gebärden").join("Ei.png")).expect("the sign is copied");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Unterordner verwenden").click_accesskit();
    h.run_steps(3);
    let second = h.state().ui.sign_library.clone();
    let untouched = old.join("Ei.png").is_file();
    request(&mut h, "ui.dialog.cancel", json!({"dialog": "top"}));
    h.run_steps(3);
    std::fs::remove_dir_all(&root).expect("the test folder is removed");

    assert_eq!(first.sign_library.as_deref(), old.to_str(), "an empty subfolder does not replace a filled folder");
    assert_eq!(first.icon_library_folder.as_deref(), home.join("Icons").to_str());
    assert_eq!(first.picture_library.as_deref(), home.join("Bilder").to_str());
    assert!(pictures_made);
    assert_eq!(summary, "1 Paket gefunden");
    assert_eq!(second.as_deref(), home.join("Gebärden").to_str());
    assert!(untouched, "nothing is moved");
    assert_eq!(h.state().ui.sign_library.as_deref(), old.to_str(), "Cancel restores the former folder");
    assert!(h.state().ui.home_folder.is_none());
}

/// Omitting any editing setting from the live writer or the opening snapshot loses either its preview or its rollback.
#[test]
fn options_cancel_undoes_every_editing_setting() {
    let mut h = harness(Session::with_new(), Services::default());
    let before = serde_json::to_value(&h.state().session.prefs).expect("preferences serialize");
    let mut edited = before.clone();
    for key in [
        "smartGuides",
        "snapToGrid",
        "smartQuotes",
        "autocorrect",
        "acTwoInitials",
        "acSentenceCaps",
        "acDays",
        "acCapsLock",
        "acFractions",
        "acOrdinals",
        "acLists",
    ] {
        edited[key] = json!(!before[key].as_bool().expect("a boolean preference"));
    }
    edited["author"] = json!(format!("{} Z", h.state().session.prefs.author));
    edited["units"] = json!(match h.state().session.prefs.units {
        deckcraft_geom::Unit::Centimeters => deckcraft_geom::Unit::Inches,
        _ => deckcraft_geom::Unit::Centimeters,
    });
    let changes: Vec<_> = edited.as_object().expect("preferences are an object").iter().filter(|(key, value)| before[*key] != **value).collect();

    for closing in ["ui.dialog.cancel", "ui.dialog.confirm"] {
        open_options(&mut h);
        for (key, value) in &changes {
            set(&mut h, key, (*value).clone());
            let applied = serde_json::to_value(&h.state().session.prefs).expect("preferences serialize");
            assert_eq!(&applied[*key], *value, "{key} applies before the dialog closes");
        }
        assert_eq!(serde_json::to_value(&h.state().session.prefs).unwrap(), edited, "all editing values applied");
        request(&mut h, closing, json!({ "dialog": "top" }));
        h.run_steps(1);
        let expected = if closing == "ui.dialog.cancel" { &before } else { &edited };
        assert_eq!(&serde_json::to_value(&h.state().session.prefs).unwrap(), expected, "{closing} settles the transaction");
        assert!(!super::open_keys(&h.ctx).iter().any(|key| key == "preferences"), "the dialog closes");
    }
}

/// Appearance and scale belong to the same transaction even though they live outside engine preferences.
#[test]
fn options_cancel_puts_the_appearance_and_scale_back() {
    let mut h = harness(Session::with_new(), Services::default());
    h.ctx.on_end_pass(
        "preferences input across two passes",
        std::sync::Arc::new(|ui: &mut egui::Ui| {
            if ui.ctx().output(|output| output.num_completed_passes) == 0 {
                ui.ctx().request_discard("preferences input across two passes");
            }
        }),
    );
    let (dark_before, scale_before) = (dark(h.state()), h.state().ui.ui_scale);
    let scale_edited = if scale_before < 1.5 { scale_before + 0.25 } else { scale_before - 0.25 };
    let scale_committed = scale_edited - 0.1;

    for confirm in [false, true] {
        open_options(&mut h);
        let _ = interface_size(&h);
        set(&mut h, "dark", json!(!dark_before));
        assert_ne!(dark(h.state()), dark_before, "appearance applies with the dialog open");
        set(&mut h, "uiScale", json!(scale_edited));
        assert!((h.state().ui.ui_scale - scale_edited).abs() < f32::EPSILON, "scale applies with the dialog open");
        assert_ne!(h.state().ui.ui_scale, scale_before);
        interface_size(&h).set_value_accesskit(f64::from(scale_committed));
        h.run_steps(1);
        assert!((h.state().ui.ui_scale - scale_committed).abs() < f32::EPSILON, "the slider's Set commits across a second pass");

        if confirm {
            request(&mut h, "ui.dialog.confirm", json!({ "dialog": "top" }));
        } else {
            h.key_press(egui::Key::Escape);
        }
        h.run_steps(2);
        let expected_dark = if confirm { !dark_before } else { dark_before };
        let expected_scale = if confirm { scale_committed } else { scale_before };
        assert_eq!(dark(h.state()), expected_dark, "the closing path settles appearance");
        assert!((h.state().ui.ui_scale - expected_scale).abs() < f32::EPSILON, "the closing path settles scale");
        assert!(!super::open_keys(&h.ctx).iter().any(|key| key == "preferences"), "the dialog closes");
    }
}

/// Replacement-list edits apply independently of the nested flags and the parent's cancelled settings.
#[test]
fn autocorrect_list_edits_survive_nested_and_preferences_cancel() {
    let mut h = harness(Session::with_new(), Services::default());
    let (from, to) = ("zzw17entry", "replacement");
    for remove in [false, true] {
        open_options(&mut h);
        h.state_mut().open_dialog("autocorrect", json!({}));
        h.run_steps(3);
        set(&mut h, "from", json!(from));
        set(&mut h, "to", json!(to));
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Add").click_accesskit();
        h.run_steps(2);
        assert!(h.state().session.prefs.ac_entries.iter().any(|(key, value)| key == from && value == to), "Add reaches the engine");
        if remove {
            set(&mut h, "from", json!(from));
            h.get_by_role_and_label(egui::accesskit::Role::Button, "Delete").click_accesskit();
            h.run_steps(2);
            assert!(!h.state().session.prefs.ac_entries.iter().any(|(key, _)| key == from), "Delete reaches the engine");
        }
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        request(&mut h, "ui.dialog.cancel", json!({ "dialog": "top" }));
        h.run_steps(2);
        assert_eq!(h.state().session.prefs.ac_entries.iter().any(|(key, _)| key == from), !remove, "neither Cancel undoes list edits");
    }
}

/// Cancel puts back a saved language this build doesn't offer (a code a build with more catalogs
/// wrote, which `UiState::sanitized` keeps), rather than leaving the one picked in the dialog.
#[test]
fn options_cancel_keeps_a_saved_language_this_build_does_not_offer() {
    crate::i18n::use_fixture("de", "@id\tlanguage.name\tDeutsch\n");
    let mut h = harness(Session::with_new(), Services::default());
    h.state_mut().ui.language = "it".into();
    open_options(&mut h);

    h.state_mut().run("app.language", json!({"language": "de"})).expect("German is offered");
    h.run_steps(2);
    assert_eq!(h.state().ui.language, "de");

    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().ui.language, "it", "Esc restores the saved code");
    assert!(!crate::dialogs::open_keys(&h.ctx).iter().any(|key| key == "preferences"), "and the dialog closes");
}

#[test]
fn the_sign_folder_check_lists_pictures_that_cannot_appear() {
    let folder = std::env::temp_dir().join(format!("educraft-sign-check-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a test folder");
    std::fs::write(folder.join("Haus.png"), b"no picture").expect("a damaged picture");
    let mut h = harness(Session::with_new(), Services::default());
    h.state_mut().ui.sign_library = folder.to_str().map(str::to_owned);
    open_folders(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Ordner prüfen").click_accesskit();
    h.run_steps(4);
    let listed = h.query_all_by_label_contains("Haus.png").next().is_some();
    let removed = std::fs::remove_dir_all(&folder);
    assert!(listed, "the damaged picture is named");
    assert!(removed.is_ok());
    request(&mut h, "ui.dialog.cancel", json!({"dialog": "top"}));
    h.run_steps(3);
    assert!(!super::open_keys(&h.ctx).iter().any(|key| key == "signLibraryCheck"), "the dialog closes");
}
