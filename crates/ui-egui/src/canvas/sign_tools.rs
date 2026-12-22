use std::ops::Range;

use craft::ui::canvas::CanvasSpace;
use deckcraft_geom::{Affine, Point};
use deckcraft_model::{Shape, ShapeId, ShapeKind, SlideId, resolve::Ctx};
use egui::{Id, Pos2, Rect, Role, Sense, TextureHandle, Ui, Vec2, WidgetInfo};
use serde_json::json;

use crate::SlideApp;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Target {
    document: u64,
    slide: SlideId,
    shape: ShapeId,
}

#[derive(Clone)]
struct Choice {
    key: String,
    name: String,
    current: bool,
    preview: Option<TextureHandle>,
}

#[derive(Clone)]
struct Choices {
    target: Target,
    range: Range<usize>,
    text: String,
    options: Vec<Choice>,
    error: Option<String>,
}

fn shape_transform(shapes: &[Shape], id: ShapeId, parent: Affine, depth: usize) -> Option<Affine> {
    if depth > 32 {
        return None;
    }
    for sh in shapes {
        let Some(x) = sh.xfrm else { continue };
        if sh.id == id {
            return Some(parent * x.affine());
        }
        if let ShapeKind::Group { children, child } = &sh.kind {
            let bounds = deckcraft_geom::Rect::new(child.x, child.y, child.x + child.w, child.y + child.h);
            let m = parent * deckcraft_geom::group_child_affine(&x, bounds);
            if let Some(found) = shape_transform(children, id, m, depth + 1) {
                return Some(found);
            }
        }
    }
    None
}

fn screen_rect(rect: deckcraft_geom::Rect, transform: Affine, space: &CanvasSpace) -> Rect {
    let b = transform.transform_rect_bbox(rect);
    Rect::from_two_pos(space.view.to_screen(Point::new(b.x0, b.y0)), space.view.to_screen(Point::new(b.x1, b.y1)))
}

fn anchored(rect: Rect, room: Rect, width: f32, height: f32) -> Pos2 {
    let x = rect.left().clamp(room.left(), (room.right() - width).max(room.left()));
    let y = if rect.bottom() + height + 6.0 <= room.bottom() { rect.bottom() + 6.0 } else { rect.top() - height - 6.0 };
    Pos2::new(x, y.max(room.top()))
}

#[derive(Clone)]
struct PendingLookup {
    target: Target,
    text: String,
    folder: String,
    due: f64,
}

fn update_signs(app: &mut SlideApp, ui: &Ui, id: Id) {
    let Some(pending) = ui.ctx().data(|data| data.get_temp::<PendingLookup>(id)) else { return };
    let target = pending.target;
    let valid = app.session.active().is_some_and(|st| {
        st.uid == target.document
            && st.current_slide().is_some_and(|slide| slide.id == target.slide)
            && st.shape(target.shape).and_then(|sh| sh.sign_text.as_ref()).is_some_and(|sign| sign.text == pending.text)
    });
    let delay = pending.due - ui.input(|input| input.time);
    if valid && delay > 0.0 && app.session.active().is_some_and(|st| st.selection.shapes == [target.shape]) {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(delay));
        return;
    }
    ui.ctx().data_mut(|data| data.remove::<PendingLookup>(id));
    if valid {
        let _ = app.run("signtext.set", json!({"id":target.shape, "library":pending.folder}));
    }
}

fn tools_position(frame: Rect, room: Rect) -> Pos2 {
    let size = Vec2::new(305.0, 335.0);
    let left = frame.left() - size.x - 8.0;
    let right = frame.right() + 8.0;
    let y = frame.top().clamp(room.top(), (room.bottom() - size.y).max(room.top()));
    if right + size.x <= room.right() {
        Pos2::new(right, y)
    } else if left >= room.left() {
        Pos2::new(left, y)
    } else if frame.top() - size.y - 8.0 >= room.top() {
        Pos2::new(frame.left().max(room.left()), frame.top() - size.y - 8.0)
    } else {
        anchored(frame, room, size.x, size.y)
    }
}

fn alternatives(app: &mut SlideApp, ui: &Ui, target: Target, range: Range<usize>, text: String) -> Choices {
    let result = if let Some(folder) = app.ui.sign_library.clone() {
        app.run("signtext.alternatives", json!({"id": target.shape, "start": range.start, "end": range.end, "library": folder}))
    } else {
        Err(tl!("Wähle zuerst einen Gebärdenordner aus.").into())
    };
    let mut popup = Choices { target, range, text, options: Vec::new(), error: None };
    match result {
        Ok(values) => {
            for value in values.as_array().into_iter().flatten() {
                let Some(key) = value["key"].as_str() else { continue };
                let name = value["name"].as_str().unwrap_or(key);
                let preview = value["preview"]
                    .as_str()
                    .and_then(deckcraft_engine::cmd::base64_decode)
                    .and_then(|bytes| deckcraft_render::decode_image(&bytes))
                    .map(|rgba| {
                        let img = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
                        ui.ctx().load_texture("sign alternative", img, egui::TextureOptions::LINEAR)
                    });
                popup.options.push(Choice { key: key.into(), name: name.into(), current: value["current"].as_bool().unwrap_or(false), preview });
            }
        }
        Err(error) => popup.error = Some(error),
    }
    popup
}

fn setting(ui: &mut Ui, label: &str, value: &mut f64, range: std::ops::RangeInclusive<f64>, step: f64, suffix: &str) -> bool {
    let before = *value;
    ui.horizontal(|ui| {
        let title = ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let height = ui.spacing().interact_size.y.max(21.0);
            let button = |ui: &mut Ui, symbol: &str, action: &str| {
                let name = format!("{label} {action}");
                let response = ui.add_sized([24.0, height], egui::Button::new(symbol)).on_hover_text(&name);
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{symbol} {name}")));
                response.clicked()
            };
            if button(ui, "+", "erhöhen") {
                *value = (*value + step).min(*range.end());
            }
            ui.add_sized([74.0, height], egui::DragValue::new(value).range(range.clone()).speed(step / 5.0).suffix(suffix).max_decimals(1))
                .labelled_by(title.id);
            if button(ui, "−", "verringern") {
                *value = (*value - step).max(*range.start());
            }
        });
    });
    *value != before
}

pub(super) fn show(app: &mut SlideApp, ui: &mut Ui, space: &CanvasSpace) {
    let memory = Id::unique("educraft.sign-choice");
    let anchor_id = Id::unique("educraft.sign-anchor");
    let lookup_id = Id::unique("educraft.sign-lookup");
    update_signs(app, ui, lookup_id);
    let current = (|| {
        let st = app.session.active()?;
        let [id] = st.selection.shapes.as_slice() else { return None };
        if st.selection.target != deckcraft_engine::Target::Slides {
            return None;
        }
        let slide = st.current_slide()?;
        let shape = st.shape(*id)?;
        let sign = shape.sign_text.as_ref()?;
        if shape.locked {
            return None;
        }
        let x = shape.xfrm?;
        let transform = shape_transform(st.shapes(), *id, Affine::IDENTITY, 0)?;
        let ctx = Ctx::for_slide(&st.doc, slide)?;
        let layout = deckcraft_render::sign_text::layout(&ctx, sign);
        let content = transform * Affine::scale_non_uniform(x.w / layout.width, x.h / layout.height);
        Some((
            Target { document: st.uid, slide: slide.id, shape: *id },
            sign.clone(),
            screen_rect(deckcraft_geom::Rect::new(0.0, 0.0, x.w, x.h), transform, space),
            layout.words.into_iter().map(|(range, rect)| (range, screen_rect(rect, content, space))).collect::<Vec<_>>(),
        ))
    })();
    let Some((target, sign, frame, words)) = current else {
        ui.ctx().data_mut(|d| d.remove::<(Target, Pos2, Rect, Pos2)>(anchor_id));
        ui.ctx().data_mut(|d| d.remove::<Choices>(memory));
        return;
    };
    let room = ui.clip_rect();
    if !frame.intersects(room) {
        return;
    }
    let mut change = json!({"id": target.shape});
    // Keep the original anchor through reflow. Only moving the object or viewport repositions the tools.
    let position = ui.ctx().data_mut(|data| {
        if let Some((old, origin, view, pos)) = data.get_temp::<(Target, Pos2, Rect, Pos2)>(anchor_id)
            && old == target
            && origin == frame.min
            && view == room
        {
            return pos;
        }
        let pos = tools_position(frame, room);
        data.insert_temp(anchor_id, (target, frame.min, room, pos));
        pos
    });
    let mut text = sign.text.clone();
    let tools =
        egui::Area::new(Id::unique(("educraft.sign-tools", target))).order(egui::Order::Foreground).fixed_pos(position).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(285.0);
                ui.horizontal(|ui| {
                    if ui.button(tl!("Gebärdentext bearbeiten")).clicked() {
                        app.open_dialog("signText", json!({"shapeId": target.shape}));
                    }
                    let mut framed = sign.framed;
                    if ui.checkbox(&mut framed, tl!("Rahmen")).changed() {
                        change["framed"] = json!(framed);
                    }
                });
                let mut size = sign.styles.first().and_then(|style| style.props.size).unwrap_or(16.0);
                ui.separator();
                ui.strong("Text");
                if setting(ui, "Schriftgröße", &mut size, 1.0..=4000.0, 1.0, " pt") {
                    let _ = app.run("format.size", json!({"size":size}));
                }
                let mut percent_setting = |ui: &mut Ui, key: &str, label: &str, factor: f64, min: f64, step: f64| {
                    let mut percent = factor * 100.0;
                    if setting(ui, label, &mut percent, min..=400.0, step, " %") {
                        change[key] = json!(percent / 100.0);
                    }
                };
                percent_setting(ui, "wordSpacing", "Wortabstand", sign.word_spacing, 0.0, 10.0);
                percent_setting(ui, "lineSpacing", "Zeilenabstand", sign.line_spacing, 0.0, 10.0);
                ui.separator();
                ui.strong("Gebärdenbilder");
                percent_setting(ui, "pictureScale", "Bildgröße", sign.picture_scale, 25.0, 10.0);
                percent_setting(ui, "pictureGap", "Abstand Bild–Text", sign.picture_gap, 0.0, 5.0);
                ui.separator();
                let title = ui.strong("Direkteingabe");
                egui::ScrollArea::vertical().max_height(66.0).auto_shrink([false, false]).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut text).id(Id::unique(("sign-input", target))).desired_rows(3).desired_width(f32::INFINITY))
                        .labelled_by(title.id);
                });
            });
        });
    if text != sign.text {
        change["text"] = json!(text);
    }
    if change.as_object().is_some_and(|p| p.len() > 1) {
        if app.run("signtext.set", change).is_ok() && text != sign.text {
            ui.ctx().data_mut(|d| d.remove::<PendingLookup>(lookup_id));
            if let Some(folder) = app.ui.sign_library.clone() {
                let due = ui.input(|input| input.time) + 0.3;
                ui.ctx().data_mut(|d| d.insert_temp(lookup_id, PendingLookup { target, text, folder, due }));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
            }
        }
    }
    let mut opened = false;
    for (range, rect) in &words {
        let rect = rect.intersect(room);
        if !rect.is_positive() || rect.intersects(tools.response.rect) {
            continue;
        }
        let response = ui.interact(rect, Id::unique(("sign-word", target.shape, range.start)), Sense::click());
        if let Some(word) = sign.text.get(range.clone()) {
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{} · {word}", tl!("Gebärden zur Auswahl"))));
        }
        if response.clicked() {
            opened = true;
            let popup = alternatives(app, ui, target, range.clone(), sign.text.clone());
            ui.ctx().data_mut(|d| d.insert_temp(memory, popup));
        }
    }
    let popup = ui.ctx().data(|d| d.get_temp::<Choices>(memory));
    let Some(popup) = popup.filter(|p| p.target == target && p.text == sign.text) else {
        ui.ctx().data_mut(|d| d.remove::<Choices>(memory));
        return;
    };
    let anchor = words.iter().find(|(range, _)| range == &popup.range).map_or(frame, |(_, rect)| *rect);
    let mut close = ui.input(|events| events.key_pressed(egui::Key::Escape));
    let mut replace = None;
    let shown = egui::Area::new(Id::unique("educraft.sign-alternatives"))
        .order(egui::Order::Foreground)
        .fixed_pos(anchored(anchor, room, 255.0, 205.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(245.0);
                ui.horizontal(|ui| {
                    ui.strong(tl!("Gebärden zur Auswahl"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let button = ui.add_sized([22.0, 22.0], egui::Button::new("×").frame(false)).on_hover_text("Schließen");
                        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, "× Schließen"));
                        close |= button.clicked();
                    });
                });
                if let Some(error) = &popup.error {
                    ui.label(error);
                } else if popup.options.is_empty() {
                    ui.label(tl!("Für dieses Wort wurde keine weitere Gebärde gefunden."));
                }
                egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                    for option in &popup.options {
                        let button = if let Some(preview) = &option.preview {
                            egui::Button::image_and_text(egui::Image::from_texture(preview).max_size(Vec2::splat(35.0)), &option.name)
                        } else {
                            egui::Button::new(&option.name)
                        };
                        if ui.add(button.selected(option.current)).clicked() {
                            replace = Some(option.key.clone());
                        }
                    }
                });
            });
        });
    if let Some(key) = replace
        && let Some(library) = app.ui.sign_library.clone()
    {
        close |= app
            .run("signtext.replaceSign", json!({"id":target.shape, "start":popup.range.start, "end":popup.range.end, "key":key, "library":library}))
            .is_ok();
    }
    if close || (!opened && shown.response.clicked_elsewhere()) {
        ui.ctx().data_mut(|d| d.remove::<Choices>(memory));
    }
}
