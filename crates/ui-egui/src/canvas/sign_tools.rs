use std::ops::Range;

use craft::ui::canvas::CanvasSpace;
use deckcraft_geom::{Affine, Point};
use deckcraft_model::{Shape, ShapeId, ShapeKind, SlideId, resolve::Ctx};
use egui::{Id, Pos2, Rect, Role, Sense, TextureHandle, Ui, Vec2, WidgetInfo};
use serde_json::json;

use crate::SlideApp;

#[derive(Clone, Copy, PartialEq, Eq)]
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

fn alternatives(app: &mut SlideApp, ui: &Ui, target: Target, range: Range<usize>, text: String) -> Choices {
    let result = if let Some(folder) = app.ui.sign_library.clone() {
        app.run("signtext.alternatives", json!({"id": target.shape, "start": range.start, "end": range.end, "library": folder}))
    } else {
        Err(tl!("Choose a sign library folder first.").into())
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

pub(super) fn show(app: &mut SlideApp, ui: &mut Ui, space: &CanvasSpace) {
    let memory = Id::unique("educraft.sign-choice");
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
        ui.ctx().data_mut(|d| d.remove::<Choices>(memory));
        return;
    };
    let room = ui.clip_rect();
    if !frame.intersects(room) {
        return;
    }
    let mut change = json!({"id": target.shape});
    let tools = egui::Area::new(Id::unique("educraft.sign-tools")).order(egui::Order::Foreground).fixed_pos(anchored(frame, room, 300.0, 87.0)).show(
        ui.ctx(),
        |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(tl!("Edit Sign Text")).clicked() {
                        app.open_dialog("signText", json!({"shapeId": target.shape}));
                    }
                    let mut framed = sign.framed;
                    if ui.checkbox(&mut framed, tl!("Frame")).changed() {
                        change["framed"] = json!(framed);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(tl!("Image Size"));
                    if ui.small_button("−").on_hover_text(tl!("Smaller sign images")).clicked() {
                        change["pictureScale"] = json!((sign.picture_scale - 0.1).max(0.25));
                    }
                    ui.label(format!("{:.0}%", sign.picture_scale * 100.0));
                    if ui.small_button("+").on_hover_text(tl!("Larger sign images")).clicked() {
                        change["pictureScale"] = json!((sign.picture_scale + 0.1).min(4.0));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(tl!("Word Spacing"));
                    if ui.small_button("−").on_hover_text(tl!("Less space between words")).clicked() {
                        change["wordSpacing"] = json!((sign.word_spacing - 0.1).max(0.0));
                    }
                    ui.label(format!("{:.0}%", sign.word_spacing * 100.0));
                    if ui.small_button("+").on_hover_text(tl!("More space between words")).clicked() {
                        change["wordSpacing"] = json!((sign.word_spacing + 0.1).min(4.0));
                    }
                });
            });
        },
    );
    if change.as_object().is_some_and(|p| p.len() > 1) {
        let _ = app.run("signtext.set", change);
    }
    let mut opened = false;
    for (range, rect) in &words {
        let rect = rect.intersect(room);
        if !rect.is_positive() || rect.intersects(tools.response.rect) {
            continue;
        }
        let response = ui.interact(rect, Id::unique(("sign-word", target.shape, range.start)), Sense::click());
        if let Some(word) = sign.text.get(range.clone()) {
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{} · {word}", tl!("Sign alternatives"))));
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
                    ui.strong(tl!("Sign Alternatives"));
                    close |= ui.small_button(tl!("Close")).clicked();
                });
                if let Some(error) = &popup.error {
                    ui.label(error);
                } else if popup.options.is_empty() {
                    ui.label(tl!("No other sign image was found for this word."));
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
