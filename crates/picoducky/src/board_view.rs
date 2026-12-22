//! Top-down render of the PicoDucky V2.2 PCB (38.7 x 15 mm) with live LEDs and
//! clickable buttons. Geometry is in millimetres, origin at the top-left of
//! the USB-A tongue.

use egui::epaint::{CubicBezierShape, Mesh, PathShape, PathStroke, Vertex, WHITE_UV};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};

use crate::theme::{Pal, semibold};

const BOARD_W: f32 = 38.7;
const BOARD_H: f32 = 15.0;
const BODY_X: f32 = 8.7;
const TONGUE_Y0: f32 = 1.5;
const TONGUE_Y1: f32 = 13.5;
const CHIP: (f32, f32) = (BODY_X + 15.4, 7.5);
const LED1_POS: (f32, f32) = (BODY_X + 27.7, 4.7);
const LED0_POS: (f32, f32) = (BODY_X + 27.7, 10.05);
const HOLE: (f32, f32) = (BODY_X + 27.7, 7.5);
const BOOT_BTN: (f32, f32) = (BODY_X + 26.8, 1.95);
const USER_BTN: (f32, f32) = (BODY_X + 26.8, 13.1);
const GLOW_R: f32 = 6.2;

const PASSIVES: [(f32, f32, f32); 30] = [
    (2.8, 1.65, 0.0),
    (6.9, 7.0, 0.0),
    (6.9, 8.35, 0.0),
    (2.6, 10.0, 0.0),
    (5.2, 12.1, 90.0),
    (20.9, 1.45, 0.0),
    (24.4, 4.6, 0.0),
    (24.4, 10.35, 0.0),
    (21.2, 14.05, 0.0),
    (14.4, 1.4, 45.0),
    (16.7, 1.25, 45.0),
    (11.8, 4.1, 45.0),
    (12.8, 2.0, 45.0),
    (13.35, 2.65, 45.0),
    (17.3, 1.9, 45.0),
    (18.05, 2.65, 45.0),
    (18.8, 3.4, 45.0),
    (19.5, 4.1, 45.0),
    (20.15, 4.8, 45.0),
    (20.75, 5.55, 45.0),
    (21.4, 6.25, 45.0),
    (10.5, 9.3, 45.0),
    (12.2, 10.9, 45.0),
    (13.8, 12.5, 45.0),
    (17.0, 13.2, 45.0),
    (18.1, 12.2, 45.0),
    (18.8, 11.5, 45.0),
    (19.6, 10.8, 45.0),
    (21.2, 9.3, 45.0),
    (22.5, 12.4, -45.0),
];

const MASK: Color32 = Color32::from_rgb(0x2F, 0x6B, 0x52);
const MASK_EDGE: Color32 = Color32::from_rgb(0x22, 0x52, 0x3E);
const GOLD: Color32 = Color32::from_rgb(0xD4, 0xB8, 0x78);
const GOLD_DARK: Color32 = Color32::from_rgb(0xA8, 0x8E, 0x55);
const SILK: Color32 = Color32::from_rgb(0xE6, 0xE2, 0xD3);
const CHIP_C: Color32 = Color32::from_rgb(0x1C, 0x1C, 0x1E);
const PAD: Color32 = Color32::from_rgb(0xC3, 0xC5, 0xC9);

/// What the user did to the board this frame.
#[derive(Default)]
pub struct BoardInput {
    pub user: Option<bool>,
    pub boot: Option<bool>,
}

#[derive(Default)]
pub struct BoardView {
    user_mouse: bool,
    user_latched: bool,
    boot_mouse: bool,
    boot_latched: bool,
    space: bool,
    last_user: bool,
    last_boot: bool,
}

struct Xf {
    ox: f32,
    oy: f32,
    s: f32,
}

impl Xf {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.ox + x * self.s, self.oy + y * self.s)
    }
    fn len(&self, mm: f32) -> f32 {
        mm * self.s
    }
    fn rot_rect(&self, cx: f32, cy: f32, w: f32, h: f32, deg: f32) -> Vec<Pos2> {
        let (s, c) = deg.to_radians().sin_cos();
        [
            (-w / 2.0, -h / 2.0),
            (w / 2.0, -h / 2.0),
            (w / 2.0, h / 2.0),
            (-w / 2.0, h / 2.0),
        ]
        .iter()
        .map(|(dx, dy)| self.p(cx + dx * c - dy * s, cy + dx * s + dy * c))
        .collect()
    }
}

fn poly(painter: &Painter, pts: Vec<Pos2>, fill: Color32, stroke: Stroke) {
    painter.add(Shape::Path(PathShape {
        points: pts,
        closed: true,
        fill,
        stroke: PathStroke::from(stroke),
    }));
}

impl BoardView {
    /// Draw the board into the remaining space of `ui`. `leds` are
    /// `[LED1, LED0]` brightness per channel (0..=1); `user`/`boot` the button
    /// states the firmware currently sees.
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        p: &Pal,
        leds: [[f32; 3]; 2],
        user: bool,
        boot: bool,
        running: bool,
    ) -> BoardInput {
        let avail = ui.available_size();
        let (rect, resp) =
            ui.allocate_exact_size(vec2(avail.x, avail.y.max(220.0)), Sense::click_and_drag());
        let (left, right, top, bottom) = (24.0, 190.0, 54.0, 58.0);
        let s = ((rect.width() - left - right) / BOARD_W)
            .min((rect.height() - top - bottom) / BOARD_H)
            .max(6.0);
        let xf = Xf {
            ox: rect.left() + left + ((rect.width() - left - right) - BOARD_W * s).max(0.0) / 2.0,
            oy: rect.top() + top + ((rect.height() - top - bottom) - BOARD_H * s).max(0.0) / 2.0,
            s,
        };
        let painter = ui.painter_at(rect);
        let mut input = BoardInput::default();

        // ---------------------------------------------------------- input
        let user_rect =
            Rect::from_center_size(xf.p(USER_BTN.0, USER_BTN.1), vec2(xf.len(5.4), xf.len(3.8)));
        let boot_rect =
            Rect::from_center_size(xf.p(BOOT_BTN.0, BOOT_BTN.1), vec2(xf.len(5.4), xf.len(3.8)));
        let hover = resp.hover_pos();
        if hover.is_some_and(|h| user_rect.contains(h) || boot_rect.contains(h)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let (primary_down, primary_pressed, secondary_clicked, press_pos) = ui.input(|i| {
            (
                i.pointer.primary_down(),
                i.pointer.primary_pressed(),
                i.pointer.secondary_clicked(),
                i.pointer.press_origin(),
            )
        });
        if primary_pressed
            && resp.hovered()
            && let Some(pp) = press_pos
        {
            if user_rect.contains(pp) {
                self.user_mouse = true;
            } else if boot_rect.contains(pp) {
                self.boot_mouse = true;
            }
        }
        if !primary_down {
            self.user_mouse = false;
            self.boot_mouse = false;
        }
        if secondary_clicked
            && resp.hovered()
            && let Some(h) = hover
        {
            if user_rect.contains(h) {
                self.user_latched = !self.user_latched;
            } else if boot_rect.contains(h) {
                self.boot_latched = !self.boot_latched;
            }
        }
        // Space holds the user button (unless typing somewhere).
        let typing = ui.ctx().egui_wants_keyboard_input();
        self.space = !typing && ui.input(|i| i.key_down(egui::Key::Space));
        let want_user = self.user_mouse || self.user_latched || self.space;
        let want_boot = self.boot_mouse || self.boot_latched;
        if want_user != self.last_user {
            input.user = Some(want_user);
            self.last_user = want_user;
        }
        if want_boot != self.last_boot {
            input.boot = Some(want_boot);
            self.last_boot = want_boot;
        }

        // ---------------------------------------------------------- drawing
        // soft drop shadow
        let body = Rect::from_min_max(xf.p(BODY_X, 0.0), xf.p(BOARD_W, BOARD_H));
        for i in 0..6 {
            let g = i as f32 * 2.0;
            painter.rect_filled(
                body.expand(g).translate(vec2(0.0, 6.0)),
                egui::CornerRadius::same((xf.len(1.2) + g) as u8),
                Color32::from_black_alpha(if p.dark { 14 } else { 7 }),
            );
        }
        // USB-A tongue + body
        let tongue = Rect::from_min_max(xf.p(0.0, TONGUE_Y0), xf.p(BODY_X + 1.0, TONGUE_Y1));
        painter.rect_filled(tongue, egui::CornerRadius::same(2), MASK);
        painter.rect(
            body,
            egui::CornerRadius::same(xf.len(1.2) as u8),
            MASK,
            Stroke::new(1.5, MASK_EDGE),
            egui::StrokeKind::Inside,
        );
        painter.rect_stroke(
            tongue,
            egui::CornerRadius::same(2),
            Stroke::new(1.5, MASK_EDGE),
            egui::StrokeKind::Inside,
        );
        painter.rect_filled(
            Rect::from_min_max(
                xf.p(BODY_X - 0.2, TONGUE_Y0 + 0.1),
                xf.p(BODY_X + 1.2, TONGUE_Y1 - 0.1),
            ),
            0,
            MASK,
        );
        // gold fingers: GND, D+, D-, VBUS
        for ((y0, y1), x0) in [
            ((3.25, 4.75), 1.05),
            ((6.0, 6.95), 2.05),
            ((8.05, 9.0), 2.05),
            ((10.25, 11.75), 1.05),
        ] {
            painter.rect(
                Rect::from_min_max(xf.p(x0, y0), xf.p(BODY_X - 0.4, y1)),
                egui::CornerRadius::same(1),
                GOLD,
                Stroke::new(1.0, GOLD_DARK),
                egui::StrokeKind::Inside,
            );
        }

        // LED glow below components
        for (pos, lv) in [(LED1_POS, leds[0]), (LED0_POS, leds[1])] {
            if let Some((col, k)) = led_color(lv) {
                glow(&painter, xf.p(pos.0, pos.1), xf.len(GLOW_R), col, k);
            }
        }

        self.duck(&painter, &xf, BODY_X + 7.6, 12.1);

        // flash (USON-8)
        let (fx, fy) = (BODY_X + 2.8, 3.4);
        for i in 0..4 {
            for side in [-1.0, 1.0] {
                poly(
                    &painter,
                    xf.rot_rect(
                        fx + side * 1.75,
                        fy - 0.75 + i as f32 * 0.5,
                        0.45,
                        0.28,
                        0.0,
                    ),
                    PAD,
                    Stroke::NONE,
                );
            }
        }
        poly(
            &painter,
            xf.rot_rect(fx, fy, 3.1, 2.05, 0.0),
            CHIP_C,
            Stroke::new(1.0, Color32::from_gray(50)),
        );
        painter.circle_filled(
            xf.p(fx - 1.2, fy - 0.65),
            xf.len(0.13),
            Color32::from_gray(85),
        );
        // ESD (SOT-23-6) and LDO (SOT-23-5)
        for ((cx, cy), (l, r)) in [
            ((BODY_X + 2.75, 7.45), (3, 3)),
            ((BODY_X + 2.6, 12.2), (3, 2)),
        ] {
            for (side, n) in [(-1.0, l), (1.0, r)] {
                for i in 0..n {
                    let yy = if n == 1 {
                        cy
                    } else {
                        cy - 0.95 + i as f32 * (1.9 / (n - 1) as f32)
                    };
                    poly(
                        &painter,
                        xf.rot_rect(cx + side * 1.15, yy, 0.6, 0.42, 0.0),
                        PAD,
                        Stroke::NONE,
                    );
                }
            }
            poly(
                &painter,
                xf.rot_rect(cx, cy, 1.6, 2.9, 0.0),
                CHIP_C,
                Stroke::new(1.0, Color32::from_gray(50)),
            );
        }
        // inductor
        poly(
            &painter,
            xf.rot_rect(BODY_X + 10.6, 1.95, 2.1, 1.5, -45.0),
            Color32::from_gray(42),
            Stroke::NONE,
        );
        poly(
            &painter,
            xf.rot_rect(BODY_X + 10.6, 1.95, 2.1, 0.7, -45.0),
            Color32::from_gray(180),
            Stroke::NONE,
        );
        poly(
            &painter,
            xf.rot_rect(BODY_X + 10.6, 1.95, 1.2, 1.5, -45.0),
            Color32::from_gray(42),
            Stroke::NONE,
        );
        // passives
        for (i, (x, y, a)) in PASSIVES.iter().enumerate() {
            let body_c = if i % 3 == 0 {
                Color32::from_gray(26)
            } else {
                Color32::from_rgb(0x8A, 0x63, 0x48)
            };
            poly(
                &painter,
                xf.rot_rect(BODY_X + x, *y, 1.05, 0.55, *a),
                PAD,
                Stroke::NONE,
            );
            poly(
                &painter,
                xf.rot_rect(BODY_X + x, *y, 0.55, 0.55, *a),
                body_c,
                Stroke::NONE,
            );
        }
        // RP2350A QFN-60, rotated 45 degrees
        poly(
            &painter,
            xf.rot_rect(CHIP.0, CHIP.1, 7.25, 7.25, 45.0),
            Color32::from_gray(160),
            Stroke::NONE,
        );
        poly(
            &painter,
            xf.rot_rect(CHIP.0, CHIP.1, 6.9, 6.9, 45.0),
            CHIP_C,
            Stroke::new(1.0, Color32::from_gray(48)),
        );
        let c = xf.p(CHIP.0, CHIP.1);
        painter.text(
            c - vec2(0.0, xf.len(0.55)),
            Align2::CENTER_CENTER,
            "RP2350A",
            semibold(xf.len(0.78)),
            Color32::from_gray(130),
        );
        painter.text(
            c + vec2(0.0, xf.len(0.6)),
            Align2::CENTER_CENTER,
            "PicoDucky",
            FontId::proportional(xf.len(0.62)),
            Color32::from_gray(105),
        );
        painter.circle_filled(
            xf.p(CHIP.0 - 2.2, CHIP.1),
            xf.len(0.22),
            Color32::from_gray(60),
        );
        // crystal
        poly(
            &painter,
            xf.rot_rect(BODY_X + 24.3, 7.5, 2.7, 3.4, 0.0),
            GOLD,
            Stroke::NONE,
        );
        poly(
            &painter,
            xf.rot_rect(BODY_X + 24.3, 7.5, 2.3, 3.0, 0.0),
            Color32::from_rgb(0xCD, 0xCF, 0xCA),
            Stroke::new(1.0, Color32::from_rgb(0xA7, 0xA9, 0xA4)),
        );
        // keychain hole
        painter.circle(
            xf.p(HOLE.0, HOLE.1),
            xf.len(1.28),
            GOLD,
            Stroke::new(1.0, GOLD_DARK),
        );
        painter.circle_filled(xf.p(HOLE.0, HOLE.1), xf.len(0.98), p.board_bg);
        // "B" silkscreen
        painter.text(
            xf.p(BODY_X + 23.2, 2.1),
            Align2::CENTER_CENTER,
            "B",
            semibold(xf.len(1.5)),
            SILK,
        );

        // buttons
        for ((cx, cy), pressed, latched) in [
            (BOOT_BTN, boot, self.boot_latched),
            (USER_BTN, user, self.user_latched),
        ] {
            for side in [-1.0, 1.0] {
                poly(
                    &painter,
                    xf.rot_rect(cx + side * 2.25, cy, 0.8, 1.1, 0.0),
                    PAD,
                    Stroke::NONE,
                );
            }
            let r = Rect::from_center_size(xf.p(cx, cy), vec2(xf.len(4.0), xf.len(3.0)));
            painter.rect(
                r,
                egui::CornerRadius::same(xf.len(0.35) as u8),
                if pressed {
                    Color32::from_gray(185)
                } else {
                    Color32::from_gray(214)
                },
                Stroke::new(1.0, Color32::from_gray(150)),
                egui::StrokeKind::Inside,
            );
            let act_r = xf.len(if pressed { 0.85 } else { 0.95 });
            painter.circle_filled(
                xf.p(cx, cy) + vec2(0.0, 1.0),
                act_r,
                Color32::from_black_alpha(60),
            );
            painter.circle(
                xf.p(cx, cy),
                act_r,
                if pressed {
                    Color32::from_gray(60)
                } else {
                    Color32::from_gray(20)
                },
                Stroke::new(1.0, Color32::BLACK),
            );
            if pressed {
                painter.circle_stroke(
                    xf.p(cx, cy),
                    xf.len(1.3),
                    Stroke::new(
                        xf.len(0.18).max(2.0),
                        if latched { p.orange } else { p.accent },
                    ),
                );
            }
        }

        // LED packages
        for (pos, lv) in [(LED1_POS, leds[0]), (LED0_POS, leds[1])] {
            let (cx, cy) = pos;
            for dx in [-0.62, 0.62] {
                for dy in [-0.5, 0.5] {
                    poly(
                        &painter,
                        xf.rot_rect(cx + dx, cy + dy, 0.5, 0.42, 0.0),
                        GOLD,
                        Stroke::NONE,
                    );
                }
            }
            poly(
                &painter,
                xf.rot_rect(cx, cy, 1.6, 1.6, 0.0),
                Color32::from_rgb(0xEC, 0xEE, 0xE8),
                Stroke::new(1.0, Color32::from_rgb(0xB9, 0xBE, 0xB5)),
            );
            let off = Color32::from_rgb(0xDC, 0xDF, 0xD7);
            let (lens, core) = match led_color(lv) {
                Some((col, k)) => (
                    crate::widgets::lerp_color(
                        off,
                        crate::widgets::lerp_color(col, Color32::WHITE, 0.35),
                        k,
                    ),
                    crate::widgets::lerp_color(
                        off,
                        crate::widgets::lerp_color(col, Color32::WHITE, 0.8),
                        k,
                    ),
                ),
                None => (off, off),
            };
            painter.circle_filled(xf.p(cx, cy), xf.len(0.55), lens);
            painter.circle_filled(xf.p(cx, cy), xf.len(0.27), core);
        }

        // ---------------------------------------------------------- labels
        let label_font = semibold(12.5);
        let small = FontId::monospace(11.0);
        let lead = Stroke::new(1.0, p.text3);
        let rx = xf.p(BOARD_W, 0.0).x + 26.0;
        for (name, pos, pins, lv) in [
            ("LED1", LED1_POS, "R GP12 · G GP13 · B GP14", leds[0]),
            ("LED0", LED0_POS, "R GP19 · G GP20 · B GP21", leds[1]),
        ] {
            let a = xf.p(pos.0 + 1.0, pos.1);
            let b = pos2(rx - 6.0, a.y);
            painter.line_segment([a, b], lead);
            painter.circle_filled(a, 2.0, p.text3);
            painter.text(
                pos2(rx, a.y - 9.0),
                Align2::LEFT_CENTER,
                name,
                label_font.clone(),
                p.text,
            );
            let (sw, hex) = match led_color(lv) {
                Some((col, k)) => (
                    crate::widgets::lerp_color(Color32::BLACK, col, k),
                    format!(
                        "#{:02X}{:02X}{:02X}",
                        (lv[0] * 255.0).round() as u8,
                        (lv[1] * 255.0).round() as u8,
                        (lv[2] * 255.0).round() as u8
                    ),
                ),
                None => (
                    if p.dark {
                        Color32::from_gray(20)
                    } else {
                        Color32::from_gray(40)
                    },
                    "off".to_string(),
                ),
            };
            let swr = Rect::from_min_size(pos2(rx + 42.0, a.y - 16.0), vec2(14.0, 14.0));
            painter.rect(
                swr,
                egui::CornerRadius::same(4),
                sw,
                Stroke::new(1.0, p.separator),
                egui::StrokeKind::Inside,
            );
            painter.text(
                pos2(rx + 62.0, a.y - 9.0),
                Align2::LEFT_CENTER,
                hex,
                small.clone(),
                p.text2,
            );
            painter.text(
                pos2(rx, a.y + 9.0),
                Align2::LEFT_CENTER,
                pins,
                FontId::proportional(11.0),
                p.text2,
            );
        }
        let bx = xf.p(BOOT_BTN.0, 0.0).x;
        let top_y = xf.p(0.0, 0.0).y - 26.0;
        painter.line_segment(
            [xf.p(BOOT_BTN.0, BOOT_BTN.1 - 1.7), pos2(bx, top_y + 8.0)],
            lead,
        );
        painter.text(
            pos2(bx, top_y),
            Align2::CENTER_CENTER,
            if boot { "BOOT (B) · held" } else { "BOOT (B)" },
            label_font.clone(),
            if boot { p.accent } else { p.text },
        );
        let ux = xf.p(USER_BTN.0, 0.0).x;
        let bot_y = xf.p(0.0, BOARD_H).y + 26.0;
        painter.line_segment(
            [xf.p(USER_BTN.0, USER_BTN.1 + 1.7), pos2(ux, bot_y - 8.0)],
            lead,
        );
        let ulabel = if self.user_latched {
            "BUTTON · GP11 · latched"
        } else if user {
            "BUTTON · GP11 · pressed"
        } else {
            "BUTTON · GP11"
        };
        painter.text(
            pos2(ux, bot_y),
            Align2::CENTER_CENTER,
            ulabel,
            label_font,
            if user { p.accent } else { p.text },
        );
        painter.text(
            xf.p(0.0, TONGUE_Y0) - vec2(0.0, 12.0),
            Align2::LEFT_CENTER,
            "USB-A",
            FontId::proportional(11.0),
            p.text3,
        );
        if !running {
            painter.rect_filled(
                body.expand(2.0),
                egui::CornerRadius::same(10),
                Color32::from_black_alpha(if p.dark { 90 } else { 50 }),
            );
        }
        input
    }

    fn duck(&self, painter: &Painter, xf: &Xf, x: f32, y: f32) {
        let st = Stroke::new(xf.len(0.13).max(1.2), SILK);
        let q = |dx: f32, dy: f32| xf.p(x + dx * 0.95, y + dy * 0.95);
        let bez = |a: Pos2, b: Pos2, c: Pos2, d: Pos2| {
            Shape::CubicBezier(CubicBezierShape::from_points_stroke(
                [a, b, c, d],
                false,
                Color32::TRANSPARENT,
                st,
            ))
        };
        // body
        painter.add(bez(q(-2.6, 0.2), q(-2.2, 1.5), q(1.6, 1.6), q(2.4, 0.1)));
        painter.add(bez(q(2.4, 0.1), q(2.2, -0.6), q(1.3, -0.4), q(0.6, -0.1)));
        // neck + head
        painter.add(bez(q(0.6, -0.1), q(0.0, -1.0), q(0.3, -2.4), q(1.2, -2.4)));
        painter.add(bez(q(1.2, -2.4), q(2.0, -2.4), q(2.1, -1.2), q(1.4, -0.5)));
        painter.add(bez(
            q(-2.6, 0.2),
            q(-2.4, -0.4),
            q(-1.2, -0.1),
            q(-0.6, 0.1),
        ));
        // beak
        painter.add(Shape::line(
            vec![q(1.85, -1.9), q(2.8, -1.75), q(1.9, -1.45)],
            st,
        ));
        // eye + wing
        painter.circle_filled(q(1.25, -1.85), xf.len(0.13), SILK);
        painter.add(bez(q(-1.2, 0.3), q(-0.8, 0.9), q(0.4, 0.9), q(0.9, 0.4)));
    }
}

/// Perceived colour and intensity of an RGB LED from per-channel duty.
fn led_color(lv: [f32; 3]) -> Option<(Color32, f32)> {
    let perceived = lv.map(|v| v.clamp(0.0, 1.0).sqrt());
    let k = perceived.iter().copied().fold(0.0, f32::max);
    if k <= 0.02 {
        return None;
    }
    let c = perceived.map(|v| (v / k * 255.0).round() as u8);
    Some((Color32::from_rgb(c[0], c[1], c[2]), k))
}

/// Radial light bloom: bright core, long soft falloff.
fn glow(painter: &Painter, center: Pos2, radius: f32, col: Color32, k: f32) {
    let rings = 18;
    let segs = 48;
    let mut mesh = Mesh::default();
    let alpha_at = |t: f32| {
        // t: 0 centre .. 1 edge
        let d = t * GLOW_R;
        let a =
            (1.15 * (-(d / 1.25).powi(2)).exp() + 0.7 * (-d / 2.1).exp()) * (1.0 - t).powf(1.15);
        (a * (0.45 + 0.75 * k)).clamp(0.0, 1.0)
    };
    let tint = |t: f32| {
        let w = (-(t * GLOW_R / 0.8).powi(2)).exp() * k * 0.7;
        crate::widgets::lerp_color(col, Color32::WHITE, w)
    };
    let vtx = |pos: Pos2, c: Color32, a: f32| Vertex {
        pos,
        uv: WHITE_UV,
        color: Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0) as u8),
    };
    mesh.vertices.push(vtx(center, tint(0.0), alpha_at(0.0)));
    for r in 1..=rings {
        let t = r as f32 / rings as f32;
        let a = alpha_at(t);
        let c = tint(t);
        for s in 0..segs {
            let ang = s as f32 / segs as f32 * std::f32::consts::TAU;
            mesh.vertices
                .push(vtx(center + vec2(ang.cos(), ang.sin()) * radius * t, c, a));
        }
    }
    let idx = |r: u32, s: u32| -> u32 {
        if r == 0 {
            0
        } else {
            1 + (r - 1) * segs as u32 + (s % segs as u32)
        }
    };
    for s in 0..segs as u32 {
        mesh.add_triangle(0, idx(1, s), idx(1, s + 1));
    }
    for r in 1..rings as u32 {
        for s in 0..segs as u32 {
            mesh.add_triangle(idx(r, s), idx(r + 1, s), idx(r + 1, s + 1));
            mesh.add_triangle(idx(r, s), idx(r + 1, s + 1), idx(r, s + 1));
        }
    }
    painter.add(Shape::mesh(mesh));
}
