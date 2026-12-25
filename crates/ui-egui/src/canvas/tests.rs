#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use craft::behavior::CursorIcon;
use deckcraft_engine::Session;
use deckcraft_geom::Point;
use egui::accesskit::Role;
use egui::{Event, Modifiers, MouseWheelUnit, Pos2, TouchPhase, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

use super::tool::resize_cursor;
use crate::{Services, SlideApp};

/// #745: the resize cursor follows the handle's on-screen diagonal.
#[test]
fn resize_cursor_tracks_rotation() {
    let mut s = Session::with_new();
    let id = s.execute("shape.insert", &json!({"preset": "rect", "rect": [100.0, 100.0, 100.0, 100.0]})).unwrap()["id"].as_u64().unwrap() as u32;
    let sid = deckcraft_model::ShapeId(id);
    assert_eq!(resize_cursor(&s, sid, 0), CursorIcon::ResizeNwSe);
    assert_eq!(resize_cursor(&s, sid, 4), CursorIcon::ResizeNwSe);
    assert_eq!(resize_cursor(&s, sid, 2), CursorIcon::ResizeNeSw);
    assert_eq!(resize_cursor(&s, sid, 6), CursorIcon::ResizeNeSw);
    assert_eq!(resize_cursor(&s, sid, 1), CursorIcon::ResizeVertical);
    assert_eq!(resize_cursor(&s, sid, 3), CursorIcon::ResizeHorizontal);
    {
        let doc = s.doc_mut().unwrap();
        let pres = Arc::make_mut(&mut doc.doc);
        let slide = Arc::make_mut(&mut pres.slides[0]);
        if let Some(sh) = slide.shapes.iter_mut().find(|x| x.id == sid)
            && let Some(x) = sh.xfrm.as_mut()
        {
            x.rot = 45.0;
        }
    }
    assert_eq!(resize_cursor(&s, sid, 0), CursorIcon::ResizeVertical, "45°: NW handle drags vertically");
    assert_eq!(resize_cursor(&s, sid, 2), CursorIcon::ResizeHorizontal, "45°: NE handle drags horizontally");
    {
        let doc = s.doc_mut().unwrap();
        let pres = Arc::make_mut(&mut doc.doc);
        let slide = Arc::make_mut(&mut pres.slides[0]);
        if let Some(sh) = slide.shapes.iter_mut().find(|x| x.id == sid)
            && let Some(x) = sh.xfrm.as_mut()
        {
            x.rot = 90.0;
        }
    }
    assert_eq!(resize_cursor(&s, sid, 0), CursorIcon::ResizeNeSw, "90°: the diagonal is NE-SW");
    assert_eq!(resize_cursor(&s, sid, 2), CursorIcon::ResizeNwSe, "90°: NE diagonal is NW-SE");
    assert_eq!(resize_cursor(&s, sid, 1), CursorIcon::ResizeHorizontal, "90°: the top edge is horizontal");
}

/// #745: a wide shape's corner follows the diagonal rather than the line to its centre.
#[test]
fn a_wide_shape_keeps_its_corner_cursors_diagonal() {
    let mut s = Session::with_new();
    let id = s.execute("shape.insert", &json!({"preset": "rect", "rect": [100.0, 100.0, 400.0, 80.0]})).unwrap()["id"].as_u64().unwrap() as u32;
    let sid = deckcraft_model::ShapeId(id);
    assert_eq!(resize_cursor(&s, sid, 0), CursorIcon::ResizeNwSe, "the NW corner drags NW-SE");
    assert_eq!(resize_cursor(&s, sid, 4), CursorIcon::ResizeNwSe, "the SE corner drags NW-SE");
    assert_eq!(resize_cursor(&s, sid, 2), CursorIcon::ResizeNeSw, "the NE corner drags NE-SW");
    assert_eq!(resize_cursor(&s, sid, 6), CursorIcon::ResizeNeSw, "the SW corner drags NE-SW");
    assert_eq!(resize_cursor(&s, sid, 1), CursorIcon::ResizeVertical, "the top edge drags vertically");
    assert_eq!(resize_cursor(&s, sid, 3), CursorIcon::ResizeHorizontal, "the right edge drags horizontally");
}

/// #745: a placeholder's handles follow the box inherited from its layout.
#[test]
fn a_placeholder_that_inherits_its_box_has_a_resize_cursor() {
    let s = Session::with_new();
    let st = s.doc().unwrap();
    let ph = st
        .current_slide()
        .unwrap()
        .shapes
        .iter()
        .find(|sh| sh.xfrm.is_none() && sh.ph.is_some())
        .expect("the new slide has a placeholder without a box of its own")
        .id;
    assert_eq!(resize_cursor(&s, ph, 0), CursorIcon::ResizeNwSe, "the NW corner drags NW-SE");
    assert_eq!(resize_cursor(&s, ph, 2), CursorIcon::ResizeNeSw, "the NE corner drags NE-SW");
    assert_eq!(resize_cursor(&s, ph, 1), CursorIcon::ResizeVertical, "the top edge drags vertically");
}

fn harness() -> Harness<'static, SlideApp> {
    let mut h =
        crate::test_harness::harness_with(Session::with_new(), Services::default(), Harness::builder().with_size(vec2(1200.0, 800.0)), |_| {});
    h.run_steps(3);
    h
}

/// The slide point under screen position `p`.
fn slide_point(h: &Harness<'_, SlideApp>, p: Pos2) -> Pos2 {
    let (rect, scale) = (h.state().slide_rect().unwrap(), h.state().canvas_scale());
    pos2((p.x - rect.min.x) / scale, (p.y - rect.min.y) / scale)
}

/// A platform-command line wheel notch, then enough frames for egui to spread it out.
fn ctrl_wheel(h: &mut Harness<'_, SlideApp>, lines: f32) {
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: vec2(0.0, lines),
        phase: TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::COMMAND,
    });
    h.run_steps(30);
}

/// Within half a slide point, plus the half device pixel the slide moves to sit on the pixel grid (#184).
fn assert_near(a: Pos2, b: Pos2, what: &str) {
    assert!((a - b).length() < 1.25, "{what}: {a:?} moved to {b:?}");
}

/// #106: wheel and pinch zoom zoomed toward the slide's corner instead of the pointer.
#[test]
fn wheel_and_pinch_zoom_keep_the_point_under_the_pointer() {
    let mut h = harness();
    let fit = h.state().canvas_scale();
    let r = h.state().slide_rect().unwrap();
    let p = r.min + vec2(r.width() * 0.8, r.height() * 0.7);
    h.event(Event::PointerMoved(p));
    h.run_steps(1);
    let under = slide_point(&h, p);

    h.event(Event::Zoom(2.0));
    h.run_steps(2);
    let pinched = h.state().canvas_scale();
    assert!(pinched > fit * 1.5, "a pinch zooms in: {fit} -> {pinched}");
    assert_near(under, slide_point(&h, p), "pinch in");

    ctrl_wheel(&mut h, 1.0);
    assert!(h.state().canvas_scale() > pinched, "Ctrl/Cmd + wheel up zooms in");
    assert_near(under, slide_point(&h, p), "wheel in");

    ctrl_wheel(&mut h, -1.0);
    ctrl_wheel(&mut h, -1.0);
    assert!(h.state().canvas_scale() < pinched, "Ctrl/Cmd + wheel down zooms out");
    assert_near(under, slide_point(&h, p), "wheel out");

    h.event(Event::Zoom(0.8));
    h.run_steps(2);
    assert_near(under, slide_point(&h, p), "pinch out");

    // Zoomed out below the window size, the slide is centred again.
    h.event(Event::Zoom(0.25));
    h.run_steps(2);
    assert!(h.state().canvas_scale() < fit);
    let (canvas, slide) = (h.state().canvas_rect().unwrap(), h.state().slide_rect().unwrap());
    assert!((canvas.center() - slide.center()).length() < 1.0, "{canvas:?} {slide:?}");
}

/// Zoom In/Out (keys, buttons, slider) keeps the middle of the view where it is.
#[test]
fn zoom_commands_keep_the_middle_of_the_view() {
    let mut h = harness();
    let c = h.state().canvas_rect().unwrap().center();
    let mid = slide_point(&h, c);
    for _ in 0..4 {
        let before = h.state().canvas_scale();
        h.state_mut().run("view.zoomIn", json!({})).unwrap();
        h.run_steps(2);
        assert!(h.state().canvas_scale() > before, "zoom in zooms");
        assert_near(mid, slide_point(&h, c), "zoom in");
    }
    let before = h.state().canvas_scale();
    h.state_mut().run("view.zoomOut", json!({})).unwrap();
    h.run_steps(2);
    assert!(h.state().canvas_scale() < before, "zoom out zooms");
    assert_near(mid, slide_point(&h, c), "zoom out");
}

/// #830: when the Format or Animation Painter is armed, the cursor shows the copy icon so the user can see the tool is
/// waiting for a click.
#[test]
fn format_painter_sets_the_cursor() {
    let mut h = harness();
    h.hover_at(pos2(600.0, 400.0));
    h.run_steps(2);
    assert_ne!(h.output().platform_output.cursor_icon, egui::CursorIcon::Copy, "no painter is armed yet");
    h.state_mut().session.painter = Some((Default::default(), false));
    h.run_steps(3);
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::Copy, "the format painter arms the Copy cursor");
}

/// #830: the Animation Painter arms the same cursor.
#[test]
fn animation_painter_sets_the_cursor() {
    let mut h = harness();
    h.hover_at(pos2(600.0, 400.0));
    h.run_steps(2);
    assert_ne!(h.output().platform_output.cursor_icon, egui::CursorIcon::Copy, "no painter is armed yet");
    h.state_mut().session.anim_painter = Some((vec![], false));
    h.run_steps(3);
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::Copy, "the animation painter arms the Copy cursor");
}

fn app_with_table() -> (Harness<'static, SlideApp>, deckcraft_model::ShapeId) {
    let mut s = Session::with_new();
    let data = json!([["Hello world", "b"], ["c", ""]]);
    let r = s.execute("insert.table", &json!({"rows": 2, "cols": 2, "rect": [100.0, 100.0, 400.0, 80.0], "data": data})).unwrap();
    let id = deckcraft_model::ShapeId(r["id"].as_u64().unwrap() as u32);
    s.execute("edit.deselect", &json!({})).unwrap();
    let mut h = crate::test_harness::harness_with(s, Services::default(), Harness::builder().with_size(vec2(1200.0, 800.0)), |_| {});
    h.run_steps(2);
    (h, id)
}

/// Screen position of slide point (x, y).
fn screen(app: &SlideApp, x: f64, y: f64) -> Pos2 {
    app.canvas_view.to_screen(Point::new(x, y))
}

/// Press and release at `p`, 50 ms apart; two clicks at one point form a double click.
fn click(harness: &mut Harness<'static, SlideApp>, p: Pos2) {
    for pressed in [true, false] {
        let t = harness.ctx.input(|i| i.time) + 0.05;
        harness.input_mut().time = Some(t);
        harness.event(Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        harness.step();
    }
}

#[test]
fn sign_tools_format_the_selected_native_object() {
    let mut s = Session::with_new();
    s.execute("signtext.create", &json!({"text":"Apfel Brot", "width": 320, "x": 180, "y": 160})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.run_steps(5);
    for label in ["Fett", "Zentriert"] {
        h.get_by_label(label).click();
        h.run_steps(3);
    }
    let state = h.state_mut().run("format.state", json!({})).unwrap();
    assert_eq!(state["bold"], true);
    assert_eq!(state["align"], "ctr");
}

#[test]
fn the_sign_tab_leads_to_the_folder_settings_until_a_folder_is_set() {
    let mut h = crate::test_harness::harness(Session::with_new(), Services::default());
    h.state_mut().ui.tab = "Gebärden".into();
    h.run_steps(4);
    h.get_by_label("Gebärdenordner festlegen").click();
    h.run_steps(4);
    assert!(h.query_all_by_label("Icon-Ordner").next().is_some(), "the settings open on the folders");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    h.state_mut().ui.sign_library = Some(std::env::temp_dir().to_string_lossy().into_owned());
    h.run_steps(4);
    assert!(h.query_by_label("Gebärdenordner festlegen").is_none());
}

#[test]
fn typing_updates_images_without_moving_the_sign_tools() {
    let path = std::env::temp_dir().join(format!("educraft-live-signs-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let png = deckcraft_render::Image { width: 4, height: 4, pixels: [80, 140, 20, 255].repeat(16) }.to_png();
    std::fs::write(path.join("Apfel.png"), png).unwrap();
    let mut s = Session::with_new();
    s.execute("signtext.create", &json!({"text":"Brot", "width": 320, "x": 180, "y": 160})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.state_mut().ui.sign_library = Some(path.to_string_lossy().into_owned());
    h.run_steps(5);
    let anchor = h.get_by_label("Gebärdentext bearbeiten").rect();
    h.state_mut().run("text.edit", json!({})).unwrap();
    h.run_steps(2);
    h.event(Event::Text(" Äpfel ".into()));
    h.run_steps(25);
    std::fs::remove_dir_all(path).unwrap();
    let st = h.state().session.active().unwrap();
    let sign = st.shape(st.selection.shapes[0]).unwrap().sign_text.as_ref().unwrap();
    assert!(sign.text.contains("Äpfel"), "{}", sign.text);
    assert_eq!(sign.annotations.len(), 1);
    assert_eq!(sign.annotations[0].pictures[0].sign_id, "Apfel.png");
    assert_eq!(h.get_by_label("Gebärdentext bearbeiten").rect(), anchor);
}

/// The tools stayed where they were when the object was made wider, and lay over it.
#[test]
fn the_sign_tools_follow_the_object_and_keep_off_it() {
    let mut s = Session::with_new();
    s.execute("signtext.create", &json!({"text":"Brot", "width": 200, "x": 60, "y": 60})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.run_steps(4);
    let tools = |h: &Harness<'static, SlideApp>| h.get_by_label("Gebärdentext bearbeiten").rect().union(h.get_by_label("Abstand Bild–Text").rect());
    let frame = |h: &Harness<'static, SlideApp>| {
        let st = h.state().session.active().unwrap();
        let x = st.shape(st.selection.shapes[0]).unwrap().xfrm.unwrap();
        egui::Rect::from_two_pos(screen(h.state(), x.x, x.y), screen(h.state(), x.x + x.w, x.y + x.h))
    };
    // Pull the right handle, step by step as a hand does.
    let start = frame(&h).right_center();
    h.hover_at(start);
    h.run_steps(2);
    h.drag_at(start);
    h.run_steps(2);
    for step in 1..=5 {
        h.hover_at(start + vec2(60.0 * step as f32, 0.0));
        h.run_steps(2);
        assert!(!tools(&h).intersects(frame(&h)), "step {step}: {:?} over {:?}", tools(&h), frame(&h));
    }
    h.drop_at(start + vec2(300.0, 0.0));
    h.run_steps(3);
    assert!(frame(&h).right() > start.x + 200.0, "the drag widened it");
    let before = tools(&h);
    h.state_mut().run("signtext.set", json!({"lineSpacing": 3.0, "text": "Brot\nMilch"})).unwrap();
    h.run_steps(3);
    assert_eq!(tools(&h), before, "growing downwards beside the tools leaves them alone");
}

#[test]
fn keys_in_the_sign_tools_stay_in_their_field() {
    let mut s = Session::with_new();
    s.execute("signtext.create", &json!({"text":"Brot", "width": 320, "x": 180, "y": 160})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.run_steps(5);
    let zoom = h.state().canvas_view.zoom;
    let shapes = h.state().session.active().unwrap().shapes().len();
    let fields = [(Role::SpinButton, "Bildgröße"), (Role::SpinButton, "Schriftgröße")];
    for (role, label) in fields {
        h.get_by_role_and_label(role, label).click();
        h.run_steps(2);
        for key in [egui::Key::End, egui::Key::Backspace, egui::Key::Home, egui::Key::Delete] {
            h.key_press(key);
            h.run_steps(2);
        }
        h.key_press(egui::Key::F);
        h.event(Event::Text("f".into()));
        h.run_steps(3);
        let st = h.state().session.active().unwrap();
        assert_eq!(st.shapes().len(), shapes, "{label}");
        assert!((h.state().canvas_view.zoom - zoom).abs() < 1e-9, "{label}");
    }
    let st = h.state().session.active().unwrap();
    assert_eq!(st.shape(st.selection.shapes[0]).unwrap().sign_text.as_ref().unwrap().text, "Brot");
}

#[test]
fn dragging_a_sign_value_shows_at_once_and_is_one_undo_step() {
    let mut s = Session::with_new();
    s.execute("signtext.create", &json!({"text":"Brot", "width": 320, "x": 180, "y": 160, "framed": true})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.run_steps(5);
    let radius = |h: &egui_kittest::Harness<'_, SlideApp>| {
        let st = h.state().session.active().unwrap();
        st.shape(st.selection.shapes[0]).unwrap().sign_text.as_ref().unwrap().corner_radius
    };
    let steps = |h: &egui_kittest::Harness<'_, SlideApp>| h.state().session.active().unwrap().history.undo.len();
    let (first, before) = (radius(&h), steps(&h));
    let at = h.get_by_role_and_label(Role::SpinButton, "Eckradius").rect().left_center() + egui::vec2(12.0, 0.0);
    h.hover_at(at);
    h.run_steps(2);
    h.drag_at(at);
    h.run_steps(2);
    let mut seen = vec![first];
    for x in [15.0, 30.0, 45.0] {
        h.hover_at(at + egui::vec2(x, 0.0));
        h.run_steps(2);
        seen.push(radius(&h));
    }
    h.drop_at(at + egui::vec2(45.0, 0.0));
    h.run_steps(3);
    assert!(seen.windows(2).skip(1).all(|pair| pair[0] < pair[1]), "{seen:?}");
    assert_eq!(steps(&h), before + 1);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(radius(&h), first);
}

#[test]
fn the_sign_text_button_starts_typing_with_live_pictures() {
    let path = std::env::temp_dir().join(format!("educraft-typed-signs-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let png = deckcraft_render::Image { width: 4, height: 4, pixels: [80, 140, 20, 255].repeat(16) }.to_png();
    std::fs::write(path.join("Apfel.png"), png).unwrap();
    let mut h = crate::test_harness::harness(Session::with_new(), Services::default());
    h.state_mut().ui.sign_library = Some(path.to_string_lossy().into_owned());
    h.state_mut().ui.tab = "Gebärden".into();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Gebärdentext").click();
    h.run_steps(4);
    h.event(Event::Text("Apfel".into()));
    h.run_steps(25);
    std::fs::remove_dir_all(path).unwrap();
    let st = h.state().session.active().unwrap();
    assert!(st.selection.text.is_some(), "the caret stays in the text");
    let sign = st.shape(st.selection.shapes[0]).unwrap().sign_text.as_ref().unwrap();
    assert_eq!(sign.text, "Apfel");
    assert_eq!(sign.annotations.len(), 1);
}

#[test]
fn double_clicking_sign_text_types_on_the_slide_and_adds_pictures() {
    let path = std::env::temp_dir().join(format!("educraft-inline-signs-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let png = deckcraft_render::Image { width: 4, height: 4, pixels: [80, 140, 20, 255].repeat(16) }.to_png();
    std::fs::write(path.join("Apfel.png"), png).unwrap();
    let mut s = Session::with_new();
    let id = s.execute("signtext.create", &json!({"text":"Brot", "width": 320, "x": 180, "y": 160})).unwrap()["id"].clone();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.state_mut().ui.sign_library = Some(path.to_string_lossy().into_owned());
    h.run_steps(3);
    let p = h.get_by_role_and_label(Role::Button, "Gebärden zur Auswahl · Brot, keine Gebärde gefunden").rect().center();
    click(&mut h, p);
    click(&mut h, p);
    // Let the clock run on after the clicks set it.
    h.input_mut().time = None;
    h.run_steps(3);
    assert!(h.query_by_label("Für dieses Wort wurde keine weitere Gebärde gefunden.").is_none());
    h.key_press(egui::Key::End);
    h.run_steps(2);
    h.event(Event::Text(" Apfel".into()));
    h.run_steps(25);
    std::fs::remove_dir_all(path).unwrap();
    let st = h.state().session.active().unwrap();
    assert!(st.selection.text.is_some(), "the lookup must not end typing");
    let sign = st.shapes().iter().find(|sh| json!(sh.id) == id).unwrap().sign_text.as_ref().unwrap();
    assert_eq!(sign.text, "Brot Apfel");
    assert_eq!(sign.annotations.iter().map(|a| &sign.text[a.start..a.end]).collect::<Vec<_>>(), ["Apfel"]);
}

#[test]
fn the_sign_popup_searches_while_typing_and_hides_a_sign() {
    let path = std::env::temp_dir().join(format!("educraft-search-signs-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    for (name, shade) in [("Brot", 10), ("Apfel", 80), ("Apfelbaum", 120)] {
        let png = deckcraft_render::Image { width: 4, height: 4, pixels: [shade, 140, 20, 255].repeat(16) }.to_png();
        std::fs::write(path.join(format!("{name}.png")), png).unwrap();
    }
    let mut s = Session::with_new();
    s.execute("signtext.create", &json!({"text":"Brot", "width": 320, "x": 180, "y": 160})).unwrap();
    s.execute("signtext.set", &json!({"library": path})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.state_mut().ui.sign_library = Some(path.to_string_lossy().into_owned());
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Gebärden zur Auswahl · Brot").click();
    h.run_steps(3);
    let first = |h: &Harness<'static, SlideApp>| {
        let st = h.state().session.active().unwrap();
        st.shape(st.selection.shapes[0]).unwrap().sign_text.as_ref().unwrap().annotations[0].clone()
    };
    for (label, hidden) in [("Gebärde ausblenden", true), ("Gebärde einblenden", false)] {
        h.get_by_role_and_label(Role::Button, label).click();
        h.run_steps(3);
        assert_eq!(first(&h).hidden, hidden);
    }
    // Clicking the word again opens the search ready to type in.
    h.get_by_role_and_label(Role::Button, "× Schließen").click();
    h.run_steps(3);
    assert!(h.query_by_label("Gebärden suchen").is_none());
    h.get_by_role_and_label(Role::Button, "Gebärden zur Auswahl · Brot").click();
    h.run_steps(3);
    for letter in ["a", "p", "f"] {
        h.event(Event::Text(letter.into()));
        h.run_steps(2);
    }
    h.run_steps(12);
    h.get_by_label("Beste Treffer");
    h.get_by_role_and_label(Role::Button, "Apfel");
    h.get_by_role_and_label(Role::Button, "Apfelbaum").click();
    h.run_steps(3);
    std::fs::remove_dir_all(path).unwrap();
    assert_eq!(first(&h).pictures[0].sign_id, "Apfelbaum.png");
    assert!(h.query_by_label("Beste Treffer").is_none());
}

#[test]
fn a_sign_pinned_on_a_recipe_page_serves_the_other_rows_and_the_cover() {
    let path = std::env::temp_dir().join(format!("educraft-recipe-pins-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let png = deckcraft_render::Image { width: 4, height: 4, pixels: [10, 140, 20, 255].repeat(16) }.to_png();
    std::fs::write(path.join("Freude.png"), png).unwrap();
    let mut s = Session::with_new();
    s.execute("signtable.create", &json!({"rows": 2})).unwrap();
    for (row, text) in [(0, "freut"), (1, "gefreut")] {
        s.execute("text.edit", &json!({"cell": [row, 1]})).unwrap();
        s.type_text(text).unwrap();
    }
    s.execute("text.exit", &json!({})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.state_mut().ui.sign_library = Some(path.to_string_lossy().into_owned());
    h.run_steps(3);
    let signs = |h: &Harness<'static, SlideApp>| {
        let st = h.state().session.active().unwrap();
        let deckcraft_model::ShapeKind::Table(table) = &st.shape(st.selection.shapes[0]).unwrap().kind else { panic!("a table") };
        table.sign_cells().map(|(_, sign)| sign.annotations.len()).collect::<Vec<_>>()
    };
    h.get_by_role_and_label(Role::Button, "Gebärden zur Auswahl · freut, keine Gebärde gefunden").click();
    h.run_steps(3);
    h.event(Event::Text("freude".into()));
    h.run_steps(14);
    h.get_by_role_and_label(Role::Button, "Immer zeigen für „freuen“: Freude").click();
    h.run_steps(3);
    assert_eq!(signs(&h), [1, 1]);
    h.state_mut().run("signcover.create", json!({"heading": "freut"})).unwrap();
    h.state_mut().run("signtext.refresh", json!({"library": path})).unwrap();
    std::fs::remove_dir_all(&path).unwrap();
    assert_eq!(signs(&h)[0], 1);
}

#[test]
fn a_pinned_sign_is_kept_for_its_word_and_listed() {
    let path = std::env::temp_dir().join(format!("educraft-pinned-signs-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    for (name, shade) in [("Freude", 10), ("Schulhof", 80)] {
        let png = deckcraft_render::Image { width: 4, height: 4, pixels: [shade, 140, 20, 255].repeat(16) }.to_png();
        std::fs::write(path.join(format!("{name}.png")), png).unwrap();
    }
    let mut s = Session::with_new();
    s.execute("signtext.create", &json!({"text":"freut gefreut", "width": 320, "x": 180, "y": 160})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.state_mut().ui.sign_library = Some(path.to_string_lossy().into_owned());
    h.run_steps(3);
    let type_into = |h: &mut Harness<'static, SlideApp>, field: &str, text: &str| {
        h.get_by_label(field).click();
        h.run_steps(2);
        h.event(Event::Text(text.into()));
        h.run_steps(14);
    };
    let shown = |h: &Harness<'static, SlideApp>| {
        let st = h.state().session.active().unwrap();
        let sign = st.shape(st.selection.shapes[0]).unwrap().sign_text.as_ref().unwrap();
        sign.annotations.iter().map(|a| a.pictures[0].sign_id.clone()).collect::<Vec<_>>()
    };
    let kept = || std::fs::read_to_string(path.join("gebaerden_ausnahmen.txt")).unwrap_or_default();
    h.get_by_role_and_label(Role::Button, "Gebärden zur Auswahl · freut, keine Gebärde gefunden").click();
    h.run_steps(3);
    type_into(&mut h, "Gebärden suchen", "freude");
    h.get_by_role_and_label(Role::Button, "Immer zeigen für „freuen“: Freude").click();
    h.run_steps(3);
    assert!(kept().contains("freuen|Freude.png"), "{}", kept());
    assert_eq!(shown(&h), ["Freude.png", "Freude.png"], "the other form of the word gets the sign too");

    h.get_by_role_and_label(Role::Button, "Eigene Zuordnungen").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "freuen: Andere Gebärde wählen");
    h.get_by_role_and_label(Role::Button, "Neue Zuordnung").click();
    h.run_steps(3);
    type_into(&mut h, "Wort", "Pausenhof");
    type_into(&mut h, "Gebärde suchen", "schul");
    h.get_by_role_and_label(Role::Button, "Schulhof").click();
    h.run_steps(4);
    assert!(kept().contains("Pausenhof|Schulhof.png"), "{}", kept());
    h.get_by_role_and_label(Role::Button, "freuen: Zuordnung löschen").click();
    h.run_steps(4);
    assert!(h.query_by_label("freuen: Zuordnung löschen").is_none());
    assert!(!kept().contains("freuen"), "{}", kept());
    std::fs::remove_dir_all(&path).unwrap();
}

/// The click deselected the object before its tools read the number, which was lost.
#[test]
fn a_click_on_the_slide_keeps_a_number_typed_in_the_sign_tools() {
    for (label, digits, escape) in [("Schriftgröße", "33", false), ("Bildgröße", "150", false), ("Schriftgröße", "33", true)] {
        let mut s = Session::with_new();
        s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
        s.execute("signtext.create", &json!({"text": "Brot", "width": 320, "x": 180, "y": 160})).unwrap();
        let mut h = crate::test_harness::harness(s, Services::default());
        h.run_steps(3);
        let look = |h: &Harness<'static, SlideApp>| {
            let sign = h.state().session.active().unwrap().shapes()[0].sign_text.clone().unwrap();
            (sign.styles.first().and_then(|style| style.props.size), sign.picture_scale)
        };
        let (before, steps) = (look(&h), h.state().session.active().unwrap().history.undo.len());
        // On the reach of the handles, where the press must not become part of the change.
        let x = h.state().session.active().unwrap().shapes()[0].xfrm.unwrap();
        let at = screen(h.state(), x.x + 60.0, x.y) - vec2(0.0, 8.0);
        h.get_by_role_and_label(Role::SpinButton, label).click();
        h.run_steps(2);
        h.event(Event::Text(digits.into()));
        h.run_steps(2);
        if escape {
            h.key_press(egui::Key::Escape);
            h.run_steps(2);
        }
        click(&mut h, at);
        h.run_steps(3);
        let st = h.state().session.active().unwrap();
        assert!(st.selection.shapes.is_empty(), "{label}: one click deselects");
        assert_eq!(st.history.undo.len(), steps + usize::from(!escape), "{label}");
        let mut expected = before;
        match (escape, label) {
            (true, _) => {}
            (false, "Schriftgröße") => expected.0 = Some(33.0),
            _ => expected.1 = 1.5,
        }
        assert_eq!(look(&h), expected, "{label}, escape {escape}");
    }
}

/// Open the frame colours of the sign tools and pick one by its hex number.
fn pick_frame_color(h: &mut Harness<'static, SlideApp>, hex: &str) {
    h.get_by_role_and_label(Role::Button, "Rahmenfarbe").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::TextInput, "More Colors…").click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(Event::Text(hex.into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
}

#[test]
fn the_sign_tools_colour_the_whole_background_and_the_frame() {
    let mut s = Session::with_new();
    s.execute("signtext.create", &json!({"text": "Brot", "width": 320, "x": 180, "y": 160})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.run_steps(3);
    let shape = |h: &Harness<'static, SlideApp>| h.state().session.active().and_then(|st| st.shape(st.selection.shapes[0])).unwrap().clone();
    assert!(h.query_by_role_and_label(Role::Button, "Rahmenfarbe").is_none(), "there is no frame to colour yet");
    h.get_by_role_and_label(Role::Button, "Rahmen").click();
    h.run_steps(3);
    let before = shape(&h);
    h.get_by_role_and_label(Role::Button, "Hintergrundfarbe").click();
    h.run_steps(3);
    pick_frame_color(&mut h, "2E8B57");
    let after = shape(&h);
    assert!(matches!(after.fill, Some(deckcraft_model::Fill::Solid { .. })));
    assert_eq!(after.sign_text, before.sign_text, "the words keep their look");
    let place = |h: &Harness<'static, SlideApp>| {
        let shapes = h.state().session.active().unwrap().shapes();
        shapes.iter().position(|shape| shape.id == after.id).unwrap()
    };
    let front = place(&h);
    h.get_by_role_and_label(Role::Button, "Eine Ebene nach hinten").click();
    h.run_steps(3);
    assert_eq!(place(&h) + 1, front);
    h.get_by_role_and_label(Role::Button, "Eine Ebene nach vorn").click();
    h.run_steps(3);
    assert_eq!(place(&h), front);
    let (old, new) = (before.line.unwrap(), after.line.unwrap());
    assert_ne!(new.fill, old.fill);
    assert_eq!(new.width, old.width);
}

/// A click beside the frame, on the reach of its handles or on the turn handle, left the object selected.
#[test]
fn one_click_beside_a_sign_text_deselects_it() {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
    let id = s.execute("signtext.create", &json!({"text": "Brot", "width": 320, "x": 180, "y": 160})).unwrap()["id"].clone();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.run_steps(3);
    let frame = |h: &Harness<'static, SlideApp>| {
        let st = h.state().session.active().unwrap();
        let shape = st.shapes().iter().find(|shape| json!(shape.id) == id).unwrap();
        shape.xfrm.unwrap()
    };
    let before = frame(&h);
    let (top, bottom) = (screen(h.state(), before.x, before.y), screen(h.state(), before.x + before.w, before.y + before.h));
    let middle = (top.x + bottom.x) / 2.0;
    let turn = screen(h.state(), before.x + before.w / 2.0, before.y) - vec2(0.0, 24.0);
    let beside = [pos2(middle, bottom.y + 8.0), pos2(top.x + 60.0, top.y - 8.0), pos2(top.x - 7.0, top.y - 7.0), turn, pos2(middle, bottom.y + 60.0)];
    for typing in [false, true] {
        for at in beside {
            h.state_mut().run("edit.select", json!({"id": id})).unwrap();
            if typing {
                h.state_mut().run("text.edit", json!({})).unwrap();
            }
            // Apart from the click before, or the two would be a double click.
            h.input_mut().time = Some(h.ctx.input(|input| input.time) + 1.0);
            h.run_steps(2);
            click(&mut h, at);
            h.run_steps(2);
            let st = h.state().session.active().unwrap();
            assert!(st.selection.shapes.is_empty() && st.selection.text.is_none(), "typing {typing}, click at {at:?}");
            assert_eq!(frame(&h), before);
        }
    }
}

#[test]
fn clicking_a_selected_sign_word_opens_its_choices() {
    let mut s = Session::with_new();
    s.execute("signtext.create", &json!({"text":"Apfel Brot", "width": 320, "x": 180, "y": 160})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.run_steps(3);
    h.get_by_label("Gebärdentext bearbeiten");
    for label in ["Schriftgröße", "Zeilenabstand", "Abstand Bild–Text", "Bildgröße", "Wortabstand"] {
        h.get_by_role_and_label(Role::SpinButton, label);
    }
    // The upper arrow at the end of a field steps its value up.
    let field = h.get_by_role_and_label(Role::SpinButton, "Wortabstand").rect();
    click(&mut h, field.right_top() + egui::vec2(-8.0, 6.0));
    h.run_steps(3);
    let st = h.state().session.active().unwrap();
    assert!(st.shape(st.selection.shapes[0]).unwrap().sign_text.as_ref().unwrap().word_spacing > 1.0);
    let st = h.state().session.active().unwrap();
    let shape = st.shape(st.selection.shapes[0]).unwrap();
    let x = shape.xfrm.unwrap();
    let sign = shape.sign_text.as_ref().unwrap();
    let ctx = deckcraft_model::resolve::Ctx::for_slide(&st.doc, st.current_slide().unwrap()).unwrap();
    let layout = deckcraft_render::sign_text::layout(&ctx, sign);
    let word = layout.words[0].1;
    let p = screen(h.state(), x.x + (word.x0 + word.x1) / 2.0, x.y + (word.y0 + word.y1) / 2.0);
    click(&mut h, p);
    h.run_steps(3);
    h.get_by_label("Gebärden zur Auswahl");
    h.get_by_label("Wähle zuerst einen Gebärdenordner aus.");
    let close = h.get_by_role_and_label(Role::Button, "× Schließen");
    assert!(close.rect().left() > h.get_by_label("Gebärden zur Auswahl").rect().right());
    close.click();
    h.run_steps(3);
    assert!(h.query_by_label("Wähle zuerst einen Gebärdenordner aus.").is_none());
}

/// The first empty placeholder and the paragraph after Enter keep a list marker and indent.
#[test]
fn empty_bullet_preview_follows_click_type_enter_and_toggle() {
    let mut h = harness();
    h.state_mut().run("slide.new", json!({"layout": "titleAndContent"})).unwrap();
    h.run_steps(3);
    let st = h.state().session.active().unwrap();
    let sh =
        st.shapes().iter().find(|s| s.ph_type() == Some(deckcraft_model::PhType::Body) || s.ph_type() == Some(deckcraft_model::PhType::Obj)).unwrap();
    let id = sh.id;
    let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, sh);
    let p = screen(h.state(), x.x + 40.0, x.y + 20.0);
    click(&mut h, p);
    h.run_steps(3);
    let caret = |h: &Harness<'_, SlideApp>| {
        let st = h.state().session.active().unwrap();
        let ts = st.selection.text.as_ref().expect("click starts typing");
        assert_eq!(ts.shape, id);
        deckcraft_engine::cmd::text::caret_line(st, ts).unwrap().0
    };
    let first = caret(&h);
    let first_text = "First point";
    h.event(Event::Text(first_text.into()));
    h.run_steps(3);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    let second = caret(&h);
    assert!((first.x - second.x).abs() < 0.01, "empty lines retain the bullet indent");
    assert!(second.y > first.y);
    let st = h.state().session.active().unwrap();
    let ts = st.selection.text.as_ref().unwrap();
    let layout = deckcraft_engine::cmd::text::layout_for(st, ts).unwrap();
    assert_eq!(layout.empty_bullets.len(), 1);
    assert_eq!(layout.empty_bullets[0].para, ts.caret.0);
    let renders = h.state().picture.canvas_renders;
    h.state_mut().run("text.exit", json!({})).unwrap();
    h.run_steps(3);
    assert!(h.state().picture.canvas_renders > renders, "leaving text editing refreshes the marker texture");
    h.state_mut().run("text.edit", json!({"id": id, "at": [1, 0]})).unwrap();
    h.run_steps(3);
    let second_text = "Second point";
    h.event(Event::Text(second_text.into()));
    h.run_steps(3);
    let st = h.state().session.active().unwrap();
    let ts = st.selection.text.as_ref().unwrap();
    assert_eq!(deckcraft_engine::cmd::text::body_of(st, ts).unwrap().text(), format!("{first_text}\n{second_text}"));
    assert!(deckcraft_engine::cmd::text::layout_for(st, ts).unwrap().empty_bullets.is_empty());
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    h.state_mut().run("format.bullets", json!({})).unwrap();
    h.run_steps(3);
    let st = h.state().session.active().unwrap();
    assert!(deckcraft_engine::cmd::text::layout_for(st, st.selection.text.as_ref().unwrap()).unwrap().empty_bullets.is_empty());
}

/// Double-clicking a table cell edits it with the caret drawn in that cell, where clicked.
#[test]
fn double_click_in_a_table_cell_shows_the_caret_there() {
    let (mut harness, id) = app_with_table();
    let p = screen(harness.state(), 400.0, 160.0);
    harness.hover_at(p);
    harness.step();
    click(&mut harness, p);
    click(&mut harness, p);
    harness.run_steps(2);
    let st = harness.state().session.active().unwrap();
    let ts = st.selection.text.clone().expect("editing the cell");
    assert_eq!((ts.shape, ts.cell), (id, Some((1, 1))));
    assert!(!ts.is_range(), "no range in the empty cell");
    let (top, bottom) = deckcraft_engine::cmd::text::caret_line(st, &ts).expect("the cell's text has a caret");
    for q in [top, bottom] {
        assert!(q.x > 300.0 && q.x < 500.0 && q.y >= 140.0 && q.y <= 180.0, "caret {q:?} outside cell (1, 1)");
    }
    let p = screen(harness.state(), 110.0, 120.0);
    click(&mut harness, p);
    harness.run_steps(1);
    let st = harness.state().session.active().unwrap();
    let ts = st.selection.text.clone().unwrap();
    assert_eq!((ts.cell, ts.caret), (Some((0, 0)), (0, 0)));
    let (top, _) = deckcraft_engine::cmd::text::caret_line(st, &ts).unwrap();
    assert!(top.x > 100.0 && top.x < 120.0 && top.y >= 100.0 && top.y < 140.0, "caret {top:?} at the start of cell (0, 0)");
}

/// Table borders show a resize cursor and drag to resize columns.
#[test]
fn table_borders_resize_with_the_pointer() {
    let (mut harness, id) = app_with_table();
    let p = screen(harness.state(), 300.0, 120.0);
    harness.hover_at(p);
    harness.step();
    harness.step();
    assert_eq!(harness.output().platform_output.cursor_icon, egui::CursorIcon::ResizeColumn);
    let q = screen(harness.state(), 340.0, 120.0);
    harness.drag_at(p);
    harness.step();
    for k in 1..=4 {
        harness.hover_at(p + (q - p) * k as f32 / 4.0);
        harness.step();
    }
    harness.drop_at(q);
    harness.run_steps(2);
    let st = harness.state().session.active().unwrap();
    let deckcraft_model::ShapeKind::Table(t) = &st.shape(id).unwrap().kind else { panic!("not a table") };
    assert!((t.cols[0] - 240.0).abs() < 0.5 && (t.cols[1] - 160.0).abs() < 0.5, "{:?}", t.cols);
}

/// Escape over a held line press cancels the drag: no line is inserted, then or at the release, and no undo step.
#[test]
fn escape_during_a_line_drag_inserts_no_line() {
    let (mut harness, _) = app_with_table();
    let shapes = |h: &Harness<'_, SlideApp>| h.state().session.active().unwrap().shapes().len();
    let undo = |h: &Harness<'_, SlideApp>| h.state().session.active().unwrap().history.undo.len();
    let (before, undone) = (shapes(&harness), undo(&harness));
    harness.state_mut().session.set_tool(deckcraft_engine::ToolKind::Shape { preset: "line".into() });
    let (p, q) = (screen(harness.state(), 450.0, 250.0), screen(harness.state(), 600.0, 330.0));
    harness.hover_at(p);
    harness.step();
    harness.drag_at(p);
    harness.step();
    for k in 1..=4 {
        harness.hover_at(p + (q - p) * k as f32 / 4.0);
        harness.step();
    }
    assert!(harness.state().session.tool.preview.is_some(), "the line shows its preview while drawn");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    harness.drop_at(q);
    harness.run_steps(2);
    assert!(harness.state().session.tool.preview.is_none(), "the cancelled line leaves no preview");
    assert_eq!(shapes(&harness), before, "no line is inserted");
    assert_eq!(undo(&harness), undone, "and no undo step is added");
}

fn right_click(h: &mut Harness<'_, SlideApp>, pos: Pos2) {
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    h.run_steps(2);
}

/// A rectangle in point editing, its outline opened at the first vertex when `open_path`, with canvas menu
/// input confined to one pass.
fn edit_points_harness(open_path: bool) -> Harness<'static, SlideApp> {
    let mut h = harness();
    h.ctx.on_end_pass(
        "canvas menu second pass",
        Arc::new(|ui| {
            if ui.ctx().current_pass_index() == 0 {
                ui.ctx().request_discard("canvas menu input belongs to one pass");
            }
        }),
    );
    h.state_mut().run("slide.layout", json!({"layout": "blank"})).unwrap();
    h.state_mut().run("shape.insert", json!({"preset": "rect", "rect": [200, 150, 300, 200]})).unwrap();
    h.state_mut().run("shape.editPoints", json!({"on": true})).unwrap();
    if open_path {
        h.state_mut().run("shape.openPath", json!({"path": 0, "index": 0})).unwrap();
    }
    h.run_steps(3);
    h
}

/// The edited shape's `shape.points` answer and its first path's vertices.
fn path_points(h: &mut Harness<'_, SlideApp>) -> (Value, Vec<Point>) {
    let value = h.state_mut().session.execute("shape.points", &json!({})).unwrap();
    let vertices = value["paths"][0].as_array().unwrap().iter().map(|p| Point::new(p[0].as_f64().unwrap(), p[1].as_f64().unwrap())).collect();
    (value, vertices)
}

/// A point-editing menu command and the geometry it is asked for.
#[derive(Clone, Copy, Debug)]
enum Case {
    Curve,
    Add,
    OpenSegment,
    OpenVertex,
    DeleteSegment,
    DisabledDelete,
    CloseVertex,
    DeleteVertex,
}

impl Case {
    /// The slide point right-clicked on the rectangle with vertices `original`, and the menu row's label and role.
    fn target(self, original: &[Point]) -> (Point, &'static str, Role) {
        match self {
            Case::Curve => (Point::new(500.0, 250.0), "Curved Segment", Role::MenuItemRadio),
            Case::Add => (Point::new(275.0, 150.0), "Add Point", Role::MenuItem),
            Case::OpenSegment => (Point::new(500.0, 250.0), "Open Path", Role::MenuItem),
            Case::OpenVertex => (original[2], "Open Path", Role::MenuItem),
            Case::DeleteSegment | Case::DisabledDelete => (Point::new(500.0, 250.0), "Delete Segment", Role::MenuItem),
            Case::CloseVertex => (original[0], "Close Path", Role::MenuItem),
            Case::DeleteVertex => (original[1], "Delete Point", Role::MenuItem),
        }
    }
}

/// Segment menus use the pointer's parameter and the segment's start, and renumbering drops stale picks.
#[test]
fn edit_points_segment_menu_adds_points_and_deletes_segments() {
    for case in [
        Case::Curve,
        Case::Add,
        Case::OpenSegment,
        Case::OpenVertex,
        Case::DeleteSegment,
        Case::DisabledDelete,
        Case::CloseVertex,
        Case::DeleteVertex,
    ] {
        let mut h = edit_points_harness(matches!(case, Case::DisabledDelete | Case::CloseVertex));
        let (before, original) = path_points(&mut h);
        let (at, label, role) = case.target(&original);
        let p = screen(h.state(), at.x, at.y);
        let asked = slide_point(&h, p);
        right_click(&mut h, p);
        let picks = (h.state().session.tool.edit_segment, h.state().session.tool.edit_vertex);
        assert!(picks.0.is_some() || picks.1.is_some(), "{case:?}: the right click picks geometry");
        if matches!(case, Case::DisabledDelete) {
            assert!(h.get_by_role_and_label(role, label).accesskit_node().is_disabled(), "an open path cannot lose a segment");
            continue;
        }
        assert!(!h.get_by_role_and_label(role, label).accesskit_node().is_disabled(), "{case:?}: the command is available");
        h.get_by_role_and_label(role, label).click();
        h.run_steps(3);
        let (after, result) = path_points(&mut h);
        match case {
            Case::Curve => {
                let (path, index) = picks.0.unwrap();
                assert_ne!(after["segments"][path][index], before["segments"][path][index], "the picked segment becomes curved");
                assert_eq!(result, original, "changing segment type preserves vertices");
                assert_eq!((h.state().session.tool.edit_segment, h.state().session.tool.edit_vertex), picks, "segment type preserves indices");
            }
            Case::Add => {
                assert!(result.len() > original.len());
                let added = result.iter().find(|p| !original.contains(p)).expect("a new vertex");
                assert!(
                    added.distance(Point::new(f64::from(asked.x), f64::from(asked.y))) < 1.0,
                    "the new point follows the pointer, not the midpoint"
                );
            }
            Case::OpenSegment | Case::OpenVertex => {
                // Rectangle vertices run top-left, top-right, bottom-right, bottom-left.
                // Its right edge ends at 2 but opens at 1; a vertex opens at itself.
                let start = if matches!(case, Case::OpenSegment) { original[1] } else { at };
                assert_eq!(result.first(), Some(&start));
                assert_eq!(result.first(), result.last(), "opening duplicates the cut point as the two ends");
                assert!(result.len() > original.len());
                assert!(after["segments"][0][0].is_null(), "the first vertex ends no segment on an open path");
            }
            Case::DeleteSegment | Case::DisabledDelete => {
                assert_eq!(result.first(), Some(&original[2]), "the remaining outline starts at the removed edge's end");
                assert_eq!(result.last(), Some(&original[1]), "and ends at the removed edge's start");
                assert!(after["segments"][0][0].is_null());
            }
            Case::CloseVertex => {
                assert!(result.len() < original.len(), "closing merges coincident ends");
                assert!(!after["segments"][0][0].is_null(), "the closing edge ends at the first vertex");
            }
            Case::DeleteVertex => {
                assert!(result.len() < original.len());
                assert!(!result.contains(&at), "the picked vertex is removed");
            }
        }
        assert_command_settled(&h, case);
    }
}

/// After `case`'s command: a renumbering command cleared both picks, and the menu closed.
fn assert_command_settled(h: &Harness<'_, SlideApp>, case: Case) {
    if !matches!(case, Case::Curve) {
        assert!(
            h.state().session.tool.edit_segment.is_none() && h.state().session.tool.edit_vertex.is_none(),
            "{case:?}: renumbering clears both picks"
        );
    }
    assert!(h.state().canvas_menu.is_none(), "a picked command closes the menu across the second pass");
}

/// The menu follows live selection and text state, including a repeated word's actual character range.
#[test]
fn canvas_menu_rows_follow_the_selection() {
    #[derive(Clone, Copy, Debug)]
    enum Case {
        Text,
        Shape,
        Line,
        Picture,
        Several,
        Locked,
        Empty,
        Repeated,
    }
    for case in [Case::Text, Case::Shape, Case::Line, Case::Picture, Case::Several, Case::Locked, Case::Empty, Case::Repeated] {
        let mut h = harness();
        h.state_mut().run("slide.layout", json!({"layout": "blank"})).unwrap();
        let word = "is";
        let text = format!("Heading\n{word}\u{a0}{word} good");
        let id = if matches!(case, Case::Empty) {
            None
        } else {
            let inserted = if matches!(case, Case::Picture) {
                // This fixture's pixels are generated here and belong to this test.
                let png = deckcraft_render::Image { width: 1, height: 1, pixels: vec![80, 120, 160, 255] }.to_png();
                h.state_mut()
                    .run(
                        "insert.picture",
                        json!({"name": "menu.png", "data": deckcraft_engine::cmd::base64_encode(&png), "rect": [200, 150, 300, 200]}),
                    )
                    .unwrap()
            } else if matches!(case, Case::Line) {
                h.state_mut().run("shape.insert", json!({"preset": "line", "rect": [200, 250, 300, 0]})).unwrap()
            } else {
                h.state_mut().run("shape.insert", json!({"preset": "rect", "rect": [200, 150, 300, 200]})).unwrap()
            };
            Some(deckcraft_model::ShapeId(inserted["id"].as_u64().unwrap() as u32))
        };
        match case {
            Case::Text => {
                h.state_mut().run("text.set", json!({"id": id.unwrap(), "text": "Selected text"})).unwrap();
                h.state_mut().run("text.edit", json!({"id": id.unwrap()})).unwrap();
            }
            Case::Several => {
                let other = h.state_mut().run("shape.insert", json!({"preset": "ellipse", "rect": [550, 150, 100, 100]})).unwrap()["id"].clone();
                h.state_mut().run("edit.select", json!({"ids": [id.unwrap(), other]})).unwrap();
            }
            Case::Locked => {
                h.state_mut().run("shape.lock", json!({"locked": true})).unwrap();
            }
            Case::Repeated => {
                h.state_mut().run("text.set", json!({"id": id.unwrap(), "text": text})).unwrap();
            }
            _ => {}
        }
        h.run_steps(3);
        let p = if matches!(case, Case::Repeated) {
            let st = h.state().session.active().unwrap().clone();
            h.state_mut().squiggles.disabled = false;
            h.state_mut().squiggles.settle(&st);
            let para = &st.shape(id.unwrap()).unwrap().text.as_ref().unwrap().paragraphs[1];
            let repeated = deckcraft_engine::spell::repeated(para, "en-US").into_iter().next().unwrap();
            let (a, b) = deckcraft_engine::cmd::text::range_underlines(&st, id.unwrap(), &[(1, repeated.start, repeated.end)])[0];
            screen(h.state(), (a.x + b.x) / 2.0, a.y - 2.0)
        } else {
            let at = if matches!(case, Case::Empty) { Point::new(700.0, 420.0) } else { Point::new(350.0, 250.0) };
            screen(h.state(), at.x, at.y)
        };
        right_click(&mut h, p);
        let shape_menu = !matches!(case, Case::Text | Case::Empty);
        for (role, label, present) in [
            (Role::MenuItem, "Edit Text", shape_menu),
            (Role::MenuItem, "Edit Points", shape_menu && !matches!(case, Case::Line | Case::Several)),
            (Role::MenuItem, "Change Picture…", matches!(case, Case::Picture)),
            (Role::MenuItem, "Lock", shape_menu && !matches!(case, Case::Locked)),
            (Role::MenuItem, "Unlock", matches!(case, Case::Locked)),
            (Role::MenuItemCheckBox, "Bullets", matches!(case, Case::Text)),
            (Role::MenuItem, "Layout", matches!(case, Case::Empty)),
            (Role::MenuItem, "Delete Repeated Word", matches!(case, Case::Repeated)),
        ] {
            assert_eq!(h.query_by_role_and_label(role, label).is_some(), present, "{case:?}: {label}");
        }
        if matches!(case, Case::Repeated) {
            let picked = h.state().squiggles.menu_word.as_ref().unwrap();
            let from = picked.delete_from.unwrap();
            let start = picked.start;
            let end = start + picked.word.chars().count();
            let before = h.state().session.active().unwrap().shape(id.unwrap()).unwrap().text.as_ref().unwrap().clone();
            let paragraph = before.paragraphs[1].text();
            assert_eq!(picked.word, paragraph.chars().skip(start).take(end - start).collect::<String>());
            let expected: String = paragraph.chars().take(from).chain(paragraph.chars().skip(end)).collect();
            h.get_by_role_and_label(Role::MenuItem, "Delete Repeated Word").click();
            h.run_steps(3);
            let after = h.state().session.active().unwrap().shape(id.unwrap()).unwrap().text.as_ref().unwrap();
            assert_ne!(after.paragraphs[1].text(), paragraph, "the repeated word and its gap are removed");
            assert_eq!(after.paragraphs[1].text(), expected, "spellingChange uses the original nonbreaking gap");
            assert_eq!(after.paragraphs[0].text(), before.paragraphs[0].text(), "the command addresses the picked paragraph");
            assert!(h.state().squiggles.menu_word.is_none());
        }
    }
}

/// Delete Repeated Word removes only the word the menu opened on: when the paragraph changes under
/// the open menu, the same offsets would cut whatever text now sits there.
#[test]
fn delete_repeated_word_leaves_text_that_changed_under_the_menu() {
    let mut h = harness();
    h.state_mut().run("slide.layout", json!({"layout": "blank"})).unwrap();
    let id = h.state_mut().run("shape.insert", json!({"preset": "rect", "rect": [200, 150, 300, 200]})).unwrap()["id"].clone();
    let id = deckcraft_model::ShapeId(id.as_u64().unwrap() as u32);
    h.state_mut().run("text.set", json!({"id": id, "text": "go go now"})).unwrap();
    h.run_steps(3);
    let st = h.state().session.active().unwrap().clone();
    h.state_mut().squiggles.disabled = false;
    h.state_mut().squiggles.settle(&st);
    let para = &st.shape(id).unwrap().text.as_ref().unwrap().paragraphs[0];
    let repeated = deckcraft_engine::spell::repeated(para, "en-US").into_iter().next().unwrap();
    let (a, b) = deckcraft_engine::cmd::text::range_underlines(&st, id, &[(0, repeated.start, repeated.end)])[0];
    let word = screen(h.state(), (a.x + b.x) / 2.0, a.y - 2.0);
    right_click(&mut h, word);
    assert!(h.query_by_role_and_label(Role::MenuItem, "Delete Repeated Word").is_some());
    h.state_mut().run("text.set", json!({"id": id, "text": "go up now"})).unwrap();
    h.run_steps(2);
    h.get_by_role_and_label(Role::MenuItem, "Delete Repeated Word").click();
    h.run_steps(3);
    let after = h.state().session.active().unwrap().shape(id).unwrap().text.as_ref().unwrap().paragraphs[0].text();
    assert_eq!(after, "go up now", "the changed text is not the repeated word");
}

/// The panes of a deck with no slides each show their egui panel once per pass: egui drew "First/Second use of Panel ID"
/// over the canvas and the notes pane.
#[test]
fn a_deck_with_no_slides_shows_each_pane_once() {
    let mut h = harness();
    h.ctx.options_mut(|options| options.warn_on_id_clash = true);
    h.state_mut().ui.notes = true;
    h.state_mut().run("slide.delete", json!({})).unwrap();
    assert!(h.state().session.active().unwrap().doc.slides.is_empty());
    h.run_steps(4);
    let clashes: Vec<String> = h
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.job.text.contains(" use of ") => Some(text.galley.job.text.clone()),
            _ => None,
        })
        .collect();
    assert!(clashes.is_empty(), "egui reported id clashes: {clashes:?}");
}

#[test]
fn a_text_box_without_any_known_sign_is_converted_and_marked() {
    let path = std::env::temp_dir().join(format!("educraft-no-sign-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let png = deckcraft_render::Image { width: 4, height: 4, pixels: [90, 140, 20, 255].repeat(16) }.to_png();
    std::fs::write(path.join("Apfel.png"), png).unwrap();
    let mut s = Session::with_new();
    s.execute("insert.textBox", &json!({"text": "Quastenflosser", "rect": [180, 160, 300, 70]})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.state_mut().ui.sign_library = Some(path.to_string_lossy().into_owned());
    h.state_mut().run("app.convertSignText", json!({})).unwrap();
    h.run_steps(4);
    std::fs::remove_dir_all(path).unwrap();
    h.get_by_role_and_label(Role::Button, "Gebärden zur Auswahl · Quastenflosser, keine Gebärde gefunden");
}

#[test]
fn a_sign_table_is_typed_in_grows_by_rows_and_takes_several_signs_per_word() {
    let path = std::env::temp_dir().join(format!("educraft-table-signs-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    for (name, shade) in [("Nuss", 10), ("Creme", 80), ("Zutaten", 120)] {
        let png = deckcraft_render::Image { width: 4, height: 4, pixels: [shade, 140, 20, 255].repeat(16) }.to_png();
        std::fs::write(path.join(format!("{name}.png")), png).unwrap();
    }
    let mut h = crate::test_harness::harness(Session::with_new(), Services::default());
    h.state_mut().ui.sign_library = Some(path.to_string_lossy().into_owned());
    h.state_mut().ui.tab = "Gebärden".into();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Rezeptseite").click();
    h.run_steps(4);
    let id = h.state().session.active().unwrap().selection.shapes[0];
    let sign = |h: &Harness<'static, SlideApp>, row: usize| {
        let st = h.state().session.active().unwrap();
        st.shape(id).unwrap().sign_at(Some((row, 1))).unwrap().clone()
    };
    h.get_by_role_and_label(Role::Button, "Bild einfügen, Zeile 1");
    // A new row is ready for its sentence.
    h.get_by_role_and_label(Role::Button, "Zeile darunter einfügen").click();
    h.run_steps(4);
    h.event(Event::Text("Zutaten Nusscreme".into()));
    h.run_steps(25);
    assert_eq!(sign(&h, 3).text, "Zutaten Nusscreme");
    assert_eq!(sign(&h, 3).annotations.len(), 1);
    assert!(h.state().session.active().unwrap().selection.text.is_some(), "the lookup must not end typing");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    let word = "Gebärden zur Auswahl · Nusscreme";
    h.get_by_role_and_label(Role::Button, &format!("{word}, keine Gebärde gefunden")).click();
    h.run_steps(3);
    let pick = |h: &mut Harness<'static, SlideApp>, query: &str, name: &str| {
        h.get_by_label("Gebärden suchen").click();
        h.run_steps(2);
        h.event(Event::Text(query.into()));
        h.run_steps(14);
        h.get_by_role_and_label(Role::Button, name).click();
        h.run_steps(4);
    };
    pick(&mut h, "Nuss", "Nuss");
    h.get_by_role_and_label(Role::Button, word).click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "+ Weitere Gebärde daneben").click();
    h.run_steps(2);
    pick(&mut h, "Creme", "Creme");
    let ids = |sign: &deckcraft_model::SignText| sign.annotations[1].pictures.iter().map(|p| p.sign_id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&sign(&h, 3)), ["Nuss.png", "Creme.png"]);
    h.get_by_role_and_label(Role::Button, word).click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "× Nuss entfernen").click();
    h.run_steps(3);
    std::fs::remove_dir_all(path).unwrap();
    assert_eq!(ids(&sign(&h, 3)), ["Creme.png"]);
}

#[test]
fn a_recipe_cover_is_filled_by_typing_and_its_fields_and_pictures_can_be_changed() {
    let path = std::env::temp_dir().join(format!("educraft-cover-{}", std::process::id()));
    let folder = |name: &str, pictures: &[(&str, u8, usize, usize)]| {
        let folder = path.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        for (word, shade, w, h) in pictures {
            let png = deckcraft_render::Image { width: *w as u32, height: *h as u32, pixels: [*shade, 140, 60, 255].repeat(w * h) }.to_png();
            std::fs::write(folder.join(format!("{word}.png")), png).unwrap();
        }
        folder.to_string_lossy().into_owned()
    };
    let signs = folder("signs", &[("Zutaten", 200, 9, 10), ("Mehl", 120, 9, 10)]);
    let pictures = folder("pictures", &[("Mehl", 20, 14, 10), ("Löffel", 80, 14, 10)]);
    let mut h = crate::test_harness::harness(Session::with_new(), Services::default());
    h.state_mut().ui.sign_library = Some(signs);
    h.state_mut().ui.picture_library = Some(pictures);
    h.state_mut().ui.tab = "Gebärden".into();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Rezept-Deckblatt").click();
    h.run_steps(4);
    let id = h.state().session.active().unwrap().selection.shapes[0];
    let table = |h: &Harness<'static, SlideApp>| match &h.state().session.active().unwrap().shape(id).unwrap().kind {
        deckcraft_model::ShapeKind::Table(table) => table.clone(),
        other => panic!("no table: {other:?}"),
    };
    // The caret waits in the heading, and Tab goes on to the first field.
    h.event(Event::Text("Zutaten".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    h.event(Event::Text("170g Mehl".into()));
    h.run_steps(25);
    let field = table(&h).cell(1, 0).unwrap().clone();
    assert_eq!(field.plain_text(), "170g Mehl");
    assert_eq!(field.sign_text.as_ref().unwrap().annotations.len(), 1);
    let found = field.picture.unwrap().media;
    assert!(found.is_some());
    assert_eq!(table(&h).cell(0, 0).unwrap().sign_text.as_ref().unwrap().annotations.len(), 1);
    // A fifth field begins a row of its own and can be typed in right away.
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    for _ in 0..3 {
        h.get_by_role_and_label(Role::Button, "Feld nach hinten").click();
        h.run_steps(3);
    }
    assert_eq!(table(&h).cell(1, 3).unwrap().plain_text(), "170g Mehl");
    h.get_by_role_and_label(Role::Button, "Feld hinzufügen").click();
    h.run_steps(3);
    h.event(Event::Text("Salz".into()));
    h.run_steps(25);
    assert_eq!(table(&h).cell(2, 0).unwrap().plain_text(), "Salz");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    // The background goes to the field in use alone, the line colour to all of them.
    h.get_by_role_and_label(Role::Button, "Hintergrundfarbe").click();
    h.run_steps(3);
    pick_frame_color(&mut h, "2E8B57");
    let painted = table(&h);
    let filled = |r: usize, c: usize| painted.cell(r, c).unwrap().fill.is_some();
    assert!(filled(2, 0) && !filled(1, 3) && !filled(0, 0));
    assert_eq!(painted.cell(1, 0).unwrap().borders, painted.cell(2, 0).unwrap().borders);
    assert!(painted.cell(1, 0).unwrap().borders[0].is_some());
    // The folder offers other pictures for a field.
    h.get_by_role_and_label(Role::Button, "Bild einfügen, Feld 5").click();
    h.run_steps(14);
    h.get_by_label("Nichts Passendes gefunden.");
    h.get_by_label("Im Bilder-Ordner suchen").click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(Event::Text("Löf".into()));
    h.run_steps(14);
    h.get_by_role_and_label(Role::Button, "Löffel").click();
    h.run_steps(4);
    let chosen = table(&h).cell(2, 0).unwrap().picture.clone().unwrap();
    assert!(chosen.media.is_some() && chosen.media != found && chosen.found_for.is_none());
    h.get_by_role_and_label(Role::Button, "Feld entfernen").click();
    h.run_steps(4);
    std::fs::remove_dir_all(path).unwrap();
    assert_eq!(table(&h).n_rows(), 2);
}

/// Whoever learned the tools of one sign object finds the same buttons of the others in the same places.
#[test]
fn the_three_sign_objects_have_their_common_tools_in_the_same_places() {
    let places = |command: &str, params: Value| {
        let mut s = Session::with_new();
        s.execute(command, &params).unwrap();
        s.execute("text.exit", &json!({})).unwrap();
        let mut h = crate::test_harness::harness(s, Services::default());
        h.run_steps(4);
        let edit = if command == "signtext.create" { "Gebärdentext bearbeiten" } else { "Text bearbeiten" };
        let corner = h.get_by_role_and_label(Role::Button, edit).rect().min;
        let mut found = Vec::new();
        for name in [
            "Vorlagen für Gebärdentext",
            "Eigene Zuordnungen",
            "Drehwinkel auf 0° zurücksetzen",
            "In Einzelteile auflösen",
            "Hintergrundfarbe",
            "Eine Ebene nach hinten",
        ] {
            found.push((name, h.get_by_role_and_label(Role::Button, name).rect().min - corner));
        }
        for name in ["Schriftgröße", "Wortabstand", "Zeilenabstand", "Bildgröße", "Abstand Bild–Text"] {
            found.push((name, h.get_by_role_and_label(Role::SpinButton, name).rect().min - corner));
        }
        found
    };
    let text = places("signtext.create", json!({"text": "Brot", "width": 320, "x": 180, "y": 160}));
    for command in ["signtable.create", "signcover.create"] {
        for ((name, at), (_, expected)) in places(command, json!({})).into_iter().zip(&text) {
            assert!((at - *expected).length() < 1.0, "{command}: {name} at {at:?}, not {expected:?}");
        }
    }
}

#[test]
fn sign_presets_carry_the_values_to_another_presentation() {
    let mut s = Session::with_new();
    s.execute("signtext.create", &json!({"text": "Brot", "width": 320, "x": 180, "y": 160, "pictureScale": 1.5})).unwrap();
    s.execute("format.size", &json!({"size": 28})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Vorlagen für Gebärdentext").click();
    h.run_steps(3);
    h.get_by_label("Name der Vorlage").click();
    h.run_steps(2);
    h.event(Event::Text("Klasse 3".into()));
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Werte als Vorlage speichern").click();
    h.run_steps(3);
    let look = |h: &Harness<'static, SlideApp>| {
        let st = h.state().session.active().unwrap();
        let sign = st.shape(st.selection.shapes[0]).unwrap().sign_text.clone().unwrap();
        (sign.text, sign.picture_scale, sign.styles.first().and_then(|style| style.props.size))
    };
    h.state_mut().run("file.new", json!({})).unwrap();
    h.state_mut().run("signtext.create", json!({"text": "Milch", "width": 320, "x": 180, "y": 160})).unwrap();
    h.run_steps(3);
    if h.query_by_role_and_label(Role::Button, "Klasse 3").is_none() {
        h.get_by_role_and_label(Role::Button, "Vorlagen für Gebärdentext").click();
        h.run_steps(3);
    }
    h.get_by_role_and_label(Role::Button, "Klasse 3").click();
    h.run_steps(3);
    assert_eq!(look(&h), ("Milch".into(), 1.5, Some(28.0)));
    let saved = h.state().ui.clone().sanitized();
    assert_eq!(saved.sign_presets.len(), 1, "the settings keep it");
    // The star gives new objects the look, and an update keeps it.
    h.get_by_role_and_label(Role::Button, "Vorlagen für Gebärdentext").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "„Klasse 3“ für neue Gebärdenobjekte verwenden").click();
    h.run_steps(3);
    h.state_mut().run("format.size", json!({"size": 40})).unwrap();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "„Klasse 3“ mit den Werten dieses Objekts aktualisieren").click();
    h.run_steps(3);
    h.key_press(egui::Key::Escape);
    h.state_mut().run("signtext.create", json!({"text": "Saft"})).unwrap();
    assert_eq!(look(&h), ("Saft".into(), 1.5, Some(40.0)));
    // Presets saved before there were stars still load.
    let old: crate::canvas::sign_presets::SignPreset = serde_json::from_value(json!({"name": "Alt", "look": {}})).unwrap();
    assert!(!old.starred);
    h.state_mut().run("app.signPreset", json!({"remove": "Klasse 3"})).unwrap();
    assert!(h.state_mut().run("app.signPreset", json!({"apply": "Klasse 3"})).is_err());
}

#[test]
fn sign_tools_keep_whole_numbers_and_turn_the_object_upright() {
    let mut s = Session::with_new();
    s.execute("signtext.create", &json!({"text": "Brot", "width": 320, "x": 180, "y": 160})).unwrap();
    s.execute("format.size", &json!({"size": 16.5})).unwrap();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.run_steps(3);
    let shape = |h: &Harness<'static, SlideApp>| {
        let st = h.state().session.active().unwrap();
        st.shape(st.selection.shapes[0]).unwrap().clone()
    };
    let size = |h: &Harness<'static, SlideApp>| shape(h).sign_text.unwrap().styles[0].props.size.unwrap();
    let at = h.get_by_role_and_label(Role::SpinButton, "Schriftgröße").rect().left_center() + vec2(12.0, 0.0);
    h.hover_at(at);
    h.run_steps(2);
    h.drag_at(at);
    h.run_steps(2);
    let mut seen = Vec::new();
    for x in [7.0, 13.0, 27.0, 41.0] {
        h.hover_at(at + vec2(x, 0.0));
        h.run_steps(2);
        seen.push(size(&h));
    }
    h.drop_at(at + vec2(41.0, 0.0));
    h.run_steps(3);
    assert!(seen.iter().all(|size| size.fract() == 0.0) && seen[0] < seen[3], "{seen:?}");
    h.get_by_role_and_label(Role::SpinButton, "Schriftgröße").click();
    h.run_steps(2);
    h.event(Event::Text("20.4".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(size(&h), 20.0);
    h.state_mut().run("shape.rotate", json!({"deg": 37})).unwrap();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Drehwinkel auf 0° zurücksetzen").click();
    h.run_steps(3);
    assert_eq!(shape(&h).xfrm.unwrap().rot, 0.0);
}

#[test]
fn empty_fields_and_their_hints_turn_with_the_recipe_table() {
    let turn = 30.0_f32;
    // How many frames, and how many of their labels, stand at the angle of the table.
    let turned = |h: &Harness<'static, SlideApp>| {
        let at_angle = |angle: f32| (angle - turn.to_radians()).abs() < 0.01;
        let shapes = &h.output().shapes;
        let frames = shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Rect(rect) if at_angle(rect.angle))).count();
        let labels = shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Text(text) if at_angle(text.angle))).count();
        (frames, labels)
    };
    // One frame marks the row or field the tools act on. The cover also names its empty heading
    // and the word of every field.
    for (kind, expected) in [("Rezeptseite", (3 + 1, 3)), ("Rezept-Deckblatt", (4 + 1, 9))] {
        let mut h = crate::test_harness::harness(Session::with_new(), Services::default());
        h.state_mut().ui.tab = "Gebärden".into();
        h.run_steps(4);
        h.get_by_role_and_label(Role::Button, kind).click();
        h.run_steps(4);
        // Out of the heading, whose hint is hidden while the caret stands in it.
        let id = h.state().session.active().unwrap().selection.shapes[0];
        h.state_mut().run("edit.select", json!({"ids": [id]})).unwrap();
        h.run_steps(2);
        assert_eq!(turned(&h), (0, 0), "{kind}");
        h.state_mut().run("shape.rotate", json!({"by": turn})).unwrap();
        h.run_steps(4);
        assert_eq!(turned(&h), expected, "{kind}");
    }
}

#[test]
fn a_picture_copied_into_the_folder_replaces_the_cross_on_return_to_the_window() {
    let path = std::env::temp_dir().join(format!("educraft-new-signs-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let mut s = Session::with_new();
    let id = s.execute("signtext.create", &json!({"text": "Brot", "width": 320, "x": 180, "y": 160})).unwrap()["id"].clone();
    let mut h = crate::test_harness::harness(s, Services::default());
    h.state_mut().ui.sign_library = Some(path.to_string_lossy().into_owned());
    h.run_steps(3);
    let signs = |h: &Harness<'static, SlideApp>| {
        let st = h.state().session.active().unwrap();
        st.shapes().iter().find(|sh| json!(sh.id) == id).unwrap().sign_text.as_ref().unwrap().annotations.len()
    };
    let png = deckcraft_render::Image { width: 4, height: 4, pixels: [80, 140, 20, 255].repeat(16) }.to_png();
    std::fs::write(path.join("Brot.png"), png).unwrap();
    h.run_steps(3);
    assert_eq!(signs(&h), 0);
    h.event(Event::WindowFocused(false));
    h.run_steps(2);
    h.event(Event::WindowFocused(true));
    h.run_steps(3);
    std::fs::remove_dir_all(path).unwrap();
    assert_eq!(signs(&h), 1);
}
