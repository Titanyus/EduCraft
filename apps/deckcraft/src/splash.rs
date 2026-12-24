//! The start screen: the wordmark and the version, over the window for a moment after it opens.
//! It holds nothing up. The app draws and works under it, and a click or a key takes it away.

use std::time::Duration;

use egui::{Align2, Color32, CornerRadius, FontId, Id, LayerId, Order, Rect, Sense, TextureHandle, pos2, vec2};

const WORDMARK: &[u8] = include_bytes!("../../../assets/app-icon/educraft-wordmark.png");
/// How long it stays, and how much of that it takes to fade, in seconds.
const SHOWN: f64 = 2.2;
const FADE: f64 = 0.35;
/// The lettering is black, so the card is light in every theme.
const CARD: Color32 = Color32::WHITE;
const TEXT: Color32 = Color32::from_gray(70);
const EDGE: Color32 = Color32::from_gray(200);

pub struct Splash {
    state: State,
}

enum State {
    /// Waits for the first frame, so a slow start doesn't use up the time.
    Waiting,
    Shown {
        since: f64,
        logo: TextureHandle,
    },
    Done,
}

/// How opaque the start screen is `age` seconds after it came up; `None` once it is over.
fn opacity(age: f64) -> Option<f32> {
    (age < SHOWN).then(|| ((SHOWN - age) / FADE).clamp(0.0, 1.0) as f32)
}

fn dismisses(event: &egui::Event) -> bool {
    matches!(event, egui::Event::PointerButton { pressed: true, .. } | egui::Event::Key { pressed: true, .. })
}

impl Splash {
    pub fn new(show: bool) -> Self {
        Self { state: if show { State::Waiting } else { State::Done } }
    }

    /// Draws the start screen over the window's content.
    pub fn show(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if matches!(self.state, State::Waiting) {
            self.state = match image::load_from_memory(WORDMARK) {
                Ok(logo) => {
                    let logo = logo.to_rgba8();
                    let size = [logo.width() as usize, logo.height() as usize];
                    let logo = egui::ColorImage::from_rgba_unmultiplied(size, logo.as_raw());
                    let options = egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
                    State::Shown { since: now, logo: ctx.load_texture("educraft.wordmark", logo, options) }
                }
                Err(e) => {
                    log::warn!("start screen: {e}");
                    State::Done
                }
            };
        }
        let State::Shown { since, logo } = &self.state else { return };
        let Some(opacity) = opacity(now - since).filter(|_| !ctx.input(|i| i.events.iter().any(dismisses))) else {
            self.state = State::Done;
            ctx.request_repaint();
            return;
        };

        let screen = ctx.content_rect();
        let width = (screen.width() * 0.5).clamp(240.0, 560.0);
        let picture = vec2(width, width * logo.size_vec2().y / logo.size_vec2().x);
        let margin = width * 0.1;
        let line = (width * 0.036).max(14.0);
        let card = Rect::from_center_size(screen.center(), vec2(width + 2.0 * margin, picture.y + 2.0 * margin + 2.0 * line));
        let layer = LayerId::new(Order::Tooltip, Id::unique("educraft.splash"));
        let mut painter = ctx.layer_painter(layer);
        painter.set_opacity(opacity);
        painter.rect(card, CornerRadius::same(12), CARD, egui::Stroke::new(1.0, EDGE), egui::StrokeKind::Outside);
        painter.image(
            logo.id(),
            Rect::from_min_size(card.min + vec2(margin, margin), picture),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let version = format!("Version {}", deckcraft_ui_egui::flavor::version());
        let baseline = pos2(card.right() - margin, card.bottom() - margin * 0.6);
        painter.text(baseline, Align2::RIGHT_BOTTOM, &version, FontId::proportional(line), TEXT);

        // Names the drawing for a screen reader; hovering senses nothing, so clicks reach the app.
        let ui = egui::Ui::new(ctx.clone(), layer.id, egui::UiBuilder::new().layer_id(layer).max_rect(card));
        ui.interact(card, layer.id.with("label"), Sense::empty())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, format!("EduCraft, {version}")));

        ctx.request_repaint_after(Duration::from_secs_f64((SHOWN - FADE - (now - since)).max(0.0)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ctx: &egui::Context, splash: &mut Splash, time: f64, events: Vec<egui::Event>) {
        let input = egui::RawInput { time: Some(time), events, ..Default::default() };
        ctx.run_ui(input, |ui| splash.show(ui.ctx())).textures_delta.clear();
    }

    /// It leaves by itself, counted from the first frame however late that comes, and on a key.
    #[test]
    fn it_leaves_after_its_time_or_on_a_key() {
        let ctx = egui::Context::default();
        let mut splash = Splash::new(true);
        frame(&ctx, &mut splash, 50.0, vec![]);
        assert!(matches!(splash.state, State::Shown { .. }));
        frame(&ctx, &mut splash, 50.0 + SHOWN + 0.1, vec![]);
        assert!(matches!(splash.state, State::Done));

        let mut splash = Splash::new(true);
        frame(&ctx, &mut splash, 60.0, vec![]);
        let key = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
        frame(&ctx, &mut splash, 60.1, vec![key]);
        assert!(matches!(splash.state, State::Done));
    }
}
