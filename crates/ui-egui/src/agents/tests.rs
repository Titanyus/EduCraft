//! Agents in the open window: the link follows the KI-Zugriff switch, agent requests and the input
//! they queue stay inside the agent folders, and agents can't change the agent settings.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use craft::automation::agents::{AgentSettings, CONNECTION_FILE, read_connection};
use craft::automation::client::ControlClient;
use craft::host::NoPickFiles;
use deckcraft_engine::file_access::{self, AutomationRoots};
use serde_json::{Value, json};

use super::Agents;
use crate::SlideApp;
use crate::confined_files::ConfinedFiles;
use crate::test_harness::harness_with;

type Harness = egui_kittest::Harness<'static, SlideApp>;

/// A test's folder with `settings` (the app's settings folder), `in` (the read folder, with
/// `a.deckcraft`), `out` (the write folder) and `outside` (with `b.deckcraft`).
fn folders(tag: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("dc-ui-agents-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    for d in ["settings", "in", "out", "outside"] {
        std::fs::create_dir_all(base.join(d)).unwrap();
    }
    let mut session = deckcraft_engine::Session::with_new();
    for path in [base.join("in/a.deckcraft"), base.join("outside/b.deckcraft")] {
        session.execute("file.save", &json!({"path": s(path)})).unwrap();
    }
    base
}

fn s(p: PathBuf) -> String {
    p.to_string_lossy().into_owned()
}

/// A window with the desktop's (confined) file service that lets agents in when `allowed`, with
/// `in` and `out` as the agent folders; the settings it saves land in the returned list.
fn window_with_agents(base: &Path, allowed: bool) -> (Harness, Arc<Mutex<Vec<AgentSettings>>>) {
    let mut harness = harness_with(
        deckcraft_engine::Session::new(),
        crate::Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0),
        |platform| platform.host = platform.host.clone().with_files(Arc::new(ConfinedFiles::new(Arc::new(NoPickFiles::default())))),
    );
    let mut settings = AgentSettings::default();
    settings.allow_agent_control = allowed;
    settings.read_root = s(base.join("in"));
    settings.write_root = s(base.join("out"));
    let saved = Arc::new(Mutex::new(Vec::new()));
    let into = saved.clone();
    let save: super::SaveFn = Box::new(move |settings| {
        into.lock().unwrap().push(settings.clone());
        Ok(())
    });
    let agents = Agents::new(Some(base.join("settings")), "EduCraft test".into(), settings, save).with_default_folder(None);
    harness.state_mut().with_agents(agents);
    harness.run_steps(2);
    (harness, saved)
}

/// An agent's client of the window's link, authenticated with the token the connection file names.
fn agent_client(base: &Path, harness: &Harness) -> ControlClient {
    let port = harness.state().agents.as_ref().and_then(|a| a.status().port).expect("the link listens while the switch allows it");
    let connection = read_connection(&base.join("settings")).unwrap().expect("the connection file is published");
    assert_eq!(connection.port, port);
    let token = std::fs::read_to_string(&connection.token_file).unwrap();
    ControlClient::connect(([127, 0, 0, 1], port).into(), token.trim()).unwrap()
}

/// One request from an agent's client through the link's server, answered by the window's frames.
fn agent_request(harness: &mut Harness, client: &mut Option<ControlClient>, method: &str, params: Value) -> Result<Value, String> {
    let mut c = client.take().expect("a connected client");
    let method = method.to_owned();
    let call = std::thread::spawn(move || {
        let r = c.call(&method, params);
        (c, r)
    });
    for _ in 0..2000 {
        if call.is_finished() {
            break;
        }
        harness.step();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let (c, r) = call.join().unwrap();
    *client = Some(c);
    r
}

// While the person lets agents in, the window serves agents on loopback and publishes
// where; their requests open and save only inside the agent folders, the window's own file
// service included, while the person is not confined.
#[test]
fn agents_reach_the_window_only_inside_the_agent_folders() {
    let base = folders("on");
    let (mut harness, _) = window_with_agents(&base, true);
    let mut client = Some(agent_client(&base, &harness));

    let inside = agent_request(&mut harness, &mut client, "app.open", json!({"path": s(base.join("in/a.deckcraft"))}));
    assert!(inside.is_ok(), "{inside:?}");
    let outside = agent_request(&mut harness, &mut client, "app.open", json!({"path": s(base.join("outside/b.deckcraft"))}));
    assert!(outside.as_ref().is_err_and(|e| e.contains("outside the read roots")), "{outside:?}");
    let exported = agent_request(&mut harness, &mut client, "app.export", json!({"path": s(base.join("outside/a.pdf"))}));
    assert!(exported.as_ref().is_err_and(|e| e.contains("outside the write roots")), "{exported:?}");
    // `ui.render` writes through the window's file service, not an engine command.
    let rendered = agent_request(&mut harness, &mut client, "ui.render", json!({"path": s(base.join("outside/a.png"))}));
    assert!(rendered.is_err(), "{rendered:?}");
    let rendered = agent_request(&mut harness, &mut client, "ui.render", json!({"path": s(base.join("out/a.png"))}));
    assert!(rendered.is_ok(), "{rendered:?}");
    assert!(!base.join("outside/a.pdf").exists() && !base.join("outside/a.png").exists());
    // The person at the keyboard opens what they like.
    assert!(harness.state_mut().run("file.open", json!({"path": s(base.join("outside/b.deckcraft"))})).is_ok());
    let _ = std::fs::remove_dir_all(&base);
}

// A shortcut an agent presses fires its command in a later pass, still held to the agent folders:
// Save on a presentation the person opened from elsewhere is refused and leaves its file alone.
#[test]
fn input_an_agent_queues_stays_inside_the_agent_folders() {
    let base = folders("input");
    let (mut harness, _) = window_with_agents(&base, true);
    let theirs = base.join("outside/b.deckcraft");
    let before = std::fs::read(&theirs).unwrap();
    harness.state_mut().run("file.open", json!({"path": s(theirs.clone())})).unwrap();
    harness.state_mut().run("slide.new", json!({})).unwrap();
    harness.run_steps(2);
    let mut client = Some(agent_client(&base, &harness));
    let pressed = agent_request(&mut harness, &mut client, "ui.key", json!({"key": "S", "command": true}));
    assert!(pressed.is_ok(), "{pressed:?}");
    harness.run_steps(4);
    assert_eq!(std::fs::read(&theirs).unwrap(), before, "the agent's Save must not write outside the agent folders");
    assert!(harness.state().agent_scope().is_none(), "once the input is handled, the person's own input is not confined");
    let _ = std::fs::remove_dir_all(&base);
}

// With the switch off, nothing listens and no connection file is published.
#[test]
fn with_the_switch_off_nothing_listens() {
    let base = folders("off");
    let (harness, _) = window_with_agents(&base, false);
    assert!(harness.state().control.is_none());
    assert_eq!(harness.state().agents.as_ref().and_then(|a| a.status().port), None);
    assert!(!base.join("settings").join(CONNECTION_FILE).exists());
    let _ = std::fs::remove_dir_all(&base);
}

// `app.agents` saves the person's settings, refuses unknown keys, and refuses every change from a
// confined request: agents can't widen their own folders.
#[test]
fn app_agents_saves_and_agents_cannot_change_it() {
    let base = folders("prefs");
    let (mut harness, saved) = window_with_agents(&base, false);
    let app = harness.state_mut();
    let r = super::command(app, &json!({"whenAppClosed": "headless"})).unwrap();
    assert_eq!(r["settings"]["whenAppClosed"], "headless");
    assert_eq!(saved.lock().unwrap().len(), 1);
    assert!(super::command(app, &json!({"port": 7})).is_err());
    assert!(super::command(app, &json!({"controlPort": 70000})).is_err());
    let roots = AutomationRoots::new(&[base.join("in")], &[base.join("out")]).unwrap().unwrap();
    let widened = file_access::confine(Some(&roots), || super::command(app, &json!({"readRoot": s(base.clone())})));
    assert!(widened.is_err_and(|e| e.contains("can't change the agent settings")));
    assert_eq!(saved.lock().unwrap().len(), 1, "nothing more was saved");
    let allowed = file_access::confine(Some(&roots), || super::command(app, &json!({"allowAgentControl": true})));
    assert!(allowed.is_err(), "agents can't let themselves in");
    // Reading them is fine.
    assert!(file_access::confine(Some(&roots), || super::command(app, &json!({}))).is_ok());
    let _ = std::fs::remove_dir_all(&base);
}

// The sign folder of Preferences is open to an agent without being named, no photo of it reaches
// the agent, and the agent can't point it at another folder to read there.
#[test]
fn agents_use_the_chosen_sign_folder_but_never_see_or_move_it() {
    let base = folders("signs");
    let png = deckcraft_engine::render::Image { width: 8, height: 10, pixels: [250, 0, 0, 255].repeat(80) }.to_png();
    std::fs::write(base.join("outside/Apfel.png"), png).unwrap();
    let (mut harness, _) = window_with_agents(&base, true);
    harness.state_mut().ui.sign_library = Some(s(base.join("outside")));
    harness.state_mut().run("file.new", json!({})).unwrap();
    harness.run_steps(2);
    let mut client = Some(agent_client(&base, &harness));
    let mut run = |harness: &mut Harness, command: &str, params: Value| {
        agent_request(harness, &mut client, "engine.execute", json!({"command": command, "params": params}))
    };
    let made = run(&mut harness, "signtext.create", json!({"text": "Apfel essen"})).unwrap();
    assert_eq!(made["unresolved"].as_array().map(Vec::len), Some(1), "{made}");
    let found = run(&mut harness, "signtext.search", json!({"query": "Apfel"})).unwrap();
    assert!(found[0]["name"] == "Apfel" && found[0].get("preview").is_none(), "{found}");
    let shot = agent_request(&mut harness, &mut client, "ui.screenshot", json!({}));
    assert!(shot.is_err_and(|e| e.contains("render_slide")));

    let _ = agent_request(&mut harness, &mut client, "app.open", json!({}));
    let _ = agent_request(&mut harness, &mut client, "ui.dialog.open", json!({"id": "preferences"}));
    let set =
        agent_request(&mut harness, &mut client, "ui.dialog.set", json!({"id": "preferences", "field": "signLibrary", "value": s(base.clone())}));
    harness.run_steps(6);
    assert_eq!(harness.state().ui.sign_library, Some(s(base.join("outside"))), "{set:?}");
    let _ = std::fs::remove_dir_all(&base);
}
