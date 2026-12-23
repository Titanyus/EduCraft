use std::ops::Range;

use craft::behavior::EditEvent;
use craft::ui::buttons::IconButton;
use craft::ui::canvas::CanvasSpace;
use craft::ui::contract::{Bind, FieldLayout, GlyphLabel, LabelKind, Props as _, Show as _, ShowContainer as _, SideLabel, Sizing};
use craft::ui::form::Field;
use craft::ui::primitives::IconSpec;
use craft::ui::runtime::env::{UnitKind, Word};
use craft::ui::text::{NumberField, StepArrows, TextField};
use deckcraft_engine::{Mods, PointerEvent, PointerKind};
use deckcraft_geom::{Affine, Point};
use deckcraft_model::{Shape, ShapeId, ShapeKind, SignAnnotation, SignText, SlideId, resolve::Ctx};
use egui::{Id, Pos2, Rect, Role, Sense, TextureHandle, Ui, Vec2, WidgetInfo};
use serde_json::json;

use crate::SlideApp;
use crate::icons::Icon;

const LOOKUP: &str = "educraft.sign-lookup";
/// The width of the sign tools: two value fields side by side.
const TOOLS_WIDTH: f32 = 188.0;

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
    search: Search,
}

/// The search field of the choices and what it found.
#[derive(Clone, Default)]
struct Search {
    query: String,
    /// The query `hits` belong to.
    done: String,
    /// When the query was last typed at.
    typed: f64,
    hits: Vec<Choice>,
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
    if valid && let Some(params) = app.with_sign_library(json!({"id": target.shape})) {
        let _ = app.run("signtext.refresh", params);
    }
}

/// Look for pictures shortly after the text of the selected object changes, wherever it was typed.
fn schedule_lookup(app: &SlideApp, ui: &Ui, id: Id, target: Target, text: &str) {
    let seen = Id::unique("educraft.sign-text-seen");
    let before = ui.ctx().data(|data| data.get_temp::<(Target, String)>(seen));
    if before.as_ref().is_some_and(|(old, was)| *old == target && was == text) {
        return;
    }
    ui.ctx().data_mut(|data| data.insert_temp(seen, (target, text.to_owned())));
    if before.is_some_and(|(old, _)| old == target) && app.ui.sign_library.is_some() {
        let due = ui.input(|input| input.time) + 0.3;
        ui.ctx().data_mut(|data| data.insert_temp(id, PendingLookup { target, text: text.to_owned(), due }));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
    }
}

/// The annotation of the word or phrase drawn at `range`.
fn annotation<'a>(sign: &'a SignText, range: &Range<usize>) -> Option<&'a SignAnnotation> {
    sign.annotations.iter().find(|a| a.start >= range.start && a.end <= range.end)
}

/// Whether the word at `range` should have a picture and none was found.
fn missing(sign: &SignText, range: &Range<usize>) -> bool {
    annotation(sign, range).is_none() && sign.text.get(range.clone()).is_some_and(|word| word.contains(char::is_alphabetic))
}

/// Red crosses in the place of the picture over every word of the slide's sign text that has none.
/// Only the editor shows them: they are not part of the slide.
pub(super) fn show_missing(app: &SlideApp, ui: &Ui, space: &CanvasSpace) {
    // Before the first folder is chosen nothing was looked up, and a word being typed is still open.
    let pending = ui.ctx().data(|data| data.get_temp::<PendingLookup>(Id::unique(LOOKUP))).map(|pending| pending.target.shape);
    if app.ui.sign_library.is_none() {
        return;
    }
    let Some(st) = app.session.active().filter(|st| st.selection.target == deckcraft_engine::Target::Slides) else { return };
    let Some(ctx) = st.current_slide().and_then(|slide| Ctx::for_slide(&st.doc, slide)) else { return };
    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(space.view.rect));
    let visuals = ui.visuals();
    deckcraft_model::walk(st.shapes(), &mut |shape, _| {
        let (Some(sign), Some(x)) = (shape.sign_text.as_ref(), shape.xfrm) else { return };
        if shape.hidden || pending == Some(shape.id) {
            return;
        }
        let Some(transform) = shape_transform(st.shapes(), shape.id, Affine::IDENTITY, 0) else { return };
        let layout = deckcraft_render::sign_text::layout(&ctx, sign);
        let content = transform * Affine::scale_non_uniform(x.w / layout.width, x.h / layout.height);
        for (_, word) in layout.words.iter().filter(|(range, _)| missing(sign, range)) {
            let height = word.y1 - word.y0;
            // On a line without any picture there is no free place above the word: a small cross at its corner.
            let above = layout.words.iter().map(|(_, other)| other.y1).filter(|bottom| *bottom <= word.y0 + 1e-6).fold(0.0, f64::max);
            let (side, cx, cy) = if word.y0 - above >= height * 0.7 {
                (height * 0.35, (word.x0 + word.x1) / 2.0, word.y0 - height * 0.35)
            } else {
                (height * 0.14, word.x1, word.y0 + height * 0.05)
            };
            let at = |dx: f64, dy: f64| space.view.to_screen(content * Point::new(cx + dx * side, cy + dy * side));
            // The light edge keeps the cross readable on a dark or red slide.
            for stroke in [egui::Stroke::new(5.0, visuals.window_fill), egui::Stroke::new(2.5, visuals.error_fg_color)] {
                painter.line_segment([at(-1.0, -1.0), at(1.0, 1.0)], stroke);
                painter.line_segment([at(-1.0, 1.0), at(1.0, -1.0)], stroke);
            }
        }
    });
}

/// Marks a word whose picture was only the first of several. Shown while editing, never exported.
fn ambiguity_mark(ui: &Ui, word: Rect) {
    let visuals = ui.visuals();
    let center = word.right_top();
    ui.painter().circle(center, 8.0, visuals.window_fill, egui::Stroke::new(1.0, visuals.strong_text_color()));
    ui.painter().text(center, egui::Align2::CENTER_CENTER, "?", egui::TextStyle::Small.resolve(ui.style()), visuals.strong_text_color());
}

fn tools_position(frame: Rect, room: Rect) -> Pos2 {
    let size = Vec2::new(210.0, 320.0);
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
    let result = if let Some(params) = app.with_sign_library(json!({"id": target.shape, "start": range.start, "end": range.end})) {
        app.run("signtext.alternatives", params)
    } else {
        Err(tl!("Wähle zuerst einen Gebärdenordner aus.").into())
    };
    let mut popup = Choices { target, range, text, options: Vec::new(), error: None, search: Search::default() };
    match result {
        Ok(values) => popup.options = choices(ui, &values),
        Err(error) => popup.error = Some(error),
    }
    popup
}

fn choices(ui: &Ui, values: &serde_json::Value) -> Vec<Choice> {
    let choice = |value: &serde_json::Value| {
        let key = value["key"].as_str()?;
        let preview =
            value["preview"].as_str().and_then(deckcraft_engine::cmd::base64_decode).and_then(|bytes| deckcraft_render::decode_image(&bytes)).map(
                |rgba| {
                    let img = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
                    ui.ctx().load_texture("sign alternative", img, egui::TextureOptions::LINEAR)
                },
            );
        let name = value["name"].as_str().unwrap_or(key);
        Some(Choice { key: key.into(), name: name.into(), current: value["current"].as_bool().unwrap_or(false), preview })
    };
    values.as_array().into_iter().flatten().filter_map(choice).collect()
}

/// Search once typing rests for a moment, so a fast typist does not wait for every letter.
fn update_search(app: &mut SlideApp, ui: &Ui, search: &mut Search) {
    const REST: f64 = 0.12;
    if search.query == search.done {
        return;
    }
    let wait = search.typed + REST - ui.input(|input| input.time);
    if wait > 0.0 {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
        return;
    }
    search.done.clone_from(&search.query);
    search.hits = app
        .with_sign_library(json!({"query": search.query, "limit": 3}))
        .and_then(|params| app.run("signtext.search", params).ok())
        .map(|values| choices(ui, &values))
        .unwrap_or_default();
}

/// The window with the best hits, beside the choices; the key of the picture clicked.
fn show_hits(ui: &Ui, search: &Search, beside: Rect, room: Rect) -> (Rect, Option<String>) {
    const WIDTH: f32 = 330.0;
    let x = if beside.right() + 6.0 + WIDTH <= room.right() { beside.right() + 6.0 } else { (beside.left() - 6.0 - WIDTH).max(room.left()) };
    let mut picked = None;
    let shown = egui::Area::new(Id::unique("educraft.sign-search")).order(egui::Order::Foreground).fixed_pos(Pos2::new(x, beside.top())).show(
        ui.ctx(),
        |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(WIDTH - 20.0);
                ui.strong(tl!("Beste Treffer"));
                if search.hits.is_empty() {
                    ui.label(tl!("Keine passende Gebärde gefunden."));
                }
                ui.horizontal(|ui| {
                    for hit in &search.hits {
                        ui.vertical(|ui| {
                            ui.set_width(96.0);
                            let button = match &hit.preview {
                                Some(preview) => egui::Button::image(egui::Image::from_texture(preview).max_size(Vec2::splat(80.0))),
                                None => egui::Button::new("–"),
                            };
                            let response = ui.add_sized([92.0, 92.0], button);
                            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &hit.name));
                            if response.clicked() {
                                picked = Some(hit.key.clone());
                            }
                            ui.add(egui::Label::new(&hit.name).truncate());
                        });
                    }
                });
            });
        },
    );
    (shown.response.rect, picked)
}

/// The undo step of a value dragged in the tools.
const LIVE: &str = "Gebärdentext anpassen";

/// A number of the tools: its icon, name and value, and how arrows and a drag change it.
struct Setting {
    icon: Icon,
    label: &'static str,
    value: f64,
    range: std::ops::RangeInclusive<f64>,
    step: f64,
    /// The change per point the pointer is dragged.
    drag: f64,
    unit: UnitKind,
}

impl Setting {
    /// The value typed, stepped or dragged to. While the pointer drags, `live` is set and every value counts.
    fn show(self, ui: &mut Ui, live: &mut bool) -> Option<f64> {
        let name = Word::plain(crate::i18n::t(self.label));
        let side = SideLabel::new().kind(LabelKind::Glyph(GlyphLabel::icon(IconSpec::svg(self.icon.id())))).tooltip(name).layout(FieldLayout::Inside);
        let shown = ui.allocate_ui(Vec2::new(90.0, 24.0), |ui| {
            Field::new(name).side(side).id_salt(self.label).show(ui, |ui, _| {
                NumberField::new(name, Bind::given(Some(self.value)))
                    .range(self.range.clone())
                    .step(self.step)
                    .scrub_step(self.drag)
                    .scrub_by_label()
                    .unit_kind(self.unit)
                    .step_arrows(StepArrows::Trailing)
                    .sizing(Sizing::FillWidth)
                    .show(ui)
                    .events
                    .clone()
            })
        });
        let events = shown.inner.inner?;
        // A number being typed counts when it is committed: the "1" of "16" is no size yet.
        let dragged = ui.input(|input| input.pointer.primary_down()) && matches!(events.last(), Some(EditEvent::Update { .. }));
        *live |= dragged;
        let cancelled = matches!(events.last(), Some(EditEvent::Cancel { .. }));
        let new = if dragged || cancelled { events.value() } else { events.committed() };
        new.copied().flatten().filter(|new| (new - self.value).abs() > 1e-9)
    }
}

pub(super) fn show(app: &mut SlideApp, ui: &mut Ui, space: &CanvasSpace) {
    let memory = Id::unique("educraft.sign-choice");
    let anchor_id = Id::unique("educraft.sign-anchor");
    let lookup_id = Id::unique(LOOKUP);
    update_signs(app, ui, lookup_id);
    // The release shows its last value in this pass, so the step ends in the next one.
    if !ui.input(|input| input.pointer.primary_down() || input.pointer.primary_released()) {
        app.session.end_live_edit(LIVE);
    }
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
            shape.line.as_ref().and_then(|line| line.width).unwrap_or(1.0),
            screen_rect(deckcraft_geom::Rect::new(0.0, 0.0, x.w, x.h), transform, space),
            layout.words.into_iter().map(|(range, rect)| (range, screen_rect(rect, content, space))).collect::<Vec<_>>(),
        ))
    })();
    let Some((target, sign, frame_width, frame, words)) = current else {
        ui.ctx().data_mut(|d| d.remove::<(Target, Pos2, Rect, Pos2)>(anchor_id));
        ui.ctx().data_mut(|d| d.remove::<Choices>(memory));
        return;
    };
    let room = ui.clip_rect();
    if !frame.intersects(room) {
        return;
    }
    schedule_lookup(app, ui, lookup_id, target, &sign.text);
    let editing = app.session.active().is_some_and(|st| st.selection.text.as_ref().is_some_and(|t| t.shape == target.shape));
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
    let mut to_text = false;
    let mut live = false;
    let mut font_size = None;
    let tools =
        egui::Area::new(Id::unique(("educraft.sign-tools", target))).order(egui::Order::Foreground).fixed_pos(position).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                let row = Vec2::new(TOOLS_WIDTH, ui.spacing().interact_size.y);
                ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if IconButton::new(Icon::Pencil.id()).label(tl!("Gebärdentext bearbeiten")).show(ui).clicked() {
                        app.open_dialog("signText", json!({"shapeId": target.shape}));
                    }
                    if IconButton::new(Icon::SignFrame.id()).label(tl!("Rahmen")).selected(sign.framed).show(ui).clicked() {
                        change["framed"] = json!(!sign.framed);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        to_text = IconButton::new(Icon::SignToText.id()).label(tl!("In normalen Text umwandeln")).show(ui).clicked();
                    });
                });
                ui.separator();
                crate::ribbon::home::sign_text_tools(app, ui, TOOLS_WIDTH);
                let points = |icon, label, value, range, step, drag| Setting { icon, label, value, range, step, drag, unit: UnitKind::Points };
                let size = sign.styles.first().and_then(|style| style.props.size).unwrap_or(16.0);
                font_size = points(Icon::FontGrow, "Schriftgröße", size, 1.0..=4000.0, 1.0, 0.25).show(ui, &mut live);
                let mut percent = |ui: &mut Ui, key: &str, icon, label, factor: f64, min: f64, step: f64| {
                    let setting = Setting { icon, label, value: factor * 100.0, range: min..=400.0, step, drag: 1.0, unit: UnitKind::Percent };
                    if let Some(percent) = setting.show(ui, &mut live) {
                        change[key] = json!(percent / 100.0);
                    }
                };
                ui.horizontal(|ui| {
                    percent(ui, "wordSpacing", Icon::CharSpacing, "Wortabstand", sign.word_spacing, 0.0, 10.0);
                    percent(ui, "lineSpacing", Icon::LineSpacing, "Zeilenabstand", sign.line_spacing, 0.0, 10.0);
                });
                ui.separator();
                ui.horizontal(|ui| {
                    percent(ui, "pictureScale", Icon::Picture, "Bildgröße", sign.picture_scale, 25.0, 10.0);
                    percent(ui, "pictureGap", Icon::SignPictureGap, "Abstand Bild–Text", sign.picture_gap, 0.0, 5.0);
                });
                if sign.framed {
                    ui.separator();
                    ui.horizontal(|ui| {
                        if let Some(radius) = points(Icon::CornerRadius, "Eckradius", sign.corner_radius, 0.0..=200.0, 1.0, 0.5).show(ui, &mut live) {
                            change["cornerRadius"] = json!(radius);
                        }
                        if let Some(width) = points(Icon::LineWeight, "Linienstärke", frame_width, 0.5..=20.0, 0.5, 0.1).show(ui, &mut live) {
                            change["frameWidth"] = json!(width);
                        }
                    });
                }
            });
        });
    if to_text {
        let _ = app.run("signtext.toText", json!({"id": target.shape}));
        return;
    }
    if live {
        app.session.begin_live_edit(LIVE);
    }
    if let Some(size) = font_size {
        // The size of the whole object, also while its text is being edited on the slide.
        let _ = app.run("text.exit", json!({}));
        let _ = app.run("format.size", json!({"size": size}));
    }
    if change.as_object().is_some_and(|p| p.len() > 1) {
        let _ = app.run("signtext.set", change);
    }
    if editing {
        // The words now belong to the text editor.
        ui.ctx().data_mut(|d| d.remove::<Choices>(memory));
        return;
    }
    let mut opened = false;
    for (range, rect) in &words {
        let rect = rect.intersect(room);
        if !rect.is_positive() || rect.intersects(tools.response.rect) {
            continue;
        }
        let response = ui.interact(rect, Id::unique(("sign-word", target.shape, range.start)), Sense::click());
        let ambiguous = annotation(&sign, range).is_some_and(|a| a.ambiguous && !a.hidden);
        if ambiguous {
            ambiguity_mark(ui, rect);
        }
        if let Some(word) = sign.text.get(range.clone()) {
            let note = if ambiguous {
                format!(", {}", tl!("mehrere Gebärden passen"))
            } else if app.ui.sign_library.is_some() && missing(&sign, range) {
                format!(", {}", tl!("keine Gebärde gefunden"))
            } else {
                String::new()
            };
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{} · {word}{note}", tl!("Gebärden zur Auswahl"))));
        }
        if response.double_clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            ui.ctx().data_mut(|d| d.remove::<Choices>(memory));
            let at = space.view.to_doc(at);
            let event =
                PointerEvent { kind: PointerKind::DoubleClick, x: at.x, y: at.y, mods: Mods::default(), tol: 4.0 / space.view.zoom, pressure: None };
            if let Err(error) = app.session.pointer(event) {
                app.set_status(error.to_string());
            }
            return;
        }
        if response.clicked() {
            opened = true;
            let popup = alternatives(app, ui, target, range.clone(), sign.text.clone());
            ui.ctx().data_mut(|d| d.insert_temp(memory, popup));
        }
    }
    let popup = ui.ctx().data(|d| d.get_temp::<Choices>(memory));
    let Some(mut popup) = popup.filter(|p| p.target == target && p.text == sign.text) else {
        ui.ctx().data_mut(|d| d.remove::<Choices>(memory));
        return;
    };
    let anchor = words.iter().find(|(range, _)| range == &popup.range).map_or(frame, |(_, rect)| *rect);
    // Escape first empties the search field.
    let mut close = popup.search.query.is_empty() && ui.input(|events| events.key_pressed(egui::Key::Escape));
    let mut replace = None;
    // The eye also takes away the cross of a word that needs no sign.
    let visible = !annotation(&sign, &popup.range).is_some_and(|a| a.hidden);
    let mut hide = None;
    let shown = egui::Area::new(Id::unique("educraft.sign-alternatives"))
        .order(egui::Order::Foreground)
        .fixed_pos(anchored(anchor, room, 255.0, 240.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(245.0);
                ui.horizontal(|ui| {
                    ui.strong(tl!("Gebärden zur Auswahl"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let button = ui.add_sized([22.0, 22.0], egui::Button::new("×").frame(false)).on_hover_text("Schließen");
                        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, "× Schließen"));
                        close |= button.clicked();
                        let (icon, name) = if visible { (Icon::Eye, tl!("Gebärde ausblenden")) } else { (Icon::EyeOff, tl!("Gebärde einblenden")) };
                        if IconButton::new(icon.id()).label(name).show(ui).clicked() {
                            hide = Some(visible);
                        }
                    });
                });
                if let Some(error) = &popup.error {
                    ui.label(error);
                } else if popup.options.is_empty() {
                    ui.label(tl!("Für dieses Wort wurde keine weitere Gebärde gefunden."));
                }
                if app.ui.sign_library.is_some() {
                    let name = tl!("Gebärden suchen");
                    let before = popup.search.query.clone();
                    TextField::search(name, Bind::bound(&mut popup.search.query)).placeholder(name).sizing(Sizing::FillWidth).show(ui);
                    if popup.search.query != before {
                        popup.search.typed = ui.input(|input| input.time);
                    }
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
    update_search(app, ui, &mut popup.search);
    let mut hits = Rect::NOTHING;
    if !popup.search.done.trim().is_empty() && !popup.search.query.trim().is_empty() {
        let (rect, picked) = show_hits(ui, &popup.search, shown.response.rect, room);
        hits = rect;
        replace = replace.or(picked);
    }
    let in_hits = ui.input(|input| input.pointer.interact_pos()).is_some_and(|at| hits.contains(at));
    let word = json!({"id": target.shape, "start": popup.range.start, "end": popup.range.end});
    if let Some(key) = replace
        && let Some(mut params) = app.with_sign_library(word.clone())
    {
        params["key"] = json!(key);
        close |= app.run("signtext.replaceSign", params).is_ok();
    }
    if let Some(hidden) = hide {
        let mut params = app.with_sign_library(word.clone()).unwrap_or(word);
        params["hidden"] = json!(hidden);
        let _ = app.run("signtext.hideSign", params);
    }
    if close || (!opened && !in_hits && shown.response.clicked_elsewhere()) {
        ui.ctx().data_mut(|d| d.remove::<Choices>(memory));
    } else if !opened {
        ui.ctx().data_mut(|d| d.insert_temp(memory, popup));
    }
}
