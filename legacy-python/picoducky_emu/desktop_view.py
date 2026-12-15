"""Renders the simulated host PC (a 1920x1080 virtual screen) on a Tk canvas."""
from __future__ import annotations

import time
import tkinter as tk
import tkinter.font as tkfont

from .host import OS_NAMES, SCREEN_H, SCREEN_W

WALLPAPER = {
    "windows": ("#0b3d91", "#1d6fd1"),
    "mac": ("#3b2a6b", "#c0657d"),
    "linux": ("#3a1030", "#d9541e"),
}


def _lerp(c1, c2, t):
    a = [int(c1[i:i + 2], 16) for i in (1, 3, 5)]
    b = [int(c2[i:i + 2], 16) for i in (1, 3, 5)]
    return "#%02x%02x%02x" % tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3))


def _wrap(text, width):
    lines = []
    for raw in text.replace("\t", "    ").split("\n"):
        if not raw:
            lines.append("")
            continue
        while len(raw) > width:
            lines.append(raw[:width])
            raw = raw[width:]
        lines.append(raw)
    return lines


def _wrap_words(text, width):
    lines = []
    for para in text.split("\n"):
        line = ""
        for word in para.split(" "):
            if line and len(line) + 1 + len(word) > width:
                lines.append(line)
                line = word
            else:
                line = (line + " " + word) if line else word
        lines.append(line)
    return lines


class DesktopView(tk.Canvas):
    def __init__(self, master, host, **kw):
        super().__init__(master, bg="#000", highlightthickness=0, **kw)
        self.host = host
        self._drawn_version = None
        self._blink = True
        self._size = (0, 0)
        self.mono = tkfont.Font(family="DejaVu Sans Mono", size=9)
        self.sans = tkfont.Font(family="DejaVu Sans", size=9)
        self.sans_b = tkfont.Font(family="DejaVu Sans", size=9, weight="bold")
        self.big = tkfont.Font(family="DejaVu Sans", size=14)
        self.cw = self.mono.measure("M")
        self.lh = self.mono.metrics("linespace")
        self.bind("<Configure>", lambda e: self.redraw(force=True))
        self.bind("<Button-1>", self._click)

    # ------------------------------------------------------------------ geometry
    def _layout(self):
        w, h = max(10, self.winfo_width()), max(10, self.winfo_height())
        s = min(w / SCREEN_W, h / SCREEN_H)
        ox = (w - SCREEN_W * s) / 2
        oy = (h - SCREEN_H * s) / 2
        return s, ox, oy

    def bar(self, minimum):
        s = self._layout_cache[0]
        return max(minimum, (self.lh + 8) / s)

    def S(self, x, y):
        s, ox, oy = self._layout_cache
        return ox + x * s, oy + y * s

    def _click(self, event):
        s, ox, oy = self._layout_cache
        self.host.user_click((event.x - ox) / s, (event.y - oy) / s)

    # ------------------------------------------------------------------ drawing
    def redraw(self, force=False):
        blink = int(time.monotonic() * 2) % 2 == 0
        key = (self.host.version, blink, self.winfo_width(), self.winfo_height())
        if not force and key == self._drawn_version:
            return
        self._drawn_version = key
        self._blink = blink
        self._layout_cache = self._layout()
        self.delete("all")
        with self.host.lock:
            self._draw_all()

    def _draw_all(self):
        h = self.host
        o = h.os_name
        x0, y0 = self.S(0, 0)
        x1, y1 = self.S(SCREEN_W, SCREEN_H)
        top, bottom = WALLPAPER[o]
        bands = 24
        for i in range(bands):
            ya = y0 + (y1 - y0) * i / bands
            yb = y0 + (y1 - y0) * (i + 1) / bands + 1
            self.create_rectangle(x0, ya, x1, yb, fill=_lerp(top, bottom, i / (bands - 1)), outline="")
        self._chrome_back(o)
        dim_for_uac = any(w.kind == "uac" for w in h.windows)
        for w in h.windows:
            if w.minimized:
                continue
            if w.kind == "uac":
                self.create_rectangle(x0, y0, x1, y1, fill="#000000", stipple="gray50", outline="")
            self._window(w, focused=(w is h.focus))
        _ = dim_for_uac
        self._chrome_front(o)
        self._pending()
        self._osd()
        if h.locked:
            self._lock_screen()
        if not h.connected:
            bx0, by0 = self.S(SCREEN_W / 2 - 360, 70)
            bx1, by1 = self.S(SCREEN_W / 2 + 360, 140)
            self.create_rectangle(bx0, by0, bx1, by1, fill="#202226", outline="#555")
            self.create_text((bx0 + bx1) / 2, (by0 + by1) / 2, text="no USB device connected",
                             fill="#bbbbbb", font=self.sans)
        self._cursor()
        self.create_rectangle(x0, y0, x1, y1, outline="#444", width=1)

    def _chrome_back(self, o):
        h = self.host
        if o == "mac":
            a = self.S(0, 0)
            b = self.S(SCREEN_W, self.bar(30))
            self.create_rectangle(*a, *b, fill="#e8e6ec", outline="")
            focus = h.focus.title if h.focus is not None and h.focus.kind not in ("search", "run") else "Finder"
            self.create_text(a[0] + 10, (a[1] + b[1]) / 2, text="●  " + focus.split(" - ")[-1],
                             anchor="w", fill="#222", font=self.sans_b)
        elif o == "linux":
            a = self.S(0, 0)
            b = self.S(SCREEN_W, self.bar(32))
            self.create_rectangle(*a, *b, fill="#111", outline="")
            self.create_text(a[0] + 10, (a[1] + b[1]) / 2, text="Activities", anchor="w", fill="#eee", font=self.sans)

    def _chrome_front(self, o):
        h = self.host
        clock = time.strftime("%H:%M")
        lock_state = []
        if h.leds & 0x02:
            lock_state.append("CAPS")
        if h.leds & 0x01:
            lock_state.append("NUM")
        if h.leds & 0x04:
            lock_state.append("SCRL")
        tray = "  ".join(lock_state)
        vol = "muted" if h.muted else "vol %d%%" % h.volume
        if o == "windows":
            a = self.S(0, SCREEN_H - self.bar(48))
            b = self.S(SCREEN_W, SCREEN_H)
            self.create_rectangle(*a, *b, fill="#1f2430", outline="")
            cy = (a[1] + b[1]) / 2
            sx, _ = self.S(SCREEN_W / 2 - 120, 0)
            sz = max(4, (b[1] - a[1]) * 0.22)
            for dx, dy in ((0, 0), (1, 0), (0, 1), (1, 1)):
                self.create_rectangle(sx + dx * (sz + 1), cy - sz + dy * (sz + 1), sx + dx * (sz + 1) + sz,
                                      cy - sz + dy * (sz + 1) + sz, fill="#4cc2ff", outline="")
            ix = sx + 3 * sz
            for w in h.windows:
                if w.kind in ("run", "search", "message", "uac"):
                    continue
                col = "#7aa2f7" if w is h.focus else "#5a6170"
                self.create_rectangle(ix, cy - sz, ix + 2 * sz, cy + sz, fill="#2c3342", outline=col)
                self.create_text(ix + sz, cy, text=w.title[:1], fill="#ddd", font=self.sans)
                ix += 2.6 * sz
            self.create_text(b[0] - 8, cy, text="%s   %s   %s" % (tray, vol, clock), anchor="e", fill="#ddd",
                             font=self.sans)
        elif o == "mac":
            a = self.S(0, 0)
            b = self.S(SCREEN_W, self.bar(30))
            self.create_text(b[0] - 10, (a[1] + b[1]) / 2, text="%s   %s   %s" % (tray, vol, clock), anchor="e",
                             fill="#222", font=self.sans)
            d0 = self.S(SCREEN_W / 2 - 300, SCREEN_H - 82)
            d1 = self.S(SCREEN_W / 2 + 300, SCREEN_H - 12)
            self.create_rectangle(*d0, *d1, fill="#d9d6e0", outline="#bbb", stipple="gray75")
            n = 8
            for i in range(n):
                cx = d0[0] + (d1[0] - d0[0]) * (i + 0.5) / n
                r = (d1[1] - d0[1]) * 0.32
                self.create_oval(cx - r, (d0[1] + d1[1]) / 2 - r, cx + r, (d0[1] + d1[1]) / 2 + r,
                                 fill=["#3c8ce7", "#e85d75", "#f5a623", "#7ed321", "#9b59b6", "#50e3c2", "#888", "#333"][i],
                                 outline="")
        else:
            a = self.S(0, 0)
            b = self.S(SCREEN_W, self.bar(32))
            self.create_text((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, text=time.strftime("%b %d  %H:%M"), fill="#eee",
                             font=self.sans_b)
            self.create_text(b[0] - 10, (a[1] + b[1]) / 2, text="%s   %s" % (tray, vol), anchor="e", fill="#eee",
                             font=self.sans)

    def _window(self, w, focused):
        o = self.host.os_name
        a = self.S(w.x, w.y)
        b = self.S(w.x + w.w, w.y + w.h)
        if b[0] - a[0] < 20 or b[1] - a[1] < 16:
            return
        caret = "│" if (focused and self._blink) else " "
        if w.kind == "search":
            self._search(w, a, b, caret)
            return
        if w.kind == "run" and o != "windows":
            self.create_rectangle(*a, *b, fill="#2b2b2b", outline="#888" if focused else "#555")
            self.create_text(a[0] + 8, a[1] + 6, text=w.title, anchor="nw", fill="#ddd", font=self.sans_b)
            self.create_rectangle(a[0] + 8, b[1] - 8 - self.lh - 6, b[0] - 8, b[1] - 8, fill="#1b1b1b", outline="#777")
            self.create_text(a[0] + 12, b[1] - 11 - self.lh / 2, text=w.input + caret, anchor="w", fill="#eee",
                             font=self.mono)
            return
        dark = w.kind == "terminal"
        bar_h = max(self.lh + 6, (b[1] - a[1]) * 0.06)
        border = "#7aa2f7" if focused else "#5d636e"
        content_bg = {"editor": "#ffffff", "terminal": "#0c0c0c", "browser": "#ffffff", "app": "#f2f2f2",
                      "run": "#f0f0f0", "message": "#f0f0f0", "uac": "#f3f3f3"}.get(w.kind, "#f0f0f0")
        if w.kind == "terminal" and "PowerShell" in w.title:
            content_bg = "#012456"
        self.create_rectangle(a[0] + 3, a[1] + 3, b[0] + 3, b[1] + 3, fill="#000", outline="", stipple="gray25")
        self.create_rectangle(*a, *b, fill=content_bg, outline=border, width=2 if focused else 1)
        title_bg = ("#1e1e1e" if dark else "#e9edf2") if w.kind != "uac" else "#1f5fa8"
        title_fg = "#eee" if (dark or w.kind == "uac") else "#222"
        self.create_rectangle(a[0] + 1, a[1] + 1, b[0] - 1, a[1] + bar_h, fill=title_bg, outline="")
        if o == "mac":
            for i, col in enumerate(("#ff5f57", "#febc2e", "#28c840")):
                cx = a[0] + 10 + i * 14
                self.create_oval(cx - 4, a[1] + bar_h / 2 - 4, cx + 4, a[1] + bar_h / 2 + 4, fill=col, outline="")
            self.create_text((a[0] + b[0]) / 2, a[1] + bar_h / 2, text=w.title, fill=title_fg, font=self.sans_b)
        else:
            self.create_text(a[0] + 8, a[1] + bar_h / 2, text=w.title, anchor="w", fill=title_fg, font=self.sans_b)
            self.create_text(b[0] - 10, a[1] + bar_h / 2, text="–  □  ✕", anchor="e", fill=title_fg,
                             font=self.sans)
        cx0, cy0 = a[0] + 8, a[1] + bar_h + 6
        cx1, cy1 = b[0] - 8, b[1] - 6
        cols = max(8, int((cx1 - cx0) / self.cw))
        scols = max(8, int((cx1 - cx0) / max(1, self.sans.measure("n"))))
        rows = max(1, int((cy1 - cy0) / self.lh))
        sel = "#b4d5fe" if w.selected else None

        if w.kind == "editor":
            lines = _wrap(w.text + caret, cols)
            self._lines(lines[-rows:], cx0, cy0, "#111", sel)
        elif w.kind == "terminal":
            lines = _wrap(w.text + w.prompt + w.input + caret, cols)
            self._lines(lines[-rows:], cx0, cy0, "#e6e6e6", "#264f78" if w.selected else None)
        elif w.kind == "browser":
            self.create_rectangle(cx0, cy0, cx1, cy0 + self.lh + 6, fill="#eef1f5", outline="#c8ccd2")
            self.create_text(cx0 + 6, cy0 + 3, text=(w.input or "Search or enter address") + (caret if focused else ""),
                             anchor="nw", fill="#111" if w.input else "#888", font=self.mono)
            self._lines(_wrap(w.text, cols)[: rows - 2], cx0, cy0 + self.lh + 14, "#333", None)
        elif w.kind == "run":
            self._lines(_wrap_words("Type the name of a program, folder, document, or Internet resource, and "
                                    "Windows will open it for you.", scols)[:2], cx0, cy0, "#222", None, font=self.sans)
            fy = b[1] - 2 * self.lh - 26
            self.create_text(cx0, fy + self.lh / 2 + 3, text="Open:", anchor="w", fill="#222", font=self.sans)
            ix = cx0 + self.sans.measure("Open:  ")
            self.create_rectangle(ix, fy, cx1, fy + self.lh + 6, fill="#fff", outline="#7aa2f7" if focused else "#999")
            self.create_text(ix + 4, fy + 3, text=w.input + caret, anchor="nw", fill="#111", font=self.mono)
            by = b[1] - self.lh - 12
            for i, label in enumerate(("Browse...", "Cancel", "OK")):
                bx1 = cx1 - i * 80
                self.create_rectangle(bx1 - 72, by, bx1, by + self.lh + 4, fill="#e5e5e5", outline="#adadad")
                self.create_text(bx1 - 36, by + self.lh / 2 + 2, text=label, fill="#222", font=self.sans)
        elif w.kind == "message":
            self._lines(_wrap_words(w.text, scols)[:max(1, rows - 2)], cx0, cy0, "#222", None, font=self.sans)
            by = b[1] - self.lh - 12
            self.create_rectangle(cx1 - 72, by, cx1, by + self.lh + 4, fill="#e5e5e5", outline="#0078d4")
            self.create_text(cx1 - 36, by + self.lh / 2 + 2, text="OK", fill="#222", font=self.sans)
        elif w.kind == "uac":
            body = _wrap_words("Do you want to allow this app to make changes to your device?", scols)
            body += ["", w.text, "Verified publisher: Microsoft Windows"]
            self._lines(body[:max(1, rows - 2)], cx0, cy0, "#222", None, font=self.sans)
            by = b[1] - self.lh - 14
            mid = (cx0 + cx1) / 2
            for label, x0, x1 in (("Yes", cx0, mid - 4), ("No", mid + 4, cx1)):
                chosen = w.choice == label.lower()
                self.create_rectangle(x0, by, x1, by + self.lh + 6, fill="#0078d4" if chosen else "#e5e5e5",
                                      outline="#005a9e" if chosen else "#adadad", width=2 if chosen else 1)
                self.create_text((x0 + x1) / 2, by + self.lh / 2 + 3, text=label,
                                 fill="#fff" if chosen else "#222", font=self.sans_b)
        else:  # app
            self.create_text((cx0 + cx1) / 2, (cy0 + cy1) / 2, text="%s\n(simulated app)" % w.title,
                             fill="#666", font=self.sans, justify="center")

    def _lines(self, lines, x, y, color, sel_bg, font=None):
        font = font or self.mono
        lh = font.metrics("linespace") if font is not self.mono else self.lh
        for i, line in enumerate(lines):
            if sel_bg and line.strip():
                self.create_rectangle(x, y + i * lh, x + font.measure(line), y + (i + 1) * lh, fill=sel_bg, outline="")
            self.create_text(x, y + i * lh, text=line, anchor="nw", fill=color, font=font)

    def _search(self, w, a, b, caret):
        o = self.host.os_name
        if o == "windows":
            self.create_rectangle(*a, *b, fill="#202020", outline="#555")
            self.create_rectangle(a[0] + 10, a[1] + 10, b[0] - 10, a[1] + 16 + self.lh, fill="#2d2d2d", outline="#7aa2f7")
            text = w.input or ""
            self.create_text(a[0] + 18, a[1] + 13, text=(text or "Type here to search") + caret, anchor="nw",
                             fill="#eee" if text else "#999", font=self.mono)
            if w.hint:
                self.create_text(a[0] + 18, a[1] + 30 + self.lh, text="Best match", anchor="nw", fill="#aaa", font=self.sans)
                self.create_text(a[0] + 18, a[1] + 34 + 2 * self.lh, text=w.hint, anchor="nw", fill="#fff", font=self.sans_b)
            else:
                self.create_text((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, text="Pinned apps", fill="#777", font=self.sans)
        else:
            self.create_rectangle(*a, *b, fill="#f4f4f6" if o == "mac" else "#2b2b2b", outline="#999")
            fg = "#111" if o == "mac" else "#eee"
            self.create_text(a[0] + 14, (a[1] + b[1]) / 2, text=("⌕  " + (w.input or "")) + caret, anchor="w",
                             fill=fg, font=self.big)
            if w.hint:
                self.create_text(b[0] - 14, (a[1] + b[1]) / 2, text="→ " + w.hint, anchor="e", fill="#888",
                                 font=self.sans)

    def _pending(self):
        h = self.host
        if not h.pending:
            return
        titles = ", ".join(p["title"] for p in h.pending)
        a = self.S(SCREEN_W - 620, SCREEN_H - 120)
        b = self.S(SCREEN_W - 20, SCREEN_H - 64)
        self.create_rectangle(*a, *b, fill="#2a2d35", outline="#f5c542")
        spin = "◐◓◑◒"[int(time.monotonic() * 6) % 4]
        self.create_text(a[0] + 8, (a[1] + b[1]) / 2, text="%s opening %s..." % (spin, titles), anchor="w",
                         fill="#f5c542", font=self.sans)

    def _osd(self):
        h = self.host
        if not h.osd:
            return
        label, value, _until = h.osd
        a = self.S(SCREEN_W / 2 - 260, 90)
        b = self.S(SCREEN_W / 2 + 260, 190)
        self.create_rectangle(*a, *b, fill="#1d1f24", outline="#666")
        self.create_text(a[0] + 12, a[1] + (b[1] - a[1]) * 0.33, text=label, anchor="w", fill="#eee", font=self.sans_b)
        if value is not None:
            y = a[1] + (b[1] - a[1]) * 0.7
            self.create_rectangle(a[0] + 12, y - 3, b[0] - 12, y + 3, fill="#444", outline="")
            self.create_rectangle(a[0] + 12, y - 3, a[0] + 12 + (b[0] - a[0] - 24) * value / 100, y + 3,
                                  fill="#4cc2ff", outline="")

    def _lock_screen(self):
        x0, y0 = self.S(0, 0)
        x1, y1 = self.S(SCREEN_W, SCREEN_H)
        self.create_rectangle(x0, y0, x1, y1, fill="#0d1117", outline="")
        self.create_text((x0 + x1) / 2, (y0 + y1) / 2 - 20, text=time.strftime("%H:%M"), fill="#fff",
                         font=("DejaVu Sans", 26))
        self.create_text((x0 + x1) / 2, (y0 + y1) / 2 + 20, text="Locked — click to unlock", fill="#aaa",
                         font=self.sans)

    def _cursor(self):
        h = self.host
        now = time.monotonic()
        for (rx, ry, t) in h.ripples:
            age = (now - t) / 0.6
            cx, cy = self.S(rx, ry)
            r = 4 + age * 18
            self.create_oval(cx - r, cy - r, cx + r, cy + r, outline="#f5c542", width=2)
        x, y = self.S(*h.mouse)
        pts = [x, y, x, y + 16, x + 4, y + 12, x + 7, y + 19, x + 10, y + 18, x + 7, y + 11, x + 12, y + 11]
        self.create_polygon(pts, fill="#fff", outline="#000")

    def title_text(self):
        return "Virtual PC (%s)" % OS_NAMES[self.host.os_name]
