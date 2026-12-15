"""Top-down rendering of the PicoDucky V2.2 PCB with live LEDs and clickable buttons."""
from __future__ import annotations

import math
import time
import tkinter as tk

from .hardware import LED0_PINS, LED1_PINS

# Board geometry in millimetres. Origin: left end of the USB-A tongue, top edge of the PCB.
BOARD_W, BOARD_H = 38.7, 15.0
BODY_X = 8.7
TONGUE_Y0, TONGUE_Y1 = 1.5, 13.5
CHIP = (BODY_X + 15.4, 7.5)
LED1_POS = (BODY_X + 27.7, 4.7)
LED0_POS = (BODY_X + 27.7, 10.05)
HOLE = (BODY_X + 27.7, 7.5)
BOOT_BTN = (BODY_X + 26.8, 1.95)
USER_BTN = (BODY_X + 26.8, 13.1)
GLOW_R = 4.6

PASSIVES = [  # (x, y, angle) in body coordinates
    (2.8, 1.65, 0), (6.9, 7.0, 0), (6.9, 8.35, 0), (2.6, 10.0, 0), (5.2, 12.1, 90),
    (20.9, 1.45, 0), (24.4, 4.6, 0), (24.4, 10.35, 0), (21.2, 14.05, 0), (14.4, 1.4, 45),
    (16.7, 1.25, 45), (11.8, 4.1, 45), (12.8, 2.0, 45), (13.35, 2.65, 45), (17.3, 1.9, 45),
    (18.05, 2.65, 45), (18.8, 3.4, 45), (19.5, 4.1, 45), (20.15, 4.8, 45), (20.75, 5.55, 45),
    (21.4, 6.25, 45), (10.5, 9.3, 45), (12.2, 10.9, 45), (13.8, 12.5, 45), (17.0, 13.2, 45),
    (18.1, 12.2, 45), (18.8, 11.5, 45), (19.6, 10.8, 45), (21.2, 9.3, 45), (22.5, 12.4, -45),
]

COL = {
    "bg": "#16171c", "mask": "#3e6a57", "mask_edge": "#2c5243", "gold": "#cdb57e", "gold_dark": "#a98f57",
    "silk": "#c8b07a", "chip": "#1b1b1d", "chip_pins": "#9a9ca0", "pad": "#b9bbbf", "res": "#1a1a1a",
    "cap": "#6e4b37", "btn_body": "#cfcfcf", "btn_edge": "#9c9c9c", "act": "#111111", "led_pkg": "#e7ece3",
    "label": "#d7dae0", "label_dim": "#8a8f99", "accent": "#f5c542", "leader": "#e05555",
}


def _hex(rgb):
    return "#%02x%02x%02x" % tuple(max(0, min(255, int(c))) for c in rgb)


def _rgb(hexstr):
    hexstr = hexstr.lstrip("#")
    return tuple(int(hexstr[i:i + 2], 16) for i in (0, 2, 4))


def _mix(a, b, t):
    return tuple(a[i] + (b[i] - a[i]) * t for i in range(3))


class BoardView(tk.Canvas):
    def __init__(self, master, emu, **kw):
        super().__init__(master, bg=COL["bg"], highlightthickness=0, **kw)
        self.emu = emu
        self.hw = emu.hw
        self.sc = 10.0
        self.ox = self.oy = 0
        self._glow_cache = {}
        self._glow_masks = {}
        self._led_state = {}
        self._mouse_on_user = False
        self.user_latched = False
        self._key_release_job = None
        self._space_down = False
        self.bind("<Configure>", lambda e: self.rebuild())
        self.bind("<ButtonRelease-1>", self._release_anywhere)
        self.bind("<KeyPress-space>", self._space_press)
        self.bind("<KeyRelease-space>", self._space_release)
        self.bind("<Button-1>", lambda e: self.focus_set(), add="+")

    # ------------------------------------------------------------------ geometry
    def P(self, x, y):
        return self.ox + x * self.sc, self.oy + y * self.sc

    def _poly(self, cx, cy, w, h, angle=0.0):
        a = math.radians(angle)
        ca, sa = math.cos(a), math.sin(a)
        pts = []
        for dx, dy in ((-w / 2, -h / 2), (w / 2, -h / 2), (w / 2, h / 2), (-w / 2, h / 2)):
            pts.extend(self.P(cx + dx * ca - dy * sa, cy + dx * sa + dy * ca))
        return pts

    def _rect(self, cx, cy, w, h, angle=0.0, **kw):
        return self.create_polygon(self._poly(cx, cy, w, h, angle), **kw)

    def _oval(self, cx, cy, r, **kw):
        x0, y0 = self.P(cx - r, cy - r)
        x1, y1 = self.P(cx + r, cy + r)
        return self.create_oval(x0, y0, x1, y1, **kw)

    @staticmethod
    def _on_board(x, y):
        if BODY_X <= x <= BOARD_W and 0 <= y <= BOARD_H:
            return math.hypot(x - HOLE[0], y - HOLE[1]) > 1.0
        return 0 <= x <= BODY_X and TONGUE_Y0 <= y <= TONGUE_Y1

    # ------------------------------------------------------------------ build
    def rebuild(self):
        w, h = self.winfo_width(), self.winfo_height()
        if w < 50 or h < 50:
            return
        left, right, top, bottom = 16, 175, 40, 40
        self.sc = max(4.0, min((w - left - right) / BOARD_W, (h - top - bottom) / BOARD_H))
        self.ox = left + max(0, (w - left - right - BOARD_W * self.sc) / 2)
        self.oy = top + max(0, (h - top - bottom - BOARD_H * self.sc) / 2)
        self._glow_cache.clear()
        self._glow_masks.clear()
        self._led_state.clear()
        self.delete("all")
        self._draw_static()
        self.update_view(force=True)

    def _draw_static(self):
        P = self.P
        # USB-A tongue and board body
        x0, y0 = P(0, TONGUE_Y0)
        x1, y1 = P(BODY_X + 0.5, TONGUE_Y1)
        self.create_rectangle(x0, y0, x1, y1, fill=COL["mask"], outline="")
        x0, y0 = P(BODY_X, 0)
        x1, y1 = P(BOARD_W, BOARD_H)
        self.create_rectangle(x0, y0, x1, y1, fill=COL["mask"], outline="")
        # gold fingers: 1 GND, 2 D+, 3 D-, 4 VBUS (1 and 4 are longer)
        for (fy0, fy1), fx0 in (((3.25, 4.75), 1.05), ((6.0, 6.95), 2.05), ((8.05, 9.0), 2.05), ((10.25, 11.75), 1.05)):
            a = P(fx0, fy0)
            b = P(BODY_X - 0.15, fy1)
            self.create_rectangle(*a, *b, fill=COL["gold"], outline=COL["gold_dark"])

        # glow layers go under the components
        self._glow_items = {}
        for name, pos in (("led1", LED1_POS), ("led0", LED0_POS)):
            cx, cy = P(*pos)
            self._glow_items[name] = self.create_image(cx, cy, state="hidden")

        # board outline on top of the glow
        pts = [*P(0, TONGUE_Y0), *P(BODY_X, TONGUE_Y0), *P(BODY_X, 0), *P(BOARD_W, 0), *P(BOARD_W, BOARD_H),
               *P(BODY_X, BOARD_H), *P(BODY_X, TONGUE_Y1), *P(0, TONGUE_Y1)]
        self.create_polygon(pts, fill="", outline=COL["mask_edge"], width=2)

        # duck silkscreen (stylised)
        self._duck(BODY_X + 7.9, 12.3)

        # flash (USON-8) with pads
        fx, fy = BODY_X + 2.8, 3.4
        for i in range(4):
            for side in (-1, 1):
                self._rect(fx + side * 1.75, fy - 0.75 + i * 0.5, 0.45, 0.28, fill=COL["pad"], outline="")
        self._rect(fx, fy, 3.1, 2.05, fill=COL["chip"], outline="#333")
        self._oval(fx - 1.2, fy - 0.65, 0.13, fill="#555", outline="")
        # ESD (SOT-23-6) and LDO (SOT-23-5)
        for (cx, cy), pins in (((BODY_X + 2.75, 7.45), (3, 3)), ((BODY_X + 2.6, 12.2), (3, 2))):
            for side, n in ((-1, pins[0]), (1, pins[1])):
                for i in range(n):
                    yy = cy - 0.95 + i * (1.9 / max(1, n - 1)) if n > 1 else cy
                    if n == 2:
                        yy = cy - 0.95 + i * 1.9
                    self._rect(cx + side * 1.15, yy, 0.6, 0.42, fill=COL["pad"], outline="")
            self._rect(cx, cy, 1.6, 2.9, fill=COL["chip"], outline="#333")
            self._oval(cx - 0.45, cy + 1.05, 0.12, fill="#555", outline="")
        # inductor
        self._rect(BODY_X + 10.6, 1.95, 2.1, 1.5, -45, fill="#2a2a2a", outline="")
        self._rect(BODY_X + 10.6, 1.95, 2.1, 0.7, -45, fill="#b5b5b5", outline="")
        self._rect(BODY_X + 10.6, 1.95, 1.2, 1.5, -45, fill="#2a2a2a", outline="")
        # passives
        for i, (x, y, ang) in enumerate(PASSIVES):
            body = COL["res"] if i % 3 == 0 else COL["cap"]
            self._rect(BODY_X + x, y, 1.05, 0.55, ang, fill=COL["pad"], outline="")
            self._rect(BODY_X + x, y, 0.55, 0.55, ang, fill=body, outline="")
        # RP2350A QFN-60, rotated 45 degrees
        cx, cy = CHIP
        self._rect(cx, cy, 7.25, 7.25, 45, fill=COL["chip_pins"], outline="")
        self._rect(cx, cy, 6.9, 6.9, 45, fill=COL["chip"], outline="#2b2b2e")
        tx, ty = P(cx, cy)
        fs = max(6, int(self.sc * 0.62))
        self.create_text(tx, ty - fs * 0.7, text="RP2350A", fill="#6b6d72", font=("DejaVu Sans", fs, "bold"), angle=0)
        self.create_text(tx, ty + fs * 0.7, text="PicoDucky", fill="#55575c", font=("DejaVu Sans", max(5, fs - 2)))
        self._oval(cx - 2.2, cy, 0.22, fill="#3a3a3d", outline="")
        # crystal
        self._rect(BODY_X + 24.3, 7.5, 2.7, 3.4, fill=COL["gold"], outline="")
        self._rect(BODY_X + 24.3, 7.5, 2.3, 3.0, fill="#c9cbc6", outline="#a7a9a4")
        # keychain hole
        self._oval(*HOLE, 1.28, fill=COL["gold"], outline=COL["gold_dark"])
        self._oval(*HOLE, 0.98, fill=COL["bg"], outline="")
        # "B" silkscreen
        bx, by = P(BODY_X + 23.1, 2.2)
        self.create_text(bx, by, text="B", fill=COL["silk"], font=("DejaVu Sans", max(7, int(self.sc * 1.5))))

        # buttons
        self._btn_items = {}
        for name, (cx, cy) in (("boot", BOOT_BTN), ("user", USER_BTN)):
            tag = "btn_" + name
            for side in (-1, 1):
                self._rect(cx + side * 2.25, cy, 0.8, 1.1, fill=COL["pad"], outline="", tags=tag)
            body = self._rect(cx, cy, 4.0, 3.0, fill=COL["btn_body"], outline=COL["btn_edge"], width=1, tags=tag)
            ring = self._oval(cx, cy, 1.25, fill="", outline="", width=max(2, int(self.sc * 0.18)), tags=tag)
            act = self._oval(cx, cy, 0.95, fill=COL["act"], outline="#000", tags=tag)
            self._btn_items[name] = (body, ring, act)
            self.tag_bind(tag, "<Enter>", lambda e: self.config(cursor="hand2"))
            self.tag_bind(tag, "<Leave>", lambda e: self.config(cursor=""))
        self.tag_bind("btn_user", "<ButtonPress-1>", self._user_press)
        self.tag_bind("btn_user", "<ButtonPress-3>", self._user_latch)
        self.tag_bind("btn_boot", "<ButtonPress-1>", self._boot_toggle)
        self.tag_bind("btn_boot", "<ButtonPress-3>", self._boot_toggle)

        # LEDs
        self._led_items = {}
        for name, (cx, cy) in (("led1", LED1_POS), ("led0", LED0_POS)):
            for dx in (-0.62, 0.62):
                for dy in (-0.5, 0.5):
                    self._rect(cx + dx, cy + dy, 0.5, 0.42, fill=COL["gold"], outline="")
            pkg = self._rect(cx, cy, 1.6, 1.6, fill=COL["led_pkg"], outline="#b9beb5")
            lens = self._oval(cx, cy, 0.52, fill="#d9ddd4", outline="")
            core = self._oval(cx, cy, 0.25, fill="#d9ddd4", outline="")
            self._led_items[name] = (pkg, lens, core)

        # labels with leader lines
        lab_font = ("DejaVu Sans", 9, "bold")
        small = ("DejaVu Sans Mono", 8)
        rx = P(BOARD_W, 0)[0] + 14
        for name, (cx, cy), title, pins in (
                ("led1", LED1_POS, "LED1", "R GP12  G GP13  B GP14"),
                ("led0", LED0_POS, "LED0", "R GP19  G GP20  B GP21")):
            px, py = P(cx + 0.9, cy)
            self.create_line(px, py, rx - 4, py, fill=COL["leader"], width=1.5, arrow="first", arrowshape=(6, 7, 3))
            self.create_text(rx, py - 8, text=title, anchor="w", fill=COL["label"], font=lab_font)
            self.create_text(rx, py + 7, text=pins, anchor="w", fill=COL["label_dim"], font=small)
            sw = self.create_rectangle(rx + 44, py - 15, rx + 58, py - 2, fill="#000", outline="#555")
            hx = self.create_text(rx + 64, py - 8, text="off", anchor="w", fill=COL["label_dim"], font=small)
            self._led_items[name] = self._led_items[name] + (sw, hx)
        bx, by = P(*BOOT_BTN)
        topy = P(0, 0)[1] - 14
        self.create_line(bx, P(0, BOOT_BTN[1] - 1.6)[1], bx, topy + 6, fill=COL["leader"], width=1.5, arrow="first",
                         arrowshape=(6, 7, 3))
        self._boot_label = self.create_text(bx, topy - 2, text="BOOT (B)", fill=COL["label"], font=lab_font)
        ux, uy = P(*USER_BTN)
        boty = P(0, BOARD_H)[1] + 14
        self.create_line(ux, P(0, USER_BTN[1] + 1.6)[1], ux, boty - 6, fill=COL["leader"], width=1.5, arrow="first",
                         arrowshape=(6, 7, 3))
        self._user_label = self.create_text(ux, boty + 4, text="BUTTON  GP11", fill=COL["label"], font=lab_font)
        lx, ly = P(0, TONGUE_Y0)
        self.create_text(lx, ly - 10, text="USB-A", anchor="w", fill=COL["label_dim"], font=small)
        self._hint = self.create_text(P(0, 0)[0], boty + 4, anchor="w", fill=COL["label_dim"], font=small,
                                      text="click/hold the button or Space\nright-click latches it")

    def _duck(self, x, y):
        s = self.sc
        cx, cy = self.P(x, y)
        col = COL["silk"]
        w = max(1, int(s * 0.12))
        # body
        self.create_line(cx - 2.6 * s, cy + 0.2 * s, cx - 1.6 * s, cy + 1.3 * s, cx + 1.4 * s, cy + 1.3 * s,
                         cx + 2.4 * s, cy + 0.1 * s, cx + 1.9 * s, cy - 0.5 * s, cx + 0.6 * s, cy - 0.1 * s,
                         smooth=True, fill=col, width=w)
        # head + neck
        self.create_line(cx + 0.6 * s, cy - 0.1 * s, cx + 0.2 * s, cy - 1.3 * s, cx + 0.9 * s, cy - 2.4 * s,
                         cx + 1.9 * s, cy - 2.0 * s, cx + 1.8 * s, cy - 1.1 * s, cx + 1.4 * s, cy - 0.5 * s,
                         smooth=True, fill=col, width=w)
        # beak
        self.create_line(cx + 1.85 * s, cy - 1.9 * s, cx + 2.8 * s, cy - 1.75 * s, cx + 1.9 * s, cy - 1.45 * s,
                         fill=col, width=w)
        # eye and wing
        self._oval(x + 1.25, y - 1.85, 0.12, fill=col, outline="")
        self.create_line(cx - 1.2 * s, cy + 0.3 * s, cx - 0.2 * s, cy + 0.8 * s, cx + 0.9 * s, cy + 0.4 * s,
                         smooth=True, fill=col, width=w)

    # ------------------------------------------------------------------ glow
    def _mask(self, name, pos):
        if name in self._glow_masks:
            return self._glow_masks[name]
        half = 2  # render at half resolution, then zoom x2
        px = self.sc / half
        n = max(4, int(GLOW_R * 2 * px))
        bg_board = _rgb(COL["mask"])
        bg_void = _rgb(COL["bg"])
        cells = []
        for j in range(n):
            row = []
            for i in range(n):
                dx = (i + 0.5) / px - GLOW_R
                dy = (j + 0.5) / px - GLOW_R
                d = math.hypot(dx, dy)
                mx, my = pos[0] + dx, pos[1] + dy
                base = bg_board if self._on_board(mx, my) else bg_void
                if d >= GLOW_R:
                    a = 0.0
                else:
                    a = (1.1 * math.exp(-(d / 1.1) ** 2) + 0.75 * math.exp(-d / 1.5)) * (1 - d / GLOW_R) ** 1.2
                core = math.exp(-(d / 0.7) ** 2)
                row.append((base, min(1.0, a), core))
            cells.append(row)
        self._glow_masks[name] = (n, cells)
        return self._glow_masks[name]

    def _glow_image(self, name, pos, color, intensity):
        key = (name, color, round(intensity, 2))
        img = self._glow_cache.get(key)
        if img is not None:
            return img
        n, cells = self._mask(name, pos)
        cr, cg, cb = color
        rows = []
        for row in cells:
            out = []
            for (br, bgc, bb), a, core in row:
                k = min(1.0, a) * (0.35 + 0.65 * intensity)
                w = core * intensity * 0.6
                r = br + (cr + (255 - cr) * w) * k
                g = bgc + (cg + (255 - cg) * w) * k
                b = bb + (cb + (255 - cb) * w) * k
                out.append("#%02x%02x%02x" % (min(255, int(r)), min(255, int(g)), min(255, int(b))))
            rows.append("{" + " ".join(out) + "}")
        small = tk.PhotoImage(width=n, height=n)
        small.put(" ".join(rows))
        img = small.zoom(2, 2)
        if len(self._glow_cache) > 300:
            self._glow_cache.clear()
        self._glow_cache[key] = img
        return img

    # ------------------------------------------------------------------ live update
    def update_view(self, force=False):
        if not hasattr(self, "_led_items"):
            return  # not laid out yet
        now = time.monotonic()
        for name, pins, pos in (("led1", LED1_PINS, LED1_POS), ("led0", LED0_PINS, LED0_POS)):
            levels = self.hw.led_rgb(pins, now)
            q = tuple(round(v * 24) / 24 for v in levels)
            if not force and self._led_state.get(name) == q:
                continue
            self._led_state[name] = q
            self._draw_led(name, pos, q)
        self._draw_buttons()

    def _draw_led(self, name, pos, levels):
        pkg, lens, core, swatch, hex_text = self._led_items[name]
        perceived = [v ** 0.5 for v in levels]
        intensity = max(perceived)
        glow = self._glow_items[name]
        if intensity <= 0.01:
            self.itemconfigure(glow, state="hidden")
            self.itemconfigure(lens, fill="#d9ddd4")
            self.itemconfigure(core, fill="#d9ddd4")
            self.itemconfigure(swatch, fill="#000000")
            self.itemconfigure(hex_text, text="off")
            return
        color = tuple(int(255 * p / intensity) for p in perceived)
        q = tuple(int(round(c / 17) * 17) for c in color)
        img = self._glow_image(name, pos, q, round(intensity * 20) / 20)
        self.itemconfigure(glow, image=img, state="normal")
        lens_col = _mix(_rgb("#d9ddd4"), _mix(color, (255, 255, 255), 0.35), intensity)
        core_col = _mix(_rgb("#d9ddd4"), _mix(color, (255, 255, 255), 0.75), intensity)
        self.itemconfigure(lens, fill=_hex(lens_col))
        self.itemconfigure(core, fill=_hex(core_col))
        rgb255 = tuple(int(round(v * 255)) for v in levels)
        self.itemconfigure(swatch, fill=_hex(tuple(c * intensity for c in color)))
        self.itemconfigure(hex_text, text="#%02X%02X%02X" % rgb255)

    def _draw_buttons(self):
        for name, pressed, latched in (("user", self.hw.button_pressed, self.user_latched),
                                       ("boot", self.hw.boot_pressed, self.hw.boot_pressed)):
            body, ring, act = self._btn_items[name]
            if pressed:
                self.itemconfigure(act, fill="#3d3d3d", outline=COL["accent"])
                self.itemconfigure(ring, outline=COL["accent"] if not latched else "#ff8a3d")
                self.itemconfigure(body, fill="#bdbdbd")
            else:
                self.itemconfigure(act, fill=COL["act"], outline="#000")
                self.itemconfigure(ring, outline="")
                self.itemconfigure(body, fill=COL["btn_body"])
        self.itemconfigure(self._boot_label, text="BOOT (B)  — HELD: Reset/Plug in to enter BOOTSEL"
                           if self.hw.boot_pressed else "BOOT (B)",
                           fill=COL["accent"] if self.hw.boot_pressed else COL["label"])
        self.itemconfigure(self._user_label, text="BUTTON  GP11  — latched (right-click to release)"
                           if self.user_latched else "BUTTON  GP11  " + ("pressed" if self.hw.button_pressed else ""),
                           fill=COL["accent"] if self.hw.button_pressed else COL["label"])

    # ------------------------------------------------------------------ input
    def _user_press(self, event):
        self.focus_set()
        if self.user_latched:
            return
        self._mouse_on_user = True
        self.hw.set_button(True)

    def _release_anywhere(self, event):
        if self._mouse_on_user:
            self._mouse_on_user = False
            if not self.user_latched:
                self.hw.set_button(False)

    def _user_latch(self, event):
        self.user_latched = not self.user_latched
        self.hw.set_button(self.user_latched)

    def _boot_toggle(self, event):
        self.hw.set_boot(not self.hw.boot_pressed)

    def _space_press(self, event):
        if self._key_release_job is not None:  # auto-repeat: cancel the pending release
            self.after_cancel(self._key_release_job)
            self._key_release_job = None
        if not self._space_down:
            self._space_down = True
            if not self.user_latched:
                self.hw.set_button(True)

    def _space_release(self, event):
        def really_release():
            self._key_release_job = None
            self._space_down = False
            if not self.user_latched:
                self.hw.set_button(False)
        self._key_release_job = self.after(40, really_release)
