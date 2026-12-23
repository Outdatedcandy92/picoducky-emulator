//! Small macOS-style controls built on egui primitives.

use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Response, RichText, Sense, Shadow,
    Stroke, Ui, Vec2, pos2, vec2,
};

use crate::theme::{Pal, semibold};

/// iOS/macOS style on/off switch.
pub fn switch(ui: &mut Ui, on: &mut bool, p: &Pal) -> Response {
    let size = vec2(42.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.15);
    let off_col = if p.dark {
        Color32::from_rgb(0x48, 0x48, 0x4C)
    } else {
        Color32::from_rgb(0xD7, 0xD7, 0xDC)
    };
    let bg = lerp_color(off_col, p.green, t);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), bg);
    let knob_x = egui::lerp((rect.left() + 12.0)..=(rect.right() - 12.0), t);
    let c = pos2(knob_x, rect.center().y);
    painter.circle_filled(c + vec2(0.0, 1.0), 10.0, Color32::from_black_alpha(40));
    painter.circle_filled(c, 10.0, Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

/// Segmented control (like NSSegmentedControl). Returns true when changed.
pub fn segmented(ui: &mut Ui, selected: &mut usize, labels: &[&str], p: &Pal) -> bool {
    let font = FontId::proportional(12.5);
    let h = 28.0;
    let pad = 2.0;
    let widths: Vec<f32> = labels
        .iter()
        .map(|l| {
            ui.fonts_mut(|f| {
                f.layout_no_wrap((*l).to_string(), font.clone(), p.text)
                    .size()
                    .x
            }) + 22.0
        })
        .collect();
    let avail = ui.available_width();
    let natural: f32 = widths.iter().sum::<f32>() + pad * 2.0;
    let total_w = natural.max(avail);
    let scale = (total_w - pad * 2.0) / (natural - pad * 2.0);
    let (rect, _) = ui.allocate_exact_size(vec2(total_w, h), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(8), p.control);
    let mut x = rect.left() + pad;
    let mut changed = false;
    for (i, (label, w)) in labels.iter().zip(widths.iter()).enumerate() {
        let w = w * scale;
        let r = egui::Rect::from_min_size(pos2(x, rect.top() + pad), vec2(w, h - pad * 2.0));
        let resp = ui.interact(r, ui.scope_id().with(("seg", i)), Sense::click());
        if resp.clicked() && *selected != i {
            *selected = i;
            changed = true;
        }
        let sel = *selected == i;
        if sel {
            let fill = if p.dark {
                Color32::from_rgb(0x63, 0x63, 0x66)
            } else {
                Color32::WHITE
            };
            painter.rect_filled(
                r.translate(vec2(0.0, 0.5)),
                CornerRadius::same(6),
                Color32::from_black_alpha(25),
            );
            painter.rect_filled(r, CornerRadius::same(6), fill);
        } else if resp.hovered() {
            painter.rect_filled(r, CornerRadius::same(6), p.control_hover);
        }
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            *label,
            if sel { semibold(12.5) } else { font.clone() },
            if sel { p.text } else { p.text2 },
        );
        x += w;
    }
    changed
}

/// White rounded card with a hairline border and soft shadow.
pub fn card(p: &Pal) -> Frame {
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.card_border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
        .shadow(Shadow {
            offset: [0, 1],
            blur: 6,
            spread: 0,
            color: Color32::from_black_alpha(if p.dark { 60 } else { 12 }),
        })
}

/// Coloured dot + text, e.g. "● Connected".
pub fn status_dot(ui: &mut Ui, color: Color32, text: impl Into<String>, p: &Pal) -> Response {
    let text = text.into();
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text, FontId::proportional(12.5), p.text));
    let size = vec2(galley.size().x + 26.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), p.control);
    let c = pos2(rect.left() + 12.0, rect.center().y);
    painter.circle_filled(c, 7.0, color.gamma_multiply(0.25));
    painter.circle_filled(c, 4.0, color);
    painter.galley(
        pos2(rect.left() + 21.0, rect.center().y - galley.size().y / 2.0),
        galley,
        p.text,
    );
    resp
}

/// Small capsule label (e.g. "PWM 42%").
pub fn chip(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) -> Response {
    let galley =
        ui.fonts_mut(|f| f.layout_no_wrap(text.to_string(), FontId::proportional(11.0), fg));
    let size = galley.size() + vec2(12.0, 5.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
    ui.painter().galley(rect.min + vec2(6.0, 2.5), galley, fg);
    resp
}

/// Push button. `primary` = filled accent.
pub fn button(ui: &mut Ui, text: &str, primary: bool, p: &Pal) -> Response {
    let (fill, fg) = if primary {
        (p.accent, Color32::WHITE)
    } else {
        (p.control, p.text)
    };
    let b = egui::Button::new(RichText::new(text).color(fg).font(if primary {
        semibold(13.0)
    } else {
        FontId::proportional(13.0)
    }))
    .fill(fill)
    .corner_radius(CornerRadius::same(7))
    .min_size(Vec2::new(0.0, 28.0));
    ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Section caption in small caps style.
pub fn caption(ui: &mut Ui, text: &str, p: &Pal) {
    ui.label(
        RichText::new(text.to_uppercase())
            .font(semibold(10.5))
            .color(p.text3),
    );
}

/// Key/value row.
pub fn kv(ui: &mut Ui, k: &str, v: impl Into<RichText>, p: &Pal) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [110.0, 18.0],
            egui::Label::new(RichText::new(k).color(p.text2)).halign(egui::Align::LEFT),
        );
        ui.label(v.into());
    });
}

/// Vector icons for toolbar buttons (the UI font has no symbol glyphs).
#[derive(Clone, Copy)]
pub enum Icon {
    Play,
    Pause,
    Reset,
    Download,
    Chip,
}

fn paint_icon(painter: &egui::Painter, icon: Icon, c: egui::Pos2, col: Color32) {
    let st = Stroke::new(1.6, col);
    match icon {
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    c + vec2(-3.5, -5.0),
                    c + vec2(5.0, 0.0),
                    c + vec2(-3.5, 5.0),
                ],
                col,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            for dx in [-3.0, 3.0] {
                painter.rect_filled(
                    egui::Rect::from_center_size(c + vec2(dx, 0.0), vec2(2.6, 10.0)),
                    1,
                    col,
                );
            }
        }
        Icon::Reset => {
            let r = 5.0;
            let pts: Vec<egui::Pos2> = (0..=20)
                .map(|i| {
                    let a = -0.6 + i as f32 / 20.0 * 5.0;
                    c + vec2(a.cos(), a.sin()) * r
                })
                .collect();
            let tip = *pts.last().unwrap();
            painter.add(egui::Shape::line(pts, st));
            painter.add(egui::Shape::convex_polygon(
                vec![
                    tip + vec2(-3.2, -1.6),
                    tip + vec2(1.4, -3.0),
                    tip + vec2(0.4, 1.6),
                ],
                col,
                Stroke::NONE,
            ));
        }
        Icon::Download => {
            painter.line_segment([c + vec2(0.0, -6.0), c + vec2(0.0, 2.5)], st);
            painter.add(egui::Shape::line(
                vec![
                    c + vec2(-3.5, -1.0),
                    c + vec2(0.0, 2.8),
                    c + vec2(3.5, -1.0),
                ],
                st,
            ));
            painter.line_segment([c + vec2(-5.0, 5.5), c + vec2(5.0, 5.5)], st);
        }
        Icon::Chip => {
            painter.rect_stroke(
                egui::Rect::from_center_size(c, vec2(8.0, 8.0)),
                1,
                st,
                egui::StrokeKind::Middle,
            );
            for k in [-2.0, 2.0] {
                for (a, b) in [
                    (vec2(k, -4.0), vec2(k, -6.0)),
                    (vec2(k, 4.0), vec2(k, 6.0)),
                    (vec2(-4.0, k), vec2(-6.0, k)),
                    (vec2(4.0, k), vec2(6.0, k)),
                ] {
                    painter.line_segment([c + a, c + b], Stroke::new(1.2, col));
                }
            }
        }
    }
}

/// Toolbar-style button with a vector icon.
pub fn icon_button(ui: &mut Ui, icon: Icon, text: &str, primary: bool, p: &Pal) -> Response {
    let font = if primary {
        semibold(13.0)
    } else {
        FontId::proportional(13.0)
    };
    let fg = if primary { Color32::WHITE } else { p.text };
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.to_string(), font, fg));
    let size = vec2(galley.size().x + 44.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = match (primary, resp.is_pointer_button_down_on(), resp.hovered()) {
        (true, true, _) => p.accent.gamma_multiply(0.85),
        (true, _, true) => lerp_color(p.accent, Color32::WHITE, 0.12),
        (true, _, _) => p.accent,
        (false, true, _) => p.control_hover.gamma_multiply(0.9),
        (false, _, true) => p.control_hover,
        _ => p.control,
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(8), fill);
    paint_icon(painter, icon, pos2(rect.left() + 18.0, rect.center().y), fg);
    painter.galley(
        pos2(rect.left() + 31.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
