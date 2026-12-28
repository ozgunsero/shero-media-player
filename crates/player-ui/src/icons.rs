//! Oynatıcı simgeleri. Yazı tipine bağlı olmamaları için `egui::Painter` ile çizilir;
//! renkleri tema tokenlarından gelir.

use eframe::egui::{self, Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Vec2};

use crate::theme::ThemeTokens;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Stop,
    Prev,
    Next,
    VolumeOn,
    VolumeOff,
    Screenshot,
    Fullscreen,
    ExitFullscreen,
    Playlist,
}

/// Tooltip'li simge düğmesi. `enabled` false ise tıklanamaz ve soluk çizilir.
pub fn icon_button(ui: &mut egui::Ui, icon: Icon, tooltip: &str, enabled: bool, tokens: &ThemeTokens) -> Response {
    let color = if enabled { tokens.text_primary } else { tokens.text_secondary.gamma_multiply(0.45) };
    draw_button(ui, icon, tooltip, enabled, color, tokens)
}

/// Aç/kapat düğmesi: açıkken vurgu rengiyle çizilir.
pub fn toggle_button(ui: &mut egui::Ui, icon: Icon, tooltip: &str, on: bool, tokens: &ThemeTokens) -> Response {
    draw_button(ui, icon, tooltip, true, if on { tokens.accent } else { tokens.text_primary }, tokens)
}

fn draw_button(ui: &mut egui::Ui, icon: Icon, tooltip: &str, enabled: bool, color: Color32, tokens: &ThemeTokens) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(32.0, 26.0), sense);
    let response = response.on_hover_text(tooltip);
    if ui.is_rect_visible(rect) {
        if enabled && response.hovered() {
            ui.painter().rect_filled(rect, 5.0, tokens.surface_hover);
        }
        paint(ui.painter(), rect.shrink(7.0), icon, color);
    }
    response
}

/// Simgeyi verilen dikdörtgen içine çizer.
pub fn paint(p: &egui::Painter, r: Rect, icon: Icon, c: Color32) {
    let stroke = Stroke::new(1.6, c);
    let cy = r.center().y;
    let (w, h) = (r.width(), r.height());
    match icon {
        Icon::Play => {
            p.add(Shape::convex_polygon(
                vec![r.left_top(), Pos2::new(r.right(), cy), r.left_bottom()],
                c,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            let bar = w * 0.32;
            p.rect_filled(Rect::from_min_max(r.left_top(), Pos2::new(r.left() + bar, r.bottom())), 1.0, c);
            p.rect_filled(Rect::from_min_max(Pos2::new(r.right() - bar, r.top()), r.right_bottom()), 1.0, c);
        }
        Icon::Stop => {
            p.rect_filled(r, 1.0, c);
        }
        Icon::Prev | Icon::Next => {
            // Üçgen + kenar çubuğu. Next: sağa bakar, çubuk sağda. Prev: aynası.
            let bar = w * 0.14;
            let (bar_rect, tip, base) = if icon == Icon::Next {
                (
                    Rect::from_min_max(Pos2::new(r.right() - bar, r.top()), r.right_bottom()),
                    [r.left_top(), r.left_bottom()],
                    Pos2::new(r.right() - bar * 2.2, cy),
                )
            } else {
                (
                    Rect::from_min_max(r.left_top(), Pos2::new(r.left() + bar, r.bottom())),
                    [r.right_top(), r.right_bottom()],
                    Pos2::new(r.left() + bar * 2.2, cy),
                )
            };
            p.rect_filled(bar_rect, 0.5, c);
            p.add(Shape::convex_polygon(vec![tip[0], tip[1], base], c, Stroke::NONE));
        }
        Icon::VolumeOn | Icon::VolumeOff => {
            let body = [
                Pos2::new(r.left(), cy - h * 0.2),
                Pos2::new(r.left() + w * 0.3, cy - h * 0.2),
                Pos2::new(r.left() + w * 0.6, r.top()),
                Pos2::new(r.left() + w * 0.6, r.bottom()),
                Pos2::new(r.left() + w * 0.3, cy + h * 0.2),
                Pos2::new(r.left(), cy + h * 0.2),
            ];
            p.add(Shape::convex_polygon(body.to_vec(), c, Stroke::NONE));
            if icon == Icon::VolumeOn {
                let center = Pos2::new(r.left() + w * 0.6, cy);
                for (radius, span) in [(h * 0.35, 0.9_f32), (h * 0.6, 0.9_f32)] {
                    p.add(arc(center, radius, -span, span, stroke));
                }
            } else {
                let x0 = r.left() + w * 0.72;
                p.line_segment([Pos2::new(x0, cy - h * 0.25), Pos2::new(r.right(), cy + h * 0.25)], stroke);
                p.line_segment([Pos2::new(x0, cy + h * 0.25), Pos2::new(r.right(), cy - h * 0.25)], stroke);
            }
        }
        Icon::Screenshot => {
            let body = Rect::from_min_max(Pos2::new(r.left(), r.top() + h * 0.22), r.right_bottom());
            p.rect_stroke(body, 2.0, stroke, egui::StrokeKind::Inside);
            p.rect_filled(
                Rect::from_min_max(Pos2::new(r.left() + w * 0.25, r.top()), Pos2::new(r.left() + w * 0.6, r.top() + h * 0.25)),
                1.0,
                c,
            );
            p.circle_stroke(body.center(), h * 0.22, stroke);
        }
        Icon::Playlist => {
            for y in [r.top() + 1.0, cy, r.bottom() - 1.0] {
                p.circle_filled(Pos2::new(r.left() + 1.5, y), 1.5, c);
                p.line_segment([Pos2::new(r.left() + w * 0.3, y), Pos2::new(r.right(), y)], stroke);
            }
        }
        Icon::Fullscreen | Icon::ExitFullscreen => {
            let (l, rt, rr, b) = (r.left(), r.top(), r.right(), r.bottom());
            let s = w * 0.36;
            let corners: [(Pos2, Pos2, Pos2); 4] = if icon == Icon::Fullscreen {
                [
                    (Pos2::new(l, rt + s), Pos2::new(l, rt), Pos2::new(l + s, rt)),
                    (Pos2::new(rr - s, rt), Pos2::new(rr, rt), Pos2::new(rr, rt + s)),
                    (Pos2::new(rr, b - s), Pos2::new(rr, b), Pos2::new(rr - s, b)),
                    (Pos2::new(l + s, b), Pos2::new(l, b), Pos2::new(l, b - s)),
                ]
            } else {
                [
                    (Pos2::new(l + s, rt), Pos2::new(l + s, rt + s), Pos2::new(l, rt + s)),
                    (Pos2::new(rr, rt + s), Pos2::new(rr - s, rt + s), Pos2::new(rr - s, rt)),
                    (Pos2::new(rr - s, b), Pos2::new(rr - s, b - s), Pos2::new(rr, b - s)),
                    (Pos2::new(l, b - s), Pos2::new(l + s, b - s), Pos2::new(l + s, b)),
                ]
            };
            for (a, corner, b2) in corners {
                p.add(Shape::line(vec![a, corner, b2], stroke));
            }
        }
    }
}

/// Merkezli bir yay (açılar radyan, 0 = sağ).
fn arc(center: Pos2, radius: f32, from: f32, to: f32, stroke: Stroke) -> Shape {
    let steps = 12;
    let points = (0..=steps)
        .map(|i| {
            let t = from + (to - from) * (i as f32 / steps as f32);
            center + Vec2::new(t.cos(), t.sin()) * radius
        })
        .collect();
    Shape::line(points, stroke)
}
