//! Home ribbon controls over the registered command surface.

use craft::font_manager::picker::{FontPicker, FontPickerKind, HostFontGroup, NameClick};
use craft::menu::ribbon::{RibbonGroup, RibbonRow};
use craft::ui::buttons::{Arrangement, Button, ControlPlace, IconButton, PopupMark, SplitButton, SplitMenu, ToggleButton};
use craft::ui::contract::{Bind, Entry, Gap, PopupKind, Props, Show, ShowContainer, Sizing, TooltipSpec, Trigger};
use craft::ui::controls::disclosure::DisclosureGlyph;
use craft::ui::display::Divider;
use craft::ui::layout_components::{Row, Stack};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::popover::Popover;
use craft::ui::primitives::{IconMark, IconSpec};
use craft::ui::runtime::commands::{self, CommandRef};
use craft::ui::runtime::env::{Env, Overrides, Word, with_env};
use craft::ui::style::DataColor;
use craft::ui::text::{NumberField, NumberPick, PresetClick};
use deckcraft_model::{ColorRef, Fill, Line, ShapeId, ShapeKind};
use egui::{Color32, Ui};
use serde_json::{Value, json};

use super::arrange::arrange_menu;
use super::galleries::{
    self, LayoutPick, apply_fill, cref_param, effects_menu, layout_gallery, outline_menu, quick_styles, shapes_gallery, smartart_gallery,
};
use super::{fmt_state, fonts};
use crate::SlideApp;
use crate::icons::Icon;
use crate::panels::color_row::{color_menu, take_color_answer};

const HIGHLIGHT_KEY: &str = "ribbon.home.highlight";
const FONT_COLOR_KEY: &str = "ribbon.home.fontColor";
const SHAPE_FILL_KEY: &str = "ribbon.home.shapeFill";
const SHAPE_OUTLINE_KEY: &str = "ribbon.home.shapeOutline";

/// Shows a painter whose single click toggles and whose double click keeps it armed.
pub(super) fn painter_toggle(
    app: &mut SlideApp,
    ui: &mut Ui,
    (icon, arrangement): (Icon, Arrangement),
    label: &str,
    cmd: &str,
    armed: bool,
    tooltip: &str,
) {
    let output = ToggleButton::new(label.to_owned(), Bind::given(armed))
        .icon(icon.id())
        .arrangement(arrangement)
        .enabled(commands::resolve(ui.ctx(), cmd).enabled)
        .tooltip(TooltipSpec::new(tooltip.to_owned()))
        .show(ui);
    let params = match output.clicks {
        2 => json!({"sticky": true}),
        1 if armed => json!({"on": false}),
        1 => json!({}),
        _ => return,
    };
    let _ = app.run(cmd, params);
}

fn clipboard(app: &mut SlideApp, ui: &mut Ui) {
    let entries = [
        ("edit.paste", "Paste"),
        ("edit.pasteText", "Paste and Match Formatting"),
        ("app.pasteSpecial", "Paste Special…"),
        ("format.painterApply", "Paste Formatting"),
    ]
    .map(|(command, label)| Entry::new(command, Word::plain(tl!(label))).enabled(commands::resolve(ui.ctx(), command).enabled));
    let output = SplitButton::command("edit.paste", SplitMenu::Entries(&entries))
        .label(Word::plain(tl!("Paste")))
        .icon(Icon::Paste.id())
        .arrangement(Arrangement::Stacked)
        .show(ui);
    if let Some(command) = output.chosen {
        if matches!(command, "edit.paste" | "edit.pasteText") {
            // Through the fired-command pipeline, which reads the system clipboard.
            commands::fire(ui.ctx(), command, commands::FireSource::Menu);
        } else {
            let _ = app.run(command, json!({}));
        }
    }
    Stack::new().gap(Gap::None).show(ui, |ui, _| {
        Button::command("edit.cut").label(Word::plain(tl!("Cut"))).icon(Icon::Cut.id()).show(ui);
        Button::command("edit.copy").label(Word::plain(tl!("Copy"))).icon(Icon::Copy.id()).show(ui);
        let armed = app.session.painter.is_some();
        let tooltip = Env::of(ui).view().resolve(&Word::plain(tl!("Format Painter (double-click to keep it on)")).into());
        painter_toggle(app, ui, (Icon::FormatPainter, Arrangement::Inline), tl!("Format"), "format.painter", armed, tooltip.as_str());
    });
}

/// The height the New Slide menu's actions take under its layout gallery.
const NEW_SLIDE_ACTIONS_HEIGHT: f32 = 160.0;

fn slides(app: &mut SlideApp, ui: &mut Ui) {
    SplitButton::<()>::command(
        "slide.new",
        SplitMenu::Body(Box::new(|ui, cx| {
            layout_gallery(app, ui, cx, "slide.new", NEW_SLIDE_ACTIONS_HEIGHT);
            Divider::horizontal().show(ui);
            MenuItem::command("slide.duplicate").label(Word::plain(tl!("Duplicate Selected Slides"))).show(ui);
            if MenuItem::new(Word::plain(tl!("Slides from Outline…"))).show(ui).ran {
                app.open_dialog("outline", json!({}));
            }
            let desktop = app.host.files().can_pick();
            let reuse =
                [Entry::new(false, Word::plain(tl!("Reuse Slides…"))), Entry::new(true, Word::plain(tl!("Reuse Slides (Keep Source Formatting)…")))]
                    .map(|entry| {
                        if desktop {
                            entry
                        } else {
                            entry.disabled_reason(Word::plain(tl!("Choosing a presentation to reuse needs the desktop app")))
                        }
                    });
            if let Some(keep) = Menu::inline(Word::plain(tl!("Reuse Slides"))).pick(ui, &reuse).picked {
                let _ = app.run("app.reuseSlidesDialog", json!({"keepFormatting": keep}));
            }
        })),
    )
    .label(Word::plain(tl!("New Slide")))
    .icon(Icon::NewSlide.id())
    .arrangement(Arrangement::Stacked)
    .show(ui);
    Stack::new().gap(Gap::None).show(ui, |ui, _| {
        let layout = Button::new(Word::plain(tl!("Layout")))
            .icon(Icon::Layout.id())
            .trailing_icon(DisclosureGlyph::menu_button())
            .popup(PopupKind::Menu)
            .enabled(commands::resolve(ui.ctx(), "slide.layout").enabled)
            .show(ui);
        Menu::new(Word::plain(tl!("Layout")))
            .opened_by(&layout.response, Trigger::Click)
            .show(ui, |ui, cx| layout_gallery(app, ui, cx, "slide.layout", 0.0));
        Button::command("slide.reset").label(Word::plain(tl!("Reset"))).icon(Icon::ResetSlide.id()).show(ui);
        let section = Button::new(Word::plain(tl!("Section")))
            .icon(Icon::Section.id())
            .trailing_icon(DisclosureGlyph::menu_button())
            .popup(PopupKind::Menu)
            .enabled(commands::resolve(ui.ctx(), "section.add").enabled)
            .show(ui);
        Menu::new(Word::plain(tl!("Section"))).opened_by(&section.response, Trigger::Click).show(ui, |ui, _| {
            MenuItem::command("section.add").label(Word::plain(tl!("Add Section"))).show(ui);
            MenuItem::command("section.removeAll").label(Word::plain(tl!("Remove All Sections"))).show(ui);
        });
    });
}

/// The font family list of the ribbon, or of the sign tools where it fills their width.
fn font_family(app: &mut SlideApp, ui: &mut Ui, state: &Value, signs: bool) {
    let label = |key, german| if signs { german } else { tl!(key) };
    let family = state["font"].as_str().unwrap_or_default().to_owned();
    let theme = fonts::theme_font_rows(app);
    let groups = [HostFontGroup::new(None, &theme)];
    let actions = [Word::plain(label("Rescan Installed Fonts", "Installierte Schriftarten neu einlesen")).into()];
    let mut picker = FontPicker::new(Word::plain(label("Font", "Schriftart")), Bind::given(family), fonts::catalog())
        .kind(FontPickerKind::Plain)
        .name_click(NameClick::OpensList)
        .host(&groups)
        .actions(&actions)
        .enabled(commands::resolve(ui.ctx(), "format.font").enabled);
    if signs {
        picker = picker.sizing(Sizing::FillWidth);
    }
    let picked = picker.show(ui);
    if let Some(family) = picked.host_picked.as_ref().or(picked.picked.as_ref()).or_else(|| picked.edit.events.committed()) {
        let _ = app.run("format.font", json!({"family": family}));
    }
    // Actions have their own index: action 0 is Rescan even with two theme faces and many families.
    if picked.action == Some(0) {
        let _ = app.run("font.rescan", json!({}));
    }
}

fn font_styles(ui: &mut Ui, signs: bool) {
    let styles = [
        ("format.bold", "Bold", "Fett", Icon::Bold),
        ("format.italic", "Italic", "Kursiv", Icon::Italic),
        ("format.underline", "Underline", "Unterstrichen", Icon::Underline),
        ("format.strikethrough", "Strikethrough", "Durchgestrichen", Icon::Strikethrough),
        ("format.superscript", "Superscript", "Hochgestellt", Icon::Superscript),
        ("format.subscript", "Subscript", "Tiefgestellt", Icon::Subscript),
    ];
    // The sign tools have room for the first three.
    let shown = if signs { 3 } else { styles.len() };
    for (command, name, german, icon) in styles.into_iter().take(shown) {
        let name = if signs { german } else { tl!(name) };
        ToggleButton::command(CommandRef::new(command)).label(Word::plain(name)).icon(icon.id()).icon_only().show(ui);
    }
}

fn font(app: &mut SlideApp, ui: &mut Ui, state: &Value) {
    Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
        Row::new().gap(Gap::Tight).show(ui, |ui, _| {
            font_family(app, ui, state, false);
            let presets: Vec<_> =
                deckcraft_engine::cmd::format::SIZES.iter().map(|size| Entry::new(NumberPick::Number(*size), size.to_string())).collect();
            let size = NumberField::new(Word::plain(tl!("Font size")), Bind::given(state["size"].as_f64()))
                .presets(&presets)
                .preset_click(PresetClick::OpensList)
                .enabled(commands::resolve(ui.ctx(), "format.size").enabled)
                .show(ui);
            if let Some(Some(size)) = size.events.committed() {
                let _ = app.run("format.size", json!({"size": size}));
            }
            for (command, label, icon) in [
                ("format.grow", "Increase Font Size", Icon::FontGrow),
                ("format.shrink", "Decrease Font Size", Icon::FontShrink),
                ("format.clear", "Clear All Formatting", Icon::ClearFormatting),
            ] {
                IconButton::command(icon.id(), command).label(Word::plain(tl!(label))).show(ui);
            }
        });
        Row::new().gap(Gap::None).show(ui, |ui, _| {
            font_styles(ui, false);
            let spacing = IconButton::new(Icon::CharSpacing.id())
                .label(Word::plain(tl!("Character Spacing")))
                .popup(PopupKind::Menu)
                .popup_mark(PopupMark::Menu)
                .enabled(commands::resolve(ui.ctx(), "format.spacing").enabled)
                .show(ui);
            Menu::new(Word::plain(tl!("Character Spacing"))).opened_by(&spacing.response, Trigger::Click).show(ui, |ui, _| {
                for (label, pt) in [("Very Tight", -3.0), ("Tight", -1.5), ("Normal", 0.0), ("Loose", 3.0), ("Very Loose", 6.0)] {
                    MenuItem::command(CommandRef::with_params("format.spacing", json!({"pt": pt}))).label(Word::plain(tl!(label))).show(ui);
                }
            });
            let case = IconButton::new(Icon::ChangeCase.id())
                .label(Word::plain(tl!("Change Case")))
                .popup(PopupKind::Menu)
                .popup_mark(PopupMark::Menu)
                .enabled(commands::resolve(ui.ctx(), "format.case").enabled)
                .show(ui);
            Menu::new(Word::plain(tl!("Change Case"))).opened_by(&case.response, Trigger::Click).show(ui, |ui, _| {
                for (label, mode) in [
                    ("Sentence case.", "sentence"),
                    ("lowercase", "lower"),
                    ("UPPERCASE", "upper"),
                    ("Capitalize Each Word", "title"),
                    ("tOGGLE cASE", "toggle"),
                ] {
                    MenuItem::command(CommandRef::with_params("format.case", json!({"mode": mode}))).label(Word::plain(tl!(label))).show(ui);
                }
            });
            text_color(app, ui, TextColor::Highlight, false);
            text_color(app, ui, TextColor::Font, false);
            Button::command("format.fontDialog").label(Word::plain(tl!("Font…"))).show(ui);
        });
    });
}

#[derive(Clone, Copy)]
enum TextColor {
    Highlight,
    Font,
}

impl TextColor {
    fn apply(self, app: &mut SlideApp, pick: Option<deckcraft_model::ColorRef>) {
        let command = match self {
            Self::Highlight => "format.highlight",
            Self::Font => "format.color",
        };
        if let (Self::Font, Some(color)) = (self, &pick) {
            app.last_font_color = Some(color.clone());
        }
        let _ = app.run(command, json!({"color": pick.as_ref().map(cref_param)}));
    }
}

fn text_color(app: &mut SlideApp, ui: &mut Ui, target: TextColor, signs: bool) {
    // Font Color's button applies the colour last picked from its menu, and its bar shows that colour.
    let split = match target {
        TextColor::Highlight => ColorSplit {
            key: HIGHLIGHT_KEY,
            label: tl!("Text Highlight Color"),
            command: "format.highlight",
            params: json!({}),
            icon: Icon::Highlight,
            last: None,
            first: Color32::YELLOW,
            none: Some(tl!("No Color")),
        },
        TextColor::Font => ColorSplit {
            key: FONT_COLOR_KEY,
            label: if signs { tl!("Schriftfarbe") } else { tl!("Font Color") },
            command: "format.color",
            params: json!({}),
            icon: Icon::FontColor,
            last: app.last_font_color.clone(),
            first: Color32::from_rgb(0xC0, 0, 0),
            none: None,
        },
    };
    if let Some(pick) = split.show(app, ui) {
        target.apply(app, pick);
    }
}

/// A button that applies the colour its bar shows, with a menu of colours beside it.
struct ColorSplit {
    key: &'static str,
    label: &'static str,
    command: &'static str,
    /// The parameters of `command` without its `color`.
    params: Value,
    icon: Icon,
    /// The colour last picked, and the one in its place before that.
    last: Option<deckcraft_model::ColorRef>,
    first: Color32,
    /// The menu entry that takes the colour away.
    none: Option<&'static str>,
}

impl ColorSplit {
    /// The colour picked from the menu.
    fn show(self, app: &mut SlideApp, ui: &mut Ui) -> Option<Option<deckcraft_model::ColorRef>> {
        let scheme = app.slide_color_scheme();
        let color = self.last.as_ref().map_or(self.first, |c| crate::theme::to_color32(c.resolve(&scheme, None)));
        let mut params = self.params;
        params["color"] = self.last.as_ref().map_or_else(|| json!(format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())), cref_param);
        let mut picked = None;
        SplitButton::<()>::command(
            CommandRef::with_params(self.command, params),
            SplitMenu::Body(Box::new(|ui, cx| {
                if let Some(pick) = color_menu(app, ui, cx, self.key, self.none) {
                    picked = Some(pick);
                }
            })),
        )
        .label(Word::plain(self.label))
        .icon(IconSpec::from(self.icon.id()).with_mark(IconMark::bar(DataColor::new(color))))
        .icon_only()
        .show(ui);
        picked
    }
}

/// What the colour buttons of the sign tools paint.
pub(crate) enum SignPaint {
    /// Everything inside the frame of a sign text.
    Object(ShapeId),
    /// Cells of a recipe table; without a list the selected ones.
    Cells(ShapeId, Option<Vec<(usize, usize)>>),
}

/// The background colour of a sign text or of the tiles of a recipe.
fn sign_background(app: &mut SlideApp, ui: &mut Ui, paint: &SignPaint) {
    let (command, params) = match paint {
        SignPaint::Object(id) => ("shape.fill", json!({"id": id})),
        SignPaint::Cells(id, None) => ("table.cellFill", json!({"id": id})),
        SignPaint::Cells(id, Some(cells)) => ("table.cellFill", json!({"id": id, "cells": cells})),
    };
    let split = ColorSplit {
        key: "sign-tools.background",
        label: tl!("Hintergrundfarbe"),
        command,
        params: params.clone(),
        icon: Icon::Highlight,
        last: app.last_sign_background.clone(),
        first: Color32::YELLOW,
        none: Some(tl!("Keine Farbe")),
    };
    let answer = take_color_answer(app, split.key);
    let Some(pick) = answer.or(split.show(app, ui)) else { return };
    let mut params = params;
    match pick {
        Some(color) => {
            params["color"] = cref_param(&color);
            app.last_sign_background = Some(color);
        }
        None => params["none"] = json!(true),
    }
    let _ = app.run(command, params);
}

/// The colour of the frame of a sign text or of the lines of a recipe table: a button whose bar
/// shows it and that opens the colours.
pub(crate) fn sign_frame_color(app: &mut SlideApp, ui: &mut Ui, id: ShapeId) {
    const KEY: &str = "sign-tools.frame";
    let shape = app.session.active().and_then(|st| st.shape(id));
    let table = shape.and_then(|shape| if let ShapeKind::Table(table) = &shape.kind { Some(table) } else { None });
    let line = match table {
        Some(table) => table.rows.iter().flat_map(|row| &row.cells).flat_map(|cell| cell.borders.iter().flatten()).find_map(line_color),
        None => shape.and_then(|shape| shape.line.as_ref()).and_then(line_color),
    };
    let command = if table.is_some() { "signtable.lineColor" } else { "shape.line" };
    let color = line.unwrap_or_else(|| ColorRef::scheme(deckcraft_color::SchemeSlot::Tx1));
    let color = crate::theme::to_color32(color.resolve(&app.slide_color_scheme(), None));
    // Thick enough to cover the bar the icon has of its own.
    let opener = IconButton::new(IconSpec::from(Icon::ShapeOutline.id()).with_mark(IconMark::weighted_bar(DataColor::new(color), 3.5)))
        .label(Word::plain(tl!("Rahmenfarbe")))
        .popup(PopupKind::Menu)
        .show(ui);
    let mut popup = Popover::new(Word::plain(tl!("Rahmenfarbe")), Bind::kept().reset(false))
        .id_salt(KEY)
        .overlay(|overlay| overlay.opened_by(&opener.response, Trigger::Click))
        .show(ui, |ui, cx| color_menu(app, ui, cx, KEY, None));
    let picked = popup.settle(|_, pick| pick.take()).flatten();
    if let Some(Some(color)) = picked.or(take_color_answer(app, KEY)) {
        let _ = app.run(command, json!({"id": id, "color": cref_param(&color)}));
    }
}

/// The colour of a line that is drawn in one.
fn line_color(line: &Line) -> Option<ColorRef> {
    if let Some(Fill::Solid { color }) = &line.fill { Some(color.clone()) } else { None }
}

fn alignment(ui: &mut Ui, signs: bool) {
    for (command, label, german, icon) in [
        ("format.alignLeft", "Align Left", "Linksbündig", Icon::AlignLeft),
        ("format.alignCenter", "Center", "Zentriert", Icon::AlignCenter),
        ("format.alignRight", "Align Right", "Rechtsbündig", Icon::AlignRight),
        ("format.justify", "Justify", "Blocksatz", Icon::Justify),
    ] {
        let name = if signs { german } else { tl!(label) };
        ToggleButton::command(CommandRef::new(command)).label(Word::plain(name)).icon(icon.id()).icon_only().show(ui);
    }
}

fn paragraph(app: &mut SlideApp, ui: &mut Ui) {
    Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
        Row::new().gap(Gap::None).show(ui, |ui, _| {
            for (command, label, icon, tab) in
                [("format.bullets", "Bullets", Icon::Bullets, "bulleted"), ("format.numbering", "Numbering", Icon::Numbering, "numbered")]
            {
                SplitButton::<()>::command(
                    command,
                    SplitMenu::Body(Box::new(|ui, cx| {
                        MenuItem::command(CommandRef::with_params(command, json!({"on": false}))).label(Word::plain(tl!("None"))).show(ui);
                        if tab == "bulleted" {
                            let bullet = cx.env.resolve(&Word::plain(tl!("Bullet")).into());
                            for ch in ["•", "○", "■", "□", "◆", "➢", "✓", "–", "★"] {
                                MenuItem::command(CommandRef::with_params(command, json!({"on": true, "char": ch})))
                                    .label(format!("{ch}  {}", bullet.as_str()))
                                    .show(ui);
                            }
                        } else {
                            for (label, scheme) in [
                                ("1. 2. 3.", "arabicPeriod"),
                                ("1) 2) 3)", "arabicParenR"),
                                ("I. II. III.", "romanUcPeriod"),
                                ("i. ii. iii.", "romanLcPeriod"),
                                ("A. B. C.", "alphaUcPeriod"),
                                ("a) b) c)", "alphaLcParenR"),
                                ("a. b. c.", "alphaLcPeriod"),
                            ] {
                                MenuItem::command(CommandRef::with_params(command, json!({"on": true, "scheme": scheme}))).label(label).show(ui);
                            }
                        }
                        Divider::horizontal().show(ui);
                        if MenuItem::new(Word::plain(tl!("Bullets and Numbering…"))).show(ui).ran {
                            app.open_dialog("bullets", json!({"tab": tab}));
                        }
                    })),
                )
                .label(Word::plain(tl!(label)))
                .icon(icon.id())
                .icon_only()
                .show(ui);
            }
            IconButton::command(Icon::DecreaseIndent.id(), "format.outdent").label(Word::plain(tl!("Decrease List Level"))).show(ui);
            IconButton::command(Icon::IncreaseIndent.id(), "format.indent").label(Word::plain(tl!("Increase List Level"))).show(ui);
            let spacing = IconButton::new(Icon::LineSpacing.id())
                .label(Word::plain(tl!("Line Spacing")))
                .popup(PopupKind::Menu)
                .popup_mark(PopupMark::Menu)
                .enabled(commands::resolve(ui.ctx(), "format.lineSpacing").enabled)
                .show(ui);
            Menu::new(Word::plain(tl!("Line Spacing"))).opened_by(&spacing.response, Trigger::Click).show(ui, |ui, _| {
                for lines in [1.0, 1.5, 2.0, 2.5, 3.0] {
                    MenuItem::command(CommandRef::with_params("format.lineSpacing", json!({"lines": lines}))).label(format!("{lines:.1}")).show(ui);
                }
                MenuItem::command("format.paragraphDialog").label(Word::plain(tl!("Line Spacing Options…"))).show(ui);
                if MenuItem::new(Word::plain(tl!("Tabs…"))).show(ui).ran {
                    app.open_dialog("tabs", json!({}));
                }
            });
            let columns = IconButton::new(Icon::Columns.id())
                .label(Word::plain(tl!("Columns")))
                .popup(PopupKind::Menu)
                .popup_mark(PopupMark::Menu)
                .enabled(commands::resolve(ui.ctx(), "format.columns").enabled)
                .show(ui);
            Menu::new(Word::plain(tl!("Columns"))).opened_by(&columns.response, Trigger::Click).show(ui, |ui, _| {
                for (count, label) in [(1, "1 Column"), (2, "2 Columns"), (3, "3 Columns")] {
                    MenuItem::command(CommandRef::with_params("format.columns", json!({"count": count, "spacing": 18})))
                        .label(Word::plain(tl!(label)))
                        .show(ui);
                }
                MenuItem::command("format.columns").label(Word::plain(tl!("More Columns…"))).show(ui);
            });
        });
        Row::new().gap(Gap::None).show(ui, |ui, _| {
            alignment(ui, false);
            let direction = IconButton::new(Icon::TextDirection.id())
                .label(Word::plain(tl!("Text Direction")))
                .popup(PopupKind::Menu)
                .popup_mark(PopupMark::Menu)
                .enabled(commands::resolve(ui.ctx(), "format.direction").enabled)
                .show(ui);
            Menu::new(Word::plain(tl!("Text Direction"))).opened_by(&direction.response, Trigger::Click).show(ui, |ui, _| {
                for (label, dir) in
                    [("Horizontal", "horizontal"), ("Rotate all text 90°", "rotate90"), ("Rotate all text 270°", "rotate270"), ("Stacked", "stacked")]
                {
                    MenuItem::command(CommandRef::with_params("format.direction", json!({"dir": dir}))).label(Word::plain(tl!(label))).show(ui);
                }
            });
            let anchor = IconButton::new(Icon::AlignText.id())
                .label(Word::plain(tl!("Align Text")))
                .popup(PopupKind::Menu)
                .popup_mark(PopupMark::Menu)
                .enabled(commands::resolve(ui.ctx(), "format.anchor").enabled)
                .show(ui);
            Menu::new(Word::plain(tl!("Align Text"))).opened_by(&anchor.response, Trigger::Click).show(ui, |ui, _| {
                for (label, anchor) in [("Top", "top"), ("Middle", "middle"), ("Bottom", "bottom")] {
                    MenuItem::command(CommandRef::with_params("format.anchor", json!({"anchor": anchor}))).label(Word::plain(tl!(label))).show(ui);
                }
            });
            let diagram = IconButton::new(Icon::SmartArt.id())
                .label(Word::plain(tl!("Convert to Diagram")))
                .popup(PopupKind::Menu)
                .popup_mark(PopupMark::Menu)
                .enabled(commands::resolve(ui.ctx(), "smartArt.fromText").enabled)
                .show(ui);
            Menu::new(Word::plain(tl!("Convert to Diagram"))).opened_by(&diagram.response, Trigger::Click).show(ui, |ui, cx| {
                let pick = LayoutPick { cmd: "smartArt.fromText", extra: json!({}), current: "", style: "", colors: "", nodes: None };
                smartart_gallery(app, ui, cx, pick);
            });
            Button::command("format.paragraphDialog").label(Word::plain(tl!("Paragraph…"))).show(ui);
        });
    });
}

fn drawing(app: &mut SlideApp, ui: &mut Ui) {
    let shapes = Button::new(Word::plain(tl!("Shapes")))
        .icon(Icon::Shapes.id())
        .arrangement(Arrangement::Stacked)
        .trailing_icon(DisclosureGlyph::menu_button())
        .popup(PopupKind::Menu)
        .enabled(commands::resolve(ui.ctx(), "shape.insert").enabled)
        .show(ui);
    Menu::new(Word::plain(tl!("Shapes"))).opened_by(&shapes.response, Trigger::Click).show(ui, |ui, cx| {
        if let Some(preset) = shapes_gallery(ui, cx) {
            let _ = app.run("tool.set", json!({"kind": "shape", "preset": preset}));
        }
    });
    Button::command("insert.textBox").label(Word::plain(tl!("Text Box"))).icon(Icon::TextBox.id()).arrangement(Arrangement::Stacked).show(ui);
    let arrange = Button::new(Word::plain(tl!("Arrange")))
        .icon(Icon::Arrange.id())
        .arrangement(Arrangement::Stacked)
        .trailing_icon(DisclosureGlyph::menu_button())
        .popup(PopupKind::Menu)
        .enabled(commands::resolve(ui.ctx(), "shape.fill").enabled)
        .show(ui);
    Menu::new(Word::plain(tl!("Arrange"))).opened_by(&arrange.response, Trigger::Click).show(ui, |ui, cx| arrange_menu(app, ui, cx));
    let styles = Button::new(Word::plain(tl!("Quick Styles")))
        .icon(Icon::QuickStyles.id())
        .arrangement(Arrangement::Stacked)
        .trailing_icon(DisclosureGlyph::menu_button())
        .popup(PopupKind::Menu)
        .enabled(commands::resolve(ui.ctx(), "shape.fill").enabled)
        .show(ui);
    Menu::new(Word::plain(tl!("Quick Styles"))).opened_by(&styles.response, Trigger::Click).show(ui, |ui, cx| quick_styles(app, ui, cx));
    Stack::new().gap(Gap::None).show(ui, |ui, _| {
        let last = app.last_fill.clone();
        SplitButton::<()>::command(
            CommandRef::with_params("shape.fill", json!({"color": last})),
            SplitMenu::Body(Box::new(|ui, cx| {
                if let Some(pick) = color_menu(app, ui, cx, SHAPE_FILL_KEY, Some(tl!("No Fill"))) {
                    apply_fill(app, pick);
                }
            })),
        )
        .label(Word::plain(tl!("Shape Fill")))
        .arrow_label(crate::i18n::fmt(tl!("{name} options"), &[("name", tl!("Shape Fill"))]))
        .icon(Icon::ShapeFill.id())
        .show(ui);
        let last = app.last_outline.clone();
        SplitButton::<()>::command(
            CommandRef::with_params("shape.line", json!({"color": last})),
            SplitMenu::Body(Box::new(|ui, cx| outline_menu(app, ui, cx, SHAPE_OUTLINE_KEY))),
        )
        .label(Word::plain(tl!("Shape Outline")))
        .arrow_label(crate::i18n::fmt(tl!("{name} options"), &[("name", tl!("Shape Outline"))]))
        .icon(Icon::ShapeOutline.id())
        .show(ui);
        let effects = Button::new(Word::plain(tl!("Shape Effects")))
            .icon(Icon::ShapeEffects.id())
            .trailing_icon(DisclosureGlyph::menu_button())
            .popup(PopupKind::Menu)
            .enabled(commands::resolve(ui.ctx(), "shape.fill").enabled)
            .show(ui);
        Menu::new(Word::plain(tl!("Shape Effects"))).opened_by(&effects.response, Trigger::Click).show(ui, |ui, cx| effects_menu(app, ui, cx));
    });
}

fn take_text_colors(app: &mut SlideApp) {
    // Answers are taken outside group bodies because those bodies also run for measurement.
    for (key, target) in [(HIGHLIGHT_KEY, TextColor::Highlight), (FONT_COLOR_KEY, TextColor::Font)] {
        if let Some(pick) = take_color_answer(app, key) {
            target.apply(app, pick);
        }
    }
}

/// The text functions as they stand in the sign tools, `width` points wide, with `beside_colors`
/// in the row of the colours.
pub(crate) fn sign_text_tools(app: &mut SlideApp, ui: &mut Ui, width: f32, paint: &SignPaint, mut beside_colors: impl FnMut(&mut SlideApp, &mut Ui)) {
    take_text_colors(app);
    let state = fmt_state(app);
    ui.allocate_ui(egui::vec2(width, ui.spacing().interact_size.y), |ui| font_family(app, ui, &state, true));
    // The colour buttons take the ribbon's flat face, so they match the toggles beside them.
    let ribbon_face = |overrides: &mut Overrides| {
        overrides.values.set(ControlPlace::Ribbon);
    };
    with_env(ui, ribbon_face, |ui| {
        Row::new().gap(Gap::None).show(ui, |ui, _| {
            font_styles(ui, true);
            alignment(ui, true);
        });
        Row::new().gap(Gap::None).show(ui, |ui, _| {
            sign_background(app, ui, paint);
            text_color(app, ui, TextColor::Font, true);
            beside_colors(app, ui);
        });
    });
}

/// Opens the Home tab's groups in document-editing order.
pub(crate) fn home(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    take_text_colors(app);
    let state = fmt_state(app);
    row.group(RibbonGroup::new("home.clipboard", Word::plain(tl!("Clipboard")), Icon::Paste.id().into()), |ui| clipboard(app, ui));
    row.group(RibbonGroup::new("home.slides", Word::plain(tl!("Slides")), Icon::NewSlide.id().into()), |ui| slides(app, ui));
    row.group(RibbonGroup::new("home.font", Word::plain(tl!("Font")), Icon::Fonts.id().into()), |ui| font(app, ui, &state));
    row.group(RibbonGroup::new("home.paragraph", Word::plain(tl!("Paragraph")), Icon::AlignLeft.id().into()), |ui| paragraph(app, ui));
    row.group(RibbonGroup::new("home.picture", Word::plain(tl!("Picture")), Icon::Picture.id().into()), |ui| {
        Button::command("app.insertPictureDialog")
            .label(Word::plain(tl!("Picture")))
            .icon(Icon::Picture.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
    if let Some(pick) = take_color_answer(app, SHAPE_FILL_KEY) {
        apply_fill(app, pick);
    }
    galleries::apply_line_answer(app, SHAPE_OUTLINE_KEY);
    row.group(RibbonGroup::new("home.drawing", Word::plain(tl!("Drawing")), Icon::Shapes.id().into()), |ui| drawing(app, ui));
    row.group(RibbonGroup::new("home.editing", Word::plain(tl!("Editing")), Icon::Search.id().into()), |ui| {
        Stack::new().gap(Gap::None).show(ui, |ui, _| {
            Button::command("app.find").label(Word::plain(tl!("Find"))).icon(Icon::Search.id()).show(ui);
            Button::command("app.replace").label(Word::plain(tl!("Replace"))).icon(Icon::Spelling.id()).show(ui);
            if Button::new(Word::plain(tl!("Replace Fonts…")))
                .icon(Icon::Fonts.id())
                .enabled(commands::resolve(ui.ctx(), "font.replace").enabled)
                .show(ui)
                .clicked()
            {
                app.open_dialog("replaceFonts", json!({}));
            }
        });
        Button::command(CommandRef::with_params("view.pane", json!({"pane": "selection"})))
            .label(crate::i18n::t_flat("Selection Pane"))
            .icon(Icon::SelectionPane.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
    row.group(RibbonGroup::new("home.designer", Word::plain(tl!("Design Ideas")), Icon::DesignIdeas.id().into()), |ui| {
        Button::command(CommandRef::with_params("view.pane", json!({"pane": "designer"})))
            .label(Word::plain(tl!("Design Ideas")))
            .icon(Icon::DesignIdeas.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
}
