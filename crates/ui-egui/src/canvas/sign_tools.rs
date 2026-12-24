use std::ops::Range;

use craft::behavior::EditEvent;
use craft::ui::buttons::IconButton;
use craft::ui::canvas::CanvasSpace;
use craft::ui::contract::{Bind, FieldLayout, GlyphLabel, LabelKind, Props as _, Show as _, ShowContainer as _, SideLabel, Sizing};
use craft::ui::form::Field;
use craft::ui::primitives::IconSpec;
use craft::ui::runtime::env::{UnitKind, Word};
use craft::ui::runtime::focus::FocusRequest;
use craft::ui::text::{NumberField, StepArrows, TextField};
use deckcraft_engine::{Mods, PointerEvent, PointerKind};
use deckcraft_geom::{Affine, Point};
use deckcraft_model::{Shape, ShapeId, ShapeKind, SignAnnotation, SignArrangement, SignText, SlideId, Table, resolve::Ctx};
use egui::{Id, Pos2, Rect, Role, Sense, TextureHandle, Ui, Vec2, WidgetInfo};
use serde_json::json;

use crate::SlideApp;
use crate::icons::Icon;
use crate::ribbon::home::{SignPaint, sign_frame_color, sign_text_tools};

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
pub(crate) struct Choice {
    pub key: String,
    pub name: String,
    pub current: bool,
    pub preview: Option<TextureHandle>,
}

/// The word an exception is kept under and the picture it shows, if there is one.
#[derive(Clone)]
struct Pinned {
    word: String,
    key: Option<String>,
}

/// What a click among the pictures asks for.
enum Pick {
    /// The picture for this place only.
    Here(String),
    /// The picture for the word from now on.
    Always(String),
    /// No longer for the word from now on.
    Forget,
}

type CellAt = Option<(usize, usize)>;

/// One sign text on screen: the object's own, or that of a table cell.
struct Shown {
    cell: CellAt,
    sign: SignText,
    words: Vec<(Range<usize>, Rect)>,
    /// Signs that stand apart from their word.
    signs: Vec<(Range<usize>, Rect)>,
}

#[derive(Clone)]
struct Choices {
    target: Target,
    cell: CellAt,
    /// The next picture goes beside those the word has.
    add: bool,
    range: Range<usize>,
    text: String,
    options: Vec<Choice>,
    error: Option<String>,
    search: Search,
    /// Just opened: the search field takes the focus.
    opening: bool,
    /// `None` without a sign folder to keep exceptions in.
    pinned: Option<Pinned>,
}

/// The search field of the choices and what it found.
#[derive(Clone, Default)]
pub(crate) struct Search {
    pub query: String,
    /// The query `hits` belong to.
    done: String,
    /// When the query was last typed at.
    pub typed: f64,
    pub hits: Vec<Choice>,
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

/// A rectangle of the slide as it stands on screen, turned with its object.
#[derive(Clone, Copy)]
struct Turned {
    center: Pos2,
    size: Vec2,
    /// Clockwise, in radians.
    angle: f32,
}

impl Turned {
    fn new(rect: deckcraft_geom::Rect, transform: Affine, space: &CanvasSpace) -> Self {
        let at = |x, y| space.view.to_screen(transform * Point::new(x, y));
        let origin = at(rect.x0, rect.y0);
        let (across, down) = (at(rect.x1, rect.y0) - origin, at(rect.x0, rect.y1) - origin);
        // Text stays readable in a mirrored object, so only the way down tells the turn.
        Self {
            center: origin + (across + down) / 2.0,
            size: Vec2::new(across.length(), down.length()),
            angle: down.angle() - std::f32::consts::FRAC_PI_2,
        }
    }

    /// The rectangle before it is turned about its centre.
    fn upright(&self) -> Rect {
        Rect::from_center_size(self.center, self.size)
    }

    /// Where a point of `upright` stands on screen.
    fn place(&self, at: Pos2) -> Pos2 {
        self.center + egui::emath::Rot2::from_angle(self.angle) * (at - self.center)
    }

    fn bounds(&self) -> Rect {
        let upright = self.upright();
        Rect::from_points(&[upright.left_top(), upright.right_top(), upright.right_bottom(), upright.left_bottom()].map(|at| self.place(at)))
    }

    /// The part that takes clicks. Click areas cannot be turned, so this is the bounding box shrunk
    /// until it lies inside and leaves the clicks beside the rectangle to its neighbours.
    fn click_area(&self) -> Rect {
        let bounds = self.bounds().size();
        let (sin, cos) = (self.angle.sin().abs(), self.angle.cos().abs());
        let needed = Vec2::new(bounds.x * cos + bounds.y * sin, bounds.x * sin + bounds.y * cos);
        let shrink = (self.size / needed.max(Vec2::splat(f32::EPSILON))).min_elem();
        Rect::from_center_size(self.center, bounds * shrink)
    }

    fn frame(&self, painter: &egui::Painter, fill: egui::Color32, stroke: egui::Stroke) {
        painter.add(egui::epaint::RectShape::new(self.upright(), 4.0, fill, stroke, egui::StrokeKind::Inside).with_angle(self.angle));
    }

    /// `text` with its `align` point at `at`, a point of `upright`.
    fn text(&self, painter: &egui::Painter, at: Pos2, align: egui::Align2, text: String, font: egui::FontId, color: egui::Color32) {
        let galley = painter.layout_no_wrap(text, font, color);
        let corner = self.place(align.anchor_size(at, galley.size()).min);
        painter.add(egui::epaint::TextShape::new(corner, galley, color).with_angle(self.angle));
    }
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

/// The parameters that name the sign text in `cell` of `target`.
fn address(target: Target, cell: CellAt) -> serde_json::Value {
    match cell {
        Some((r, c)) => json!({"id": target.shape, "cell": [r, c]}),
        None => json!({"id": target.shape}),
    }
}

/// The table of a recipe cover.
fn cover_table(shape: &Shape) -> Option<&Table> {
    if let ShapeKind::Table(table) = &shape.kind { Some(table).filter(|table| table.is_cover()) } else { None }
}

/// All words of a sign object, so any change of its text can be told.
fn all_text(shape: &Shape) -> Option<String> {
    match &shape.kind {
        ShapeKind::Table(t) => Some(t.sign_cells().map(|(_, sign)| sign.text.as_str()).collect::<Vec<_>>().join("\u{1f}")),
        _ => shape.sign_text.as_ref().map(|sign| sign.text.clone()),
    }
}

/// The sign texts of `shape` as drawn, each with its layout and the transform to the slide.
fn laid_out<'a>(ctx: &Ctx, shape: &'a Shape, transform: Affine) -> Vec<(CellAt, &'a SignText, deckcraft_render::sign_text::Layout, Affine)> {
    if let ShapeKind::Table(table) = &shape.kind {
        let place = |(cell, rect, sign, layout): (_, deckcraft_geom::Rect, _, _)| {
            (Some(cell), sign, layout, transform * Affine::translate((rect.x0, rect.y0)))
        };
        return deckcraft_render::table_sign_layouts(ctx, table).into_iter().map(place).collect();
    }
    let (Some(sign), Some(x)) = (&shape.sign_text, shape.xfrm) else { return Vec::new() };
    let layout = deckcraft_render::sign_text::layout(ctx, sign);
    let content = transform * Affine::scale_non_uniform(x.w / layout.width, x.h / layout.height);
    vec![(None, sign, layout, content)]
}

fn update_signs(app: &mut SlideApp, ui: &Ui, id: Id) {
    let Some(pending) = ui.ctx().data(|data| data.get_temp::<PendingLookup>(id)) else { return };
    let target = pending.target;
    let valid = app.session.active().is_some_and(|st| {
        st.uid == target.document
            && st.current_slide().is_some_and(|slide| slide.id == target.slide)
            && st.shape(target.shape).and_then(all_text).is_some_and(|text| text == pending.text)
    });
    let delay = pending.due - ui.input(|input| input.time);
    if valid && delay > 0.0 && app.session.active().is_some_and(|st| st.selection.shapes == [target.shape]) {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(delay));
        return;
    }
    ui.ctx().data_mut(|data| data.remove::<PendingLookup>(id));
    if !valid {
        return;
    }
    if let Some(params) = app.with_sign_library(json!({"id": target.shape})) {
        let _ = app.run("signtext.refresh", params);
    }
    let cover = app.session.active().and_then(|st| st.shape(target.shape)).is_some_and(|shape| cover_table(shape).is_some());
    if cover && let Some(folder) = app.ui.picture_library.clone() {
        let _ = app.run("signcover.findPictures", json!({"id": target.shape, "library": folder}));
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
    if before.is_some_and(|(old, _)| old == target) && (app.ui.sign_library.is_some() || app.ui.picture_library.is_some()) {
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
        if !shape.has_sign_content() || shape.hidden || pending == Some(shape.id) {
            return;
        }
        let Some(transform) = shape_transform(st.shapes(), shape.id, Affine::IDENTITY, 0) else { return };
        for (_, sign, layout, content) in laid_out(&ctx, shape, transform) {
            let card = sign.arrangement == SignArrangement::Card;
            // A card shows one sign, so it lacks one only when none of its words has any.
            let marked = if !card {
                &layout.words
            } else if sign.annotations.is_empty() {
                &layout.signs
            } else {
                continue;
            };
            for (_, word) in marked.iter().filter(|(range, _)| missing(sign, range)) {
                let height = word.y1 - word.y0;
                // On a line without any picture there is no free place above the word: a small cross at its corner.
                let above = layout.words.iter().map(|(_, other)| other.y1).filter(|bottom| *bottom <= word.y0 + 1e-6).fold(0.0, f64::max);
                let (side, cx, cy) = if card {
                    (height * 0.25, (word.x0 + word.x1) / 2.0, (word.y0 + word.y1) / 2.0)
                } else if sign.arrangement == SignArrangement::Above && word.y0 - above >= height * 0.7 {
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

/// Where the tools go: beside the object, else above or below it. Without room for that they lie
/// over its right end, where the lines end before the edge more often than not.
fn tools_position(frame: Rect, room: Rect) -> Pos2 {
    let size = Vec2::new(TOOLS_WIDTH + 24.0, 320.0);
    let left = frame.left() - size.x - 8.0;
    let right = frame.right() + 8.0;
    let y = frame.top().clamp(room.top(), (room.bottom() - size.y).max(room.top()));
    let x = frame.left().clamp(room.left(), (room.right() - size.x).max(room.left()));
    if right + size.x <= room.right() {
        Pos2::new(right, y)
    } else if left >= room.left() {
        Pos2::new(left, y)
    } else if frame.top() - size.y - 8.0 >= room.top() {
        Pos2::new(x, frame.top() - size.y - 8.0)
    } else if frame.bottom() + size.y + 8.0 <= room.bottom() {
        Pos2::new(x, frame.bottom() + 8.0)
    } else {
        Pos2::new((room.right() - size.x).max(room.left()), y)
    }
}

/// Where the tools were put, and for what.
#[derive(Clone, Copy)]
struct Placed {
    target: Target,
    frame: Rect,
    room: Rect,
    at: Pos2,
}

/// The place of the tools `area` for the object at `frame`. They follow it when it is moved, turned
/// or made wider. While it only grows or shrinks at its lower end, as typing and the tools
/// themselves make it do, they stay where they are unless it would run into them.
fn follow(ui: &Ui, area: Id, target: Target, frame: Rect, room: Rect) -> Pos2 {
    let memory = Id::unique("educraft.sign-anchor");
    let placed = ui.ctx().data(|data| data.get_temp::<Placed>(memory)).filter(|placed| placed.target == target && placed.room == room);
    if let Some(placed) = placed {
        let near = |a: f32, b: f32| (a - b).abs() < 0.5;
        let same = near(placed.frame.left(), frame.left()) && near(placed.frame.top(), frame.top()) && near(placed.frame.right(), frame.right());
        let tools = ui.ctx().memory(|memory| memory.area_rect(area)).unwrap_or(Rect::from_min_size(placed.at, Vec2::splat(1.0)));
        let runs_into = tools.intersects(frame) && !tools.intersects(placed.frame);
        // A value being dragged in the tools must not lose them from under the pointer.
        let held = ui.input(|input| input.pointer.primary_down() && input.pointer.press_origin().is_some_and(|at| tools.contains(at)));
        if held || (same && !runs_into) {
            return placed.at;
        }
    }
    let at = tools_position(frame, room);
    ui.ctx().data_mut(|data| data.insert_temp(memory, Placed { target, frame, room, at }));
    at
}

fn alternatives(app: &mut SlideApp, ui: &Ui, target: Target, cell: CellAt, range: Range<usize>, text: String) -> Choices {
    let mut word = address(target, cell);
    word["start"] = json!(range.start);
    word["end"] = json!(range.end);
    let result = if let Some(params) = app.with_sign_library(word) {
        app.run("signtext.alternatives", params)
    } else {
        Err(tl!("Wähle zuerst einen Gebärdenordner aus.").into())
    };
    let pinned = text.get(range.clone()).and_then(|word| pinned(app, word));
    let mut popup =
        Choices { target, cell, add: false, range, text, options: Vec::new(), error: None, search: Search::default(), opening: true, pinned };
    match result {
        Ok(values) => popup.options = choices(ui.ctx(), &values),
        Err(error) => popup.error = Some(error),
    }
    popup
}

fn pinned(app: &mut SlideApp, word: &str) -> Option<Pinned> {
    let params = app.with_sign_library(json!({"word": word}))?;
    let found = app.run("signtext.exceptions", params).ok()?;
    let key = found["exceptions"][0]["key"].as_str().map(str::to_owned);
    Some(Pinned { word: found["word"].as_str()?.to_owned(), key })
}

/// The pin that keeps the picture `name` for the word; `true` when clicked.
fn pin_button(ui: &mut Ui, pinned: &Pinned, choice: &Choice) -> Option<Pick> {
    let on = pinned.key.as_ref() == Some(&choice.key);
    let label = format!("{} „{}“: {}", tl!("Immer zeigen für"), pinned.word, choice.name);
    IconButton::new(Icon::Pin.id())
        .label(label)
        .selected(on)
        .show(ui)
        .clicked()
        .then(|| if on { Pick::Forget } else { Pick::Always(choice.key.clone()) })
}

pub(crate) fn choices(ctx: &egui::Context, values: &serde_json::Value) -> Vec<Choice> {
    let choice = |value: &serde_json::Value| {
        let key = value["key"].as_str()?;
        let preview =
            value["preview"].as_str().and_then(deckcraft_engine::cmd::base64_decode).and_then(|bytes| deckcraft_render::decode_image(&bytes)).map(
                |rgba| {
                    let img = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
                    ctx.load_texture("sign alternative", img, egui::TextureOptions::LINEAR)
                },
            );
        let name = value["name"].as_str().unwrap_or(key);
        Some(Choice { key: key.into(), name: name.into(), current: value["current"].as_bool().unwrap_or(false), preview })
    };
    values.as_array().into_iter().flatten().filter_map(choice).collect()
}

/// Search once typing rests for a moment, so a fast typist does not wait for every letter.
pub(crate) fn update_search(
    app: &mut SlideApp,
    ctx: &egui::Context,
    search: &mut Search,
    folder: impl FnOnce(&SlideApp, serde_json::Value) -> Option<serde_json::Value>,
) {
    const REST: f64 = 0.12;
    if search.query == search.done {
        return;
    }
    let wait = search.typed + REST - ctx.input(|input| input.time);
    if wait > 0.0 {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        return;
    }
    search.done.clone_from(&search.query);
    search.hits = folder(app, json!({"query": search.query, "limit": 3}))
        .and_then(|params| app.run("signtext.search", params).ok())
        .map(|values| choices(ctx, &values))
        .unwrap_or_default();
}

/// The window with the best hits, beside the choices, and what was clicked; `pinned` adds the pins.
fn show_hits(ui: &Ui, search: &Search, beside: Rect, room: Rect, pinned: Option<&Pinned>) -> (Rect, Option<Pick>) {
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
                    ui.label(tl!("Nichts Passendes gefunden."));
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
                                picked = Some(Pick::Here(hit.key.clone()));
                            }
                            if let Some(pinned) = pinned {
                                let size = Vec2::splat(24.0);
                                let corner = Rect::from_min_size(response.rect.right_top() + Vec2::new(-size.x - 2.0, 2.0), size);
                                ui.painter().rect_filled(corner, 4.0, ui.visuals().window_fill);
                                let mut over = ui.new_child(egui::UiBuilder::new().max_rect(corner));
                                picked = pin_button(&mut over, pinned, hit).or(picked.take());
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
        self.show_in(ui, 90.0, live)
    }

    /// [`Self::show`] in a field `width` points wide.
    fn show_in(self, ui: &mut Ui, width: f32, live: &mut bool) -> Option<f64> {
        let name = Word::plain(crate::i18n::t(self.label));
        let side = SideLabel::new().kind(LabelKind::Glyph(GlyphLabel::icon(IconSpec::svg(self.icon.id())))).tooltip(name).layout(FieldLayout::Inside);
        // Whole numbers only. A fraction the text brought along shows until the value is changed.
        let decimals = if ui.input(|input| input.pointer.primary_down()) || self.value.fract().abs() < 1e-6 { 0 } else { 2 };
        let shown = ui.allocate_ui(Vec2::new(width, 24.0), |ui| {
            Field::new(name).side(side).id_salt(self.label).show(ui, |ui, _| {
                NumberField::new(name, Bind::given(Some(self.value)))
                    .range(self.range.clone())
                    .step(self.step)
                    .scrub_step(self.drag)
                    .scrub_by_label()
                    .unit_kind(self.unit)
                    .commit_decimals(0)
                    .max_decimals(decimals)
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
        new.copied().flatten().map(f64::round).filter(|new| (new - self.value).abs() > 1e-9)
    }
}

/// The row the tools act on: the one typed in or selected, else the one last used, else the last.
fn current_row(app: &SlideApp, target: Target, rows: usize, last_used: Option<usize>) -> usize {
    let selection = app.session.active().map(|st| &st.selection);
    let typing = selection.and_then(|sel| sel.text.as_ref()).filter(|t| t.shape == target.shape).and_then(|t| t.cell).map(|cell| cell.0);
    let picked = selection.and_then(|sel| sel.cells).filter(|(id, ..)| *id == target.shape).map(|(_, first, _)| first.0);
    typing.or(picked).or(last_used).unwrap_or(rows).min(rows.saturating_sub(1))
}

/// Where the row last used in table `target` is kept, for the time no cell is being edited.
fn row_memory(target: Target) -> Id {
    Id::unique(("educraft.sign-row", target))
}

/// The buttons that add and remove table rows; the command clicked.
fn row_tools(ui: &mut Ui, rows: usize) -> Option<&'static str> {
    let mut clicked = None;
    let mut button = |ui: &mut Ui, icon: Icon, name, command, enabled| {
        if IconButton::new(icon.id()).label(name).enabled(enabled).show(ui).clicked() {
            clicked = Some(command);
        }
    };
    button(ui, Icon::InsertAbove, tl!("Zeile darüber einfügen"), "table.insertRowAbove", true);
    button(ui, Icon::InsertBelow, tl!("Zeile darunter einfügen"), "table.insertRowBelow", true);
    // The button that removes stands in the last of four places, as on a cover.
    ui.add_space(24.0);
    button(ui, Icon::Minus, tl!("Zeile löschen"), "table.deleteRow", rows > 1);
    clicked
}

/// What the background colour of table `target` goes to: the cells selected in it, else `tile`.
fn tile_paint(app: &SlideApp, target: Target, tile: Vec<(usize, usize)>) -> SignPaint {
    let selected = app.session.active().and_then(|st| st.selection.cells).is_some_and(|(id, ..)| id == target.shape);
    SignPaint::Cells(target.shape, (!selected).then_some(tile))
}

/// Where the field last used in cover `target` is kept.
fn field_memory(target: Target) -> Id {
    Id::unique(("educraft.sign-field", target))
}

fn field_cells(table: &Table) -> Vec<(usize, usize)> {
    table.sign_cells().filter(|((r, c), _)| table.cell(*r, *c).is_some_and(deckcraft_model::Cell::is_card)).map(|(cell, _)| cell).collect()
}

/// The cell the cover tools act on: the one typed in or selected, else the one last used, else the
/// last field. It can be the heading.
fn current_field(app: &SlideApp, ui: &Ui, target: Target, fields: &[(usize, usize)]) -> (usize, usize) {
    let selection = app.session.active().map(|st| &st.selection);
    let typing = selection.and_then(|sel| sel.text.as_ref()).filter(|t| t.shape == target.shape).and_then(|t| t.cell);
    let picked = selection.and_then(|sel| sel.cells).filter(|(id, ..)| *id == target.shape).map(|(_, first, _)| first);
    let known = |cell: &(usize, usize)| *cell == (0, 0) || fields.contains(cell);
    let last_used = || ui.ctx().data(|data| data.get_temp(field_memory(target)));
    typing.or(picked).or_else(last_used).filter(known).or(fields.last().copied()).unwrap_or_default()
}

/// The buttons that add, move and remove the fields of a cover.
fn field_tools(ui: &mut Ui, fields: &[(usize, usize)], current: (usize, usize)) -> Option<(&'static str, serde_json::Value)> {
    let place = fields.iter().position(|cell| *cell == current);
    let cell = json!([current.0, current.1]);
    let mut clicked = None;
    let after = if place.is_some() { json!({"after": cell}) } else { json!({}) };
    let last = fields.len().saturating_sub(1);
    let buttons = [
        (Icon::Plus, tl!("Feld hinzufügen"), "signcover.addField", after, true),
        (Icon::ChevronLeft, tl!("Feld nach vorn"), "signcover.moveField", json!({"cell": cell, "by": -1}), place.is_some_and(|place| place > 0)),
        (Icon::ChevronRight, tl!("Feld nach hinten"), "signcover.moveField", json!({"cell": cell, "by": 1}), place.is_some_and(|place| place < last)),
        (Icon::Minus, tl!("Feld entfernen"), "signcover.removeField", json!({"cell": cell}), place.is_some() && last > 0),
    ];
    for (icon, name, command, params, enabled) in buttons {
        if IconButton::new(icon.id()).label(name).enabled(enabled).show(ui).clicked() {
            clicked = Some((command, params));
        }
    }
    clicked
}

/// Run a field command. The tools stay with the field, and a new one can be typed in right away.
fn change_fields(app: &mut SlideApp, ui: &Ui, target: Target, command: &str, mut params: serde_json::Value) {
    params["id"] = json!(target.shape);
    let Ok(done) = app.run(command, params) else { return };
    let cell: Option<(usize, usize)> = serde_json::from_value(done["cell"].clone()).ok();
    ui.ctx().data_mut(|data| match cell {
        Some(cell) => {
            data.insert_temp(field_memory(target), cell);
        }
        None => data.remove::<(usize, usize)>(field_memory(target)),
    });
    if command == "signcover.addField" {
        let _ = app.run("text.edit", json!({"id": target.shape, "cell": done["cell"]}));
    }
}

/// The part of a table the tools act on.
struct Part {
    /// The cell its words are typed into.
    cell: (usize, usize),
    /// The cells the background colour fills.
    tile: Vec<(usize, usize)>,
}

/// The row of a recipe page or the field of a cover the tools act on, kept for the time nothing
/// in the table is being edited.
fn current_part(app: &SlideApp, ui: &Ui, target: Target, texts: &[Shown], (rows, columns): (usize, usize), cover: Option<&[(usize, usize)]>) -> Part {
    if let Some(fields) = cover {
        let cell = current_field(app, ui, target, fields);
        ui.ctx().data_mut(|data| data.insert_temp(field_memory(target), cell));
        return Part { cell, tile: vec![cell] };
    }
    let row = current_row(app, target, rows, ui.ctx().data(|data| data.get_temp(row_memory(target))));
    ui.ctx().data_mut(|data| data.insert_temp(row_memory(target), row));
    let cell = texts.iter().filter_map(|text| text.cell).find(|cell| cell.0 == row).unwrap_or((row, 0));
    // The picture and the sentence of a row are one tile.
    Part { cell, tile: (0..columns).map(|column| (row, column)).collect() }
}

/// Outline on the slide the part of table `target` that the tools act on. Selected cells are marked already.
fn mark_part(app: &SlideApp, ui: &Ui, space: &CanvasSpace, target: Target, part: &Part) {
    let marked = || {
        let st = app.session.active().filter(|st| st.selection.cells.is_none())?;
        let ShapeKind::Table(table) = &st.shape(target.shape)?.kind else { return None };
        let transform = shape_transform(st.shapes(), target.shape, Affine::IDENTITY, 0)?;
        let heights = deckcraft_engine::cmd::table_drawn_heights(&st.doc, &st.selection, table);
        let cells = deckcraft_render::table_cell_rects(table, &heights).into_iter().filter(|(r, c, _)| part.tile.contains(&(*r, *c)));
        let rect = cells.map(|(.., rect)| rect).reduce(|all, rect| all.union(rect))?;
        Some(Turned::new(rect, transform, space))
    };
    if let Some(turned) = marked() {
        let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(space.view.rect));
        turned.frame(&painter, egui::Color32::TRANSPARENT, egui::Stroke::new(2.5, ui.visuals().selection.stroke.color));
    }
}

/// What a click in the first row of the tools changed.
#[derive(Default)]
struct Header {
    framed: Option<bool>,
    split: bool,
}

/// The first row of the tools. Every sign object has the same buttons in the same places; a table
/// (`part`), whose lines are always there, has their colour in the place of the frame.
fn header(app: &mut SlideApp, ui: &mut Ui, target: Target, framed: bool, part: Option<&Part>) -> Header {
    let mut done = Header::default();
    let row = Vec2::new(TOOLS_WIDTH, ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let edit = if part.is_some() { tl!("Text bearbeiten") } else { tl!("Gebärdentext bearbeiten") };
        if IconButton::new(Icon::Pencil.id()).label(edit).show(ui).clicked() {
            match part {
                Some(part) => drop(app.run("text.edit", address(target, Some(part.cell)))),
                None => app.open_dialog("signText", json!({"shapeId": target.shape})),
            }
        }
        if part.is_some() {
            sign_frame_color(app, ui, target.shape);
        } else if IconButton::new(Icon::SignFrame.id()).label(tl!("Rahmen")).selected(framed).show(ui).clicked() {
            done.framed = Some(!framed);
        }
        ui.add(egui::Separator::default().spacing(8.0));
        super::sign_presets::button(app, ui, target.shape);
        if IconButton::new(Icon::SignExceptions.id()).label(tl!("Eigene Zuordnungen")).show(ui).clicked() {
            app.open_dialog("signExceptions", json!({}));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            done.split = IconButton::new(Icon::SignSplit.id()).label(tl!("In Einzelteile auflösen")).show(ui).clicked();
            reset_rotation(app, ui, target);
        });
    });
    done
}

/// The buttons that move the object one layer up or down among the objects of the slide.
fn layer_buttons(app: &mut SlideApp, ui: &mut Ui, target: Target) {
    let place = app.session.active().and_then(|st| {
        let place = st.shapes().iter().position(|shape| shape.id == target.shape)?;
        Some((place, st.shapes().len()))
    });
    // Inside a group its place is not known here, and the command takes care of the ends.
    let (raise, lower) = place.map_or((true, true), |(place, count)| (place + 1 < count, place > 0));
    for (icon, name, command, enabled) in [
        (Icon::BringForward, tl!("Eine Ebene nach vorn"), "arrange.bringForward", raise),
        (Icon::SendBackward, tl!("Eine Ebene nach hinten"), "arrange.sendBackward", lower),
    ] {
        if IconButton::new(icon.id()).label(name).enabled(enabled).show(ui).clicked() {
            let _ = app.run(command, json!({"ids": [target.shape]}));
        }
    }
}

/// The button that turns the object back upright.
fn reset_rotation(app: &mut SlideApp, ui: &mut Ui, target: Target) {
    let turned = app.session.active().and_then(|st| st.shape(target.shape)?.xfrm).is_some_and(|x| x.rot != 0.0);
    if IconButton::new(Icon::RotateReset.id()).label(tl!("Drehwinkel auf 0° zurücksetzen")).enabled(turned).show(ui).clicked() {
        let _ = app.run("shape.rotate", json!({"ids": [target.shape], "deg": 0}));
    }
}

/// The choice of a picture for one field of a cover.
#[derive(Clone)]
struct PictureChoice {
    shape: ShapeId,
    cell: (usize, usize),
    text: String,
    search: Search,
}

const PICTURE_CHOICE: &str = "educraft.cover-picture";

/// The window that offers the folder's pictures for a field, beside a file of one's own.
fn show_picture_choice(app: &mut SlideApp, ui: &Ui, field: Option<(Rect, String)>, room: Rect) {
    let memory = Id::unique(PICTURE_CHOICE);
    let Some(mut choice) = ui.ctx().data(|data| data.get_temp::<PictureChoice>(memory)) else { return };
    let (Some((rect, _)), Some(folder)) = (field.filter(|(_, text)| *text == choice.text), app.ui.picture_library.clone()) else {
        ui.ctx().data_mut(|data| data.remove::<PictureChoice>(memory));
        return;
    };
    let mut close = ui.input(|input| input.key_pressed(egui::Key::Escape));
    let mut own = false;
    let shown = egui::Area::new(Id::unique("educraft.cover-picture-window"))
        .order(egui::Order::Foreground)
        .fixed_pos(anchored(rect, room, 255.0, 130.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(245.0);
                ui.horizontal(|ui| {
                    ui.strong(tl!("Bild auswählen"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let button = ui.add_sized([22.0, 22.0], egui::Button::new("×").frame(false));
                        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("× {}", tl!("Schließen"))));
                        close |= button.clicked();
                    });
                });
                own = ui.button(tl!("Eigenes Bild einfügen …")).clicked();
                let name = tl!("Im Bilder-Ordner suchen");
                let before = choice.search.query.clone();
                TextField::search(name, Bind::bound(&mut choice.search.query)).placeholder(name).sizing(Sizing::FillWidth).show(ui);
                if choice.search.query != before {
                    choice.search.typed = ui.input(|input| input.time);
                }
            });
        });
    let in_folder = |params: serde_json::Value| {
        let mut params = params;
        params["library"] = json!(folder);
        params
    };
    update_search(app, ui.ctx(), &mut choice.search, |_, params| Some(in_folder(params)));
    let mut hits = Rect::NOTHING;
    let mut picked = None;
    if !choice.search.done.trim().is_empty() && !choice.search.query.trim().is_empty() {
        (hits, picked) = show_hits(ui, &choice.search, shown.response.rect, room, None);
    }
    let address = json!({"id": choice.shape, "cell": [choice.cell.0, choice.cell.1]});
    if own {
        app.pick_and_run("picture", "signtable.picture", address);
        close = true;
    } else if let Some(Pick::Here(key)) = picked {
        let mut params = in_folder(address);
        params["key"] = json!(key);
        close |= app.run("signtable.picture", params).is_ok();
    }
    // The click that opened the window lies in the field.
    let outside = ui
        .input(|input| input.pointer.any_click().then(|| input.pointer.interact_pos()).flatten())
        .is_some_and(|at| !hits.contains(at) && !shown.response.rect.contains(at) && !rect.contains(at));
    ui.ctx().data_mut(|data| {
        if close || outside {
            data.remove::<PictureChoice>(memory);
        } else {
            data.insert_temp(memory, choice);
        }
    });
}

/// Run a row command; a new row takes the caret so its sentence can be typed right away.
fn change_rows(app: &mut SlideApp, target: Target, command: &str, row: usize) {
    if app.run(command, json!({"id": target.shape, "row": row})).is_err() {
        return;
    }
    let new = match command {
        "table.insertRowAbove" => row,
        "table.insertRowBelow" => row + 1,
        _ => {
            let _ = app.run("text.exit", json!({}));
            return;
        }
    };
    let cell = app.session.active().and_then(|st| st.shape(target.shape)).and_then(|shape| {
        let ShapeKind::Table(table) = &shape.kind else { return None };
        table.sign_cells().map(|(cell, _)| cell).find(|cell| cell.0 == new)
    });
    if let Some(cell) = cell {
        let _ = app.run("text.edit", json!({"id": target.shape, "cell": [cell.0, cell.1]}));
    }
}

/// The picture cells of the slide's tables: an empty one offers to pick a picture, and in a
/// selected table a click on a picture changes it.
pub(super) fn show_cell_pictures(app: &mut SlideApp, ui: &Ui, space: &CanvasSpace) {
    let mut cells = Vec::new();
    // Fields and headings without words, which the editor names so they can be found.
    let mut empty = Vec::new();
    if let Some(st) = app.session.active().filter(|st| st.selection.target == deckcraft_engine::Target::Slides) {
        deckcraft_model::walk(st.shapes(), &mut |shape, _| {
            let ShapeKind::Table(table) = &shape.kind else { return };
            if shape.hidden || shape.locked || !table.has_special_cells() {
                return;
            }
            let Some(transform) = shape_transform(st.shapes(), shape.id, Affine::IDENTITY, 0) else { return };
            let Some(ctx) = st.current_slide().and_then(|slide| Ctx::for_slide(&st.doc, slide)) else { return };
            let fields = if table.is_cover() { field_cells(table) } else { Vec::new() };
            if table.is_cover() {
                let typing = st.selection.text.as_ref().filter(|text| text.shape == shape.id).and_then(|text| text.cell);
                let heights = deckcraft_engine::cmd::table_drawn_heights(&st.doc, &st.selection, table);
                for (r, c, rect) in deckcraft_render::table_cell_rects(table, &heights) {
                    let Some(sign) = table.cell(r, c).and_then(|cell| cell.sign_text.as_ref()) else { continue };
                    if sign.text.is_empty() && typing != Some((r, c)) {
                        empty.push((Turned::new(rect, transform, space), sign.arrangement == SignArrangement::Card));
                    }
                }
            }
            for (r, c, rect) in deckcraft_render::table_picture_boxes(&ctx, table) {
                if let Some(cell) = table.cell(r, c)
                    && let Some(picture) = &cell.picture
                {
                    let selected = st.selection.shapes == [shape.id];
                    let field = fields.iter().position(|field| *field == (r, c)).map(|field| (field, cell.plain_text()));
                    cells.push((shape.id, r, c, Turned::new(rect, transform, space), picture.media.is_some(), selected, field));
                }
            }
        });
    }
    let room = ui.clip_rect().intersect(space.view.rect);
    for (turned, card) in empty {
        let rect = turned.upright();
        let font = egui::TextStyle::Body.resolve(ui.style());
        let painter = ui.painter().with_clip_rect(room);
        let (at, align, hint) = if card {
            (rect.center_bottom() - Vec2::new(0.0, 6.0), egui::Align2::CENTER_BOTTOM, tl!("Wort eingeben"))
        } else {
            (rect.left_center() + Vec2::new(8.0, 0.0), egui::Align2::LEFT_CENTER, tl!("Überschrift eingeben"))
        };
        turned.text(&painter, at, align, hint.to_string(), font, ui.visuals().weak_text_color());
    }
    let choosing = ui.ctx().data(|data| data.get_temp::<PictureChoice>(Id::unique(PICTURE_CHOICE)));
    let chosen = choosing.and_then(|choice| {
        let (.., rect, _, _, field) = cells.iter().find(|(id, r, c, ..)| *id == choice.shape && (*r, *c) == choice.cell)?;
        Some((rect.bounds(), field.as_ref()?.1.clone()))
    });
    show_picture_choice(app, ui, chosen, room);
    for (id, r, c, turned, filled, selected, field) in cells {
        let area = turned.click_area().intersect(room);
        if !area.is_positive() || (filled && !selected) {
            continue;
        }
        let place = match &field {
            Some((field, _)) => format!("{} {}", tl!("Feld"), field + 1),
            None => format!("{} {}", tl!("Zeile"), r + 1),
        };
        let response = ui.interact(area, Id::unique(("sign-cell-picture", id, r, c)), Sense::click());
        let name = if filled { tl!("Bild ändern") } else { tl!("Bild einfügen") };
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{name}, {place}")));
        let visuals = ui.style().interact(&response);
        if !filled {
            let painter = ui.painter().with_clip_rect(room);
            turned.frame(&painter, ui.visuals().faint_bg_color, visuals.fg_stroke);
            turned.text(
                &painter,
                turned.center,
                egui::Align2::CENTER_CENTER,
                if field.is_some() { format!("+ {}", tl!("Bild")) } else { format!("+ {name}") },
                egui::TextStyle::Button.resolve(ui.style()),
                ui.visuals().strong_text_color(),
            );
        } else if response.hovered() || response.has_focus() {
            turned.frame(&ui.painter().with_clip_rect(room), egui::Color32::TRANSPARENT, visuals.fg_stroke);
        }
        let address = json!({"id": id, "cell": [r, c]});
        if filled {
            let corner = Rect::from_center_size(turned.place(turned.upright().right_top() + Vec2::new(-12.0, 12.0)), Vec2::splat(20.0));
            let clear = ui.interact(corner, Id::unique(("sign-cell-clear", id, r, c)), Sense::click());
            let painter = ui.painter().with_clip_rect(room);
            painter.circle(corner.center(), 9.0, ui.visuals().window_fill, ui.style().interact(&clear).fg_stroke);
            painter.text(
                corner.center(),
                egui::Align2::CENTER_CENTER,
                "×",
                egui::TextStyle::Button.resolve(ui.style()),
                ui.visuals().strong_text_color(),
            );
            clear.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("× {}, {place}", tl!("Bild entfernen"))));
            if clear.clicked() {
                let mut params = address;
                params["none"] = json!(true);
                let _ = app.run("signtable.picture", params);
                continue;
            }
        }
        if response.clicked() {
            match field.filter(|_| app.ui.picture_library.is_some()) {
                Some((_, text)) => {
                    // The longest word is the thing itself, without its amount.
                    let query = text.split_whitespace().max_by_key(|word| word.len()).unwrap_or_default().to_owned();
                    let choice = PictureChoice { shape: id, cell: (r, c), text, search: Search { query, ..Search::default() } };
                    ui.ctx().data_mut(|data| data.insert_temp(Id::unique(PICTURE_CHOICE), choice));
                }
                None => app.pick_and_run("picture", "signtable.picture", address),
            }
        }
    }
}

pub(super) fn show(app: &mut SlideApp, ui: &mut Ui, space: &CanvasSpace) {
    let memory = Id::unique("educraft.sign-choice");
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
        if shape.locked || !shape.has_sign_content() {
            return None;
        }
        // A table is as high as its rows are drawn.
        let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, shape);
        let transform = shape_transform(st.shapes(), *id, Affine::IDENTITY, 0)?;
        let ctx = Ctx::for_slide(&st.doc, slide)?;
        let on_screen = |(cell, sign, layout, content): (CellAt, &SignText, deckcraft_render::sign_text::Layout, Affine)| Shown {
            cell,
            sign: sign.clone(),
            words: layout.words.into_iter().map(|(range, rect)| (range, screen_rect(rect, content, space))).collect(),
            signs: layout.signs.into_iter().map(|(range, rect)| (range, screen_rect(rect, content, space))).collect(),
        };
        let texts: Vec<_> = laid_out(&ctx, shape, transform).into_iter().map(on_screen).collect();
        let rows = if let ShapeKind::Table(table) = &shape.kind { Some((table.n_rows(), table.n_cols())) } else { None };
        let cover = cover_table(shape).map(field_cells);
        Some((
            Target { document: st.uid, slide: slide.id, shape: *id },
            texts.first()?.sign.clone(),
            all_text(shape)?,
            rows,
            cover,
            shape.line.as_ref().and_then(|line| line.width).unwrap_or(1.0),
            screen_rect(deckcraft_geom::Rect::new(0.0, 0.0, x.w, x.h), transform, space),
            texts,
        ))
    })();
    let Some((target, look, all_words, rows, cover, frame_width, frame, texts)) = current else {
        ui.ctx().data_mut(|d| d.remove::<Choices>(memory));
        return;
    };
    let room = ui.clip_rect();
    if !frame.intersects(room) {
        return;
    }
    schedule_lookup(app, ui, lookup_id, target, &all_words);
    let editing = app.session.active().is_some_and(|st| st.selection.text.as_ref().is_some_and(|t| t.shape == target.shape));
    let mut change = json!({"id": target.shape});
    let area = Id::unique(("educraft.sign-tools", target));
    let position = follow(ui, area, target, frame, room);
    let part = rows.map(|size| current_part(app, ui, target, &texts, size, cover.as_deref()));
    if let Some(part) = &part {
        mark_part(app, ui, space, target, part);
    }
    // The sizes shown are those of the heading while that is in use, else of all fields.
    let used = part.as_ref().filter(|_| cover.is_some()).and_then(|part| texts.iter().find(|text| text.cell == Some(part.cell)));
    let look = used.map_or(look, |text| text.sign.clone());
    let heading = look.arrangement == SignArrangement::Behind;
    let mut split = false;
    let mut live = false;
    let mut font_size = None;
    let mut row_change = None;
    let mut field_change = None;
    let tools = egui::Area::new(area).order(egui::Order::Foreground).fixed_pos(position).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
            let done = header(app, ui, target, look.framed, part.as_ref());
            split = done.split;
            if let Some(framed) = done.framed {
                change["framed"] = json!(framed);
            }
            let paint = match &part {
                Some(part) => tile_paint(app, target, part.tile.clone()),
                None => SignPaint::Object(target.shape),
            };
            ui.separator();
            sign_text_tools(app, ui, TOOLS_WIDTH, &paint, |app, ui| layer_buttons(app, ui, target));
            let points = |icon, label, value, range, step, drag| Setting { icon, label, value, range, step, drag, unit: UnitKind::Points };
            let size = look.styles.first().and_then(|style| style.props.size).unwrap_or(16.0);
            ui.horizontal(|ui| {
                // The field and four buttons just fit.
                ui.spacing_mut().item_spacing.x = 0.0;
                font_size = points(Icon::FontGrow, "Schriftgröße", size, 1.0..=4000.0, 1.0, 0.25).show(ui, &mut live);
                ui.add_space(2.0);
                match (&part, &cover, rows) {
                    (Some(part), Some(fields), _) => field_change = field_tools(ui, fields, part.cell),
                    (Some(part), None, Some((rows, _))) => row_change = row_tools(ui, rows).map(|command| (command, part.cell.0)),
                    _ => {}
                }
            });
            let mut percent = |ui: &mut Ui, key: &str, icon, label, factor: f64, min: f64, step: f64| {
                let setting = Setting { icon, label, value: factor * 100.0, range: min..=400.0, step, drag: 1.0, unit: UnitKind::Percent };
                if let Some(percent) = setting.show(ui, &mut live) {
                    change[key] = json!(percent / 100.0);
                }
            };
            ui.horizontal(|ui| {
                percent(ui, "wordSpacing", Icon::CharSpacing, "Wortabstand", look.word_spacing, 0.0, 10.0);
                percent(ui, "lineSpacing", Icon::LineSpacing, "Zeilenabstand", look.line_spacing, 0.0, 10.0);
            });
            ui.separator();
            ui.horizontal(|ui| {
                percent(ui, "pictureScale", Icon::Picture, "Bildgröße", look.picture_scale, 25.0, 10.0);
                // The signs of a heading stand behind its text.
                if !heading {
                    percent(ui, "pictureGap", Icon::SignPictureGap, "Abstand Bild–Text", look.picture_gap, 0.0, 5.0);
                }
            });
            if look.framed {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let radius = points(Icon::CornerRadius, "Eckradius", look.corner_radius, 0.0..=200.0, 1.0, 0.5);
                    if let Some(radius) = radius.show_in(ui, 84.0, &mut live) {
                        change["cornerRadius"] = json!(radius);
                    }
                    let width = points(Icon::LineWeight, "Linienstärke", frame_width, 1.0..=20.0, 1.0, 0.1);
                    if let Some(width) = width.show_in(ui, 76.0, &mut live) {
                        change["frameWidth"] = json!(width);
                    }
                    sign_frame_color(app, ui, target.shape);
                });
            }
        });
    });
    if split {
        let _ = app.run("text.exit", json!({}));
        match app.run("signtext.split", json!({"id": target.shape})) {
            Ok(_) => app.set_status(tl!("In Einzelteile aufgelöst. Rückgängig setzt das Objekt wieder zusammen.").to_string()),
            Err(error) => app.set_status(error),
        }
        return;
    }
    if let Some((command, row)) = row_change {
        change_rows(app, target, command, row);
        ui.ctx().data_mut(|d| d.remove::<Choices>(memory));
        return;
    }
    if let Some((command, params)) = field_change {
        change_fields(app, ui, target, command, params);
        ui.ctx().data_mut(|d| d.remove::<Choices>(memory));
        return;
    }
    if live {
        app.session.begin_live_edit(LIVE);
    }
    if cover.is_some() {
        change["heading"] = json!(heading);
        if let Some(size) = font_size.take() {
            change["size"] = json!(size);
        }
    }
    if let Some(size) = font_size {
        // The size of the whole object, also while its text is being edited on the slide.
        let _ = app.run("text.exit", json!({}));
        let _ = app.run("format.size", json!({"size": size}));
    }
    if change.as_object().is_some_and(|p| p.keys().any(|key| key != "id" && key != "heading")) {
        let _ = app.run(if cover.is_some() { "signcover.set" } else { "signtext.set" }, change);
    }
    if editing {
        // The words now belong to the text editor.
        ui.ctx().data_mut(|d| d.remove::<Choices>(memory));
        return;
    }
    let mut opened = false;
    for (text, apart, range, rect) in texts.iter().flat_map(|text| {
        let words = text.words.iter().map(move |(range, rect)| (text, false, range, rect));
        words.chain(text.signs.iter().map(move |(range, rect)| (text, true, range, rect)))
    }) {
        let sign = &text.sign;
        let rect = rect.intersect(room);
        if !rect.is_positive() || rect.intersects(tools.response.rect) {
            continue;
        }
        let response = ui.interact(rect, Id::unique(("sign-word", target.shape, text.cell, apart, range.start)), Sense::click());
        let ambiguous = annotation(sign, range).is_some_and(|a| a.ambiguous && !a.hidden);
        if ambiguous {
            ambiguity_mark(ui, rect);
        }
        if let Some(word) = sign.text.get(range.clone()) {
            let note = if ambiguous {
                format!(", {}", tl!("mehrere Gebärden passen"))
            } else if app.ui.sign_library.is_some() && missing(sign, range) {
                format!(", {}", tl!("keine Gebärde gefunden"))
            } else {
                String::new()
            };
            let name = if apart { tl!("Gebärde") } else { tl!("Gebärden zur Auswahl") };
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{name} · {word}{note}")));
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
            if let Some(cell) = text.cell {
                ui.ctx().data_mut(|d| {
                    d.insert_temp(row_memory(target), cell.0);
                    d.insert_temp(field_memory(target), cell);
                });
            }
            opened = true;
            let popup = alternatives(app, ui, target, text.cell, range.clone(), sign.text.clone());
            ui.ctx().data_mut(|d| d.insert_temp(memory, popup));
        }
    }
    let popup = ui.ctx().data(|d| d.get_temp::<Choices>(memory));
    let shown_text =
        popup.as_ref().filter(|p| p.target == target).and_then(|p| texts.iter().find(|text| text.cell == p.cell && text.sign.text == p.text));
    let (Some(mut popup), Some(Shown { cell, sign, words, .. })) = (popup, shown_text) else {
        ui.ctx().data_mut(|d| d.remove::<Choices>(memory));
        return;
    };
    let anchor = words.iter().find(|(range, _)| range == &popup.range).map_or(frame, |(_, rect)| *rect);
    // Escape first empties the search field.
    let mut close = popup.search.query.is_empty() && ui.input(|events| events.key_pressed(egui::Key::Escape));
    let mut pick = None;
    let mut overview = false;
    // The eye also takes away the cross of a word that needs no sign.
    let visible = !annotation(sign, &popup.range).is_some_and(|a| a.hidden);
    let mut hide = None;
    let mut remove = None;
    let pictures = annotation(sign, &popup.range).map_or(&[][..], |a| &a.pictures);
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
                        if popup.pinned.is_some() {
                            overview = IconButton::new(Icon::SignExceptions.id()).label(tl!("Eigene Zuordnungen")).show(ui).clicked();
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
                    let mut field = TextField::search(name, Bind::bound(&mut popup.search.query)).placeholder(name).sizing(Sizing::FillWidth);
                    if std::mem::take(&mut popup.opening) {
                        field = field.request_focus(FocusRequest::Take);
                    }
                    field.show(ui);
                    if popup.search.query != before {
                        popup.search.typed = ui.input(|input| input.time);
                    }
                }
                if visible && !pictures.is_empty() {
                    if let [_, _, ..] = pictures {
                        ui.horizontal_wrapped(|ui| {
                            for (index, picture) in pictures.iter().enumerate() {
                                let name = std::path::Path::new(&picture.sign_id).file_stem().unwrap_or_default().to_string_lossy();
                                let button = ui.button(format!("× {name}"));
                                button.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("× {name} {}", tl!("entfernen"))));
                                if button.clicked() {
                                    remove = Some(index);
                                }
                            }
                        });
                    }
                    let name = format!("+ {}", tl!("Weitere Gebärde daneben"));
                    let button = ui.add(egui::Button::new(&name).selected(popup.add));
                    button.widget_info(|| WidgetInfo::selected(Role::Button, true, popup.add, &name));
                    if button.clicked() {
                        popup.add = !popup.add;
                    }
                }
                egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                    for option in &popup.options {
                        let button = if let Some(preview) = &option.preview {
                            egui::Button::image_and_text(egui::Image::from_texture(preview).max_size(Vec2::splat(35.0)), &option.name)
                        } else {
                            egui::Button::new(&option.name)
                        };
                        ui.horizontal(|ui| {
                            if let Some(pinned) = &popup.pinned {
                                pick = pin_button(ui, pinned, option).or(pick.take());
                            }
                            if ui.add(button.selected(option.current).truncate()).clicked() {
                                pick = Some(Pick::Here(option.key.clone()));
                            }
                        });
                    }
                });
            });
        });
    update_search(app, ui.ctx(), &mut popup.search, SlideApp::with_sign_library);
    let mut hits = Rect::NOTHING;
    if !popup.search.done.trim().is_empty() && !popup.search.query.trim().is_empty() {
        let (rect, picked) = show_hits(ui, &popup.search, shown.response.rect, room, popup.pinned.as_ref());
        hits = rect;
        pick = pick.or(picked);
    }
    let in_hits = ui.input(|input| input.pointer.interact_pos()).is_some_and(|at| hits.contains(at));
    let mut word = address(target, *cell);
    word["start"] = json!(popup.range.start);
    word["end"] = json!(popup.range.end);
    if let Some(index) = remove {
        let mut params = word.clone();
        params["index"] = json!(index);
        let _ = app.run("signtext.removeSign", params);
    }
    if overview {
        app.open_dialog("signExceptions", json!({}));
        close = true;
    }
    match pick {
        Some(Pick::Here(key)) => close |= replace(app, &word, &key, popup.add).is_ok(),
        Some(Pick::Always(key)) => {
            match pin(app, target, &word, popup.pinned.as_ref().map(|pinned| pinned.word.as_str()).unwrap_or_default(), &key) {
                Ok(()) => close = true,
                Err(error) => popup.error = Some(error),
            }
        }
        Some(Pick::Forget) => {
            if let Some(pinned) = &mut popup.pinned
                && let Some(params) = app.with_sign_library(json!({"word": pinned.word}))
            {
                match app.run("signtext.removeException", params) {
                    Ok(_) => pinned.key = None,
                    Err(error) => popup.error = Some(error),
                }
            }
        }
        None => {}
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

/// Show the picture `key` at `word`, beside the others there if `add`.
fn replace(app: &mut SlideApp, word: &serde_json::Value, key: &str, add: bool) -> Result<(), String> {
    let mut params = app.with_sign_library(word.clone()).ok_or(tl!("Wähle zuerst einen Gebärdenordner aus."))?;
    params["key"] = json!(key);
    params["add"] = json!(add);
    app.run("signtext.replaceSign", params).map(|_| ())
}

/// Keep the picture `key` for `term` and show it, also at the other places of the object that had none.
fn pin(app: &mut SlideApp, target: Target, word: &serde_json::Value, term: &str, key: &str) -> Result<(), String> {
    let params = app.with_sign_library(json!({"word": term, "key": key, "exact": true})).ok_or(tl!("Wähle zuerst einen Gebärdenordner aus."))?;
    app.run("signtext.setException", params)?;
    replace(app, word, key, false)?;
    if let Some(params) = app.with_sign_library(json!({"id": target.shape})) {
        app.run("signtext.refresh", params)?;
    }
    Ok(())
}
