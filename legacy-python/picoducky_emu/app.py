"""PicoDucky emulator GUI (Tkinter, no third-party dependencies)."""
from __future__ import annotations

import argparse
import keyword
import re
import shutil
import sys
import time
import tkinter as tk
import tkinter.font as tkfont
from pathlib import Path
from tkinter import filedialog, messagebox, ttk

from . import __version__
from .board_view import BoardView
from .desktop_view import DesktopView
from .hardware import PIN_FUNCTIONS
from .host import OS_NAMES, SPEEDS
from .runtime import Emulator

APP_DIR = Path.home() / ".picoducky-emu"
EXAMPLES_DIR = Path(__file__).resolve().parent / "examples"

C = {
    "bg": "#16171c", "panel": "#1f2127", "panel2": "#262931", "border": "#33363f", "fg": "#e3e5ea",
    "dim": "#8b909b", "accent": "#f5c542", "green": "#7bd88f", "red": "#ff6b6b", "blue": "#79b8ff",
    "orange": "#ffb454", "purple": "#c792ea", "cyan": "#7fdbca", "editor": "#1a1c22", "sel": "#3a3f4b",
}

STATUS = {
    "off": ("Unplugged", C["dim"]),
    "boot": ("Running boot.py", C["blue"]),
    "running": ("Running", C["green"]),
    "done": ("Code done — press Enter in Serial for the REPL", C["dim"]),
    "repl": ("REPL", C["cyan"]),
    "bootsel": ("BOOTSEL mode (RP2350 bootloader)", C["orange"]),
    "safe": ("Safe mode", C["orange"]),
}

PY_BUILTINS = {"print", "range", "len", "int", "str", "float", "bool", "list", "dict", "tuple", "set", "min",
               "max", "abs", "isinstance", "enumerate", "zip", "open", "input", "bytes", "bytearray", "hex",
               "ord", "chr", "round", "sum", "any", "all", "super", "property", "staticmethod", "classmethod"}
DUCKY_CMDS = {"REM", "DELAY", "STRING", "STRINGLN", "END_STRING", "END_STRINGLN", "DEFAULT_DELAY", "DEFAULTDELAY",
              "REPEAT", "LED_R", "LED_G", "LED_OFF", "WAIT_FOR_BUTTON_PRESS", "HOLD", "RELEASE", "PRINT",
              "ATTACKMODE", "REM_BLOCK", "END_REM"}
DUCKY_KEYS = {"GUI", "WINDOWS", "COMMAND", "CTRL", "CONTROL", "ALT", "SHIFT", "OPTION", "ENTER", "TAB", "ESC",
              "ESCAPE", "SPACE", "UP", "DOWN", "LEFT", "RIGHT", "UPARROW", "DOWNARROW", "LEFTARROW", "RIGHTARROW",
              "DELETE", "BACKSPACE", "HOME", "END", "INSERT", "PAGEUP", "PAGEDOWN", "CAPSLOCK", "MENU", "APP",
              "PRINTSCREEN"} | {"F%d" % i for i in range(1, 13)}


# =========================================================================== helpers
def setup_theme(root):
    style = ttk.Style(root)
    style.theme_use("clam")
    root.configure(bg=C["bg"])
    default = tkfont.nametofont("TkDefaultFont")
    default.configure(family="DejaVu Sans", size=9)
    style.configure(".", background=C["panel"], foreground=C["fg"], fieldbackground=C["panel2"],
                    bordercolor=C["border"], lightcolor=C["panel"], darkcolor=C["panel"], troughcolor=C["bg"],
                    selectbackground=C["sel"], selectforeground=C["fg"], insertcolor=C["fg"])
    style.configure("TFrame", background=C["panel"])
    style.configure("Bg.TFrame", background=C["bg"])
    style.configure("TLabel", background=C["panel"], foreground=C["fg"])
    style.configure("Dim.TLabel", foreground=C["dim"])
    style.configure("Head.TLabel", font=("DejaVu Sans", 9, "bold"), foreground=C["fg"])
    style.configure("Title.TLabel", font=("DejaVu Sans", 11, "bold"), foreground=C["accent"], background=C["bg"])
    style.configure("Status.TLabel", font=("DejaVu Sans", 9, "bold"), background=C["bg"])
    style.configure("Bar.TFrame", background=C["bg"])
    style.configure("TButton", background=C["panel2"], foreground=C["fg"], padding=(9, 4), borderwidth=1)
    style.map("TButton", background=[("active", "#30343e"), ("pressed", "#3a3f4b")])
    style.configure("Accent.TButton", background="#3a3420", foreground=C["accent"])
    style.map("Accent.TButton", background=[("active", "#4a4228")])
    style.configure("TMenubutton", background=C["panel2"], foreground=C["fg"], padding=(9, 4))
    style.configure("TCombobox", fieldbackground=C["panel2"], background=C["panel2"], foreground=C["fg"],
                    arrowcolor=C["fg"])
    style.map("TCombobox", fieldbackground=[("readonly", C["panel2"])], foreground=[("readonly", C["fg"])],
              selectbackground=[("readonly", C["panel2"])])
    root.option_add("*TCombobox*Listbox.background", C["panel2"])
    root.option_add("*TCombobox*Listbox.foreground", C["fg"])
    root.option_add("*TCombobox*Listbox.selectBackground", C["sel"])
    style.configure("TNotebook", background=C["bg"], borderwidth=0, tabmargins=(4, 4, 4, 0))
    style.configure("TNotebook.Tab", background=C["panel"], foreground=C["dim"], padding=(12, 5), borderwidth=0)
    style.map("TNotebook.Tab", background=[("selected", C["panel2"])], foreground=[("selected", C["fg"])])
    style.configure("Treeview", background=C["editor"], fieldbackground=C["editor"], foreground=C["fg"],
                    rowheight=20, borderwidth=0)
    style.configure("Treeview.Heading", background=C["panel2"], foreground=C["dim"], relief="flat")
    style.map("Treeview", background=[("selected", C["sel"])])
    style.configure("TPanedwindow", background=C["bg"])
    style.configure("Sash", sashthickness=6, background=C["bg"])
    style.configure("TCheckbutton", background=C["panel"], foreground=C["fg"])
    style.configure("Vertical.TScrollbar", background=C["panel2"], troughcolor=C["editor"], arrowcolor=C["dim"],
                    bordercolor=C["editor"])
    root.option_add("*Menu.background", C["panel2"])
    root.option_add("*Menu.foreground", C["fg"])
    root.option_add("*Menu.activeBackground", C["sel"])
    root.option_add("*Menu.activeForeground", C["fg"])


def text_widget(master, **kw):
    opts = dict(bg=C["editor"], fg=C["fg"], insertbackground=C["fg"], selectbackground=C["sel"],
                relief="flat", borderwidth=0, highlightthickness=0, wrap="word", padx=8, pady=6,
                font=("DejaVu Sans Mono", 9))
    opts.update(kw)
    return tk.Text(master, **opts)


def with_scrollbar(master, widget):
    sb = ttk.Scrollbar(master, orient="vertical", command=widget.yview)
    widget.configure(yscrollcommand=sb.set)
    sb.pack(side="right", fill="y")
    widget.pack(side="left", fill="both", expand=True)
    return sb


def ensure_default_workspace():
    ws = APP_DIR / "CIRCUITPY"
    if not ws.exists():
        ws.mkdir(parents=True)
        src = EXAMPLES_DIR / "02_button_notepad" / "code.py"
        shutil.copy(src, ws / "code.py")
        (ws / "lib").mkdir(exist_ok=True)
    return ws


def list_examples():
    items = []
    for d in sorted(EXAMPLES_DIR.iterdir()):
        if d.is_dir() and not d.name.startswith(("_", ".")):
            title = d.name.split("_", 1)[1].replace("_", " ") if "_" in d.name else d.name
            items.append((d, title))
    return items


# =========================================================================== editor
class Editor(ttk.Frame):
    def __init__(self, master, app):
        super().__init__(master)
        self.app = app
        self.path = None
        self.dirty = False
        self._disk_text = None
        self._hl_job = None

        bar = ttk.Frame(self)
        bar.pack(fill="x", padx=6, pady=(6, 4))
        self.file_var = tk.StringVar()
        self.file_box = ttk.Combobox(bar, textvariable=self.file_var, state="readonly", width=28)
        self.file_box.pack(side="left")
        self.file_box.bind("<<ComboboxSelected>>", self._choose_file)
        self.dirty_label = ttk.Label(bar, text="", style="Dim.TLabel")
        self.dirty_label.pack(side="left", padx=8)
        ttk.Button(bar, text="Save & Run  (F5)", style="Accent.TButton", command=app.run_code).pack(side="right")
        ttk.Button(bar, text="Save  (Ctrl+S)", command=self.save).pack(side="right", padx=4)

        body = ttk.Frame(self)
        body.pack(fill="both", expand=True)
        self.font = tkfont.Font(family="DejaVu Sans Mono", size=10)
        self.gutter = tk.Canvas(body, width=40, bg="#16181d", highlightthickness=0)
        self.gutter.pack(side="left", fill="y")
        self.text = text_widget(body, wrap="none", undo=True, maxundo=-1, font=self.font, tabs=(self.font.measure("    "),))
        sb = ttk.Scrollbar(body, orient="vertical", command=self._yview)
        self.text.configure(yscrollcommand=lambda a, b: (sb.set(a, b), self._draw_gutter()))
        sb.pack(side="right", fill="y")
        self.text.pack(side="left", fill="both", expand=True)

        for tag, color in (("kw", "#c792ea"), ("str", "#c3e88d"), ("com", "#697098"), ("num", "#f78c6c"),
                           ("builtin", "#82aaff"), ("deco", "#ffcb6b"), ("ducky_cmd", "#c792ea"),
                           ("ducky_key", "#ffcb6b"), ("ducky_arg", "#c3e88d")):
            self.text.tag_configure(tag, foreground=color)
        self.text.tag_configure("com", font=("DejaVu Sans Mono", 10, "italic"))
        self.text.bind("<<Modified>>", self._modified)
        self.text.bind("<Tab>", self._tab)
        self.text.bind("<Return>", self._newline)
        self.text.bind("<Configure>", lambda e: self._draw_gutter())

    def _yview(self, *args):
        self.text.yview(*args)
        self._draw_gutter()

    def _tab(self, event):
        self.text.insert("insert", "    ")
        return "break"

    def _newline(self, event):
        line = self.text.get("insert linestart", "insert")
        indent = re.match(r"[ \t]*", line).group(0)
        if line.rstrip().endswith(":"):
            indent += "    "
        self.text.insert("insert", "\n" + indent)
        self.text.see("insert")
        return "break"

    def _draw_gutter(self):
        self.gutter.delete("all")
        i = self.text.index("@0,0")
        while True:
            d = self.text.dlineinfo(i)
            if d is None:
                break
            line = i.split(".")[0]
            self.gutter.create_text(34, d[1] + 1, anchor="ne", text=line, fill="#4b5160", font=("DejaVu Sans Mono", 9))
            nxt = self.text.index("%s+1line" % i)
            if nxt == i or nxt == self.text.index("end"):
                break
            i = nxt

    def _modified(self, event=None):
        if self.text.edit_modified():
            self.text.edit_modified(False)
            current = self.text.get("1.0", "end-1c")
            self.dirty = current != self._disk_text
            self._update_label()
            if self._hl_job:
                self.after_cancel(self._hl_job)
            self._hl_job = self.after(120, self.highlight)
            self._draw_gutter()

    def _update_label(self):
        self.dirty_label.configure(text="● unsaved changes" if self.dirty else "")

    def refresh_files(self):
        project = self.app.emu.project
        if project is None:
            return
        files = project.editable_files()
        names = []
        self._file_map = {}
        for f in files:
            try:
                label = f.relative_to(project.root).as_posix()
            except ValueError:
                label = str(f)
            names.append(label)
            self._file_map[label] = f
        self.file_box.configure(values=names)
        if self.path is not None:
            for label, f in self._file_map.items():
                if f == self.path:
                    self.file_var.set(label)

    def _choose_file(self, event=None):
        target = self._file_map.get(self.file_var.get())
        if target is None or target == self.path:
            return
        if self.dirty and not messagebox.askyesno("Unsaved changes", "Discard unsaved changes to %s?" % self.path.name):
            self.refresh_files()
            return
        self.load(target)

    def load(self, path):
        self.path = Path(path)
        try:
            content = self.path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            content = ""
        self._disk_text = content
        self.text.delete("1.0", "end")
        self.text.insert("1.0", content)
        self.text.edit_reset()
        self.text.edit_modified(False)
        self.dirty = False
        self._update_label()
        self.refresh_files()
        self.highlight()
        self._draw_gutter()

    def reload_if_changed_on_disk(self):
        if self.path is None or self.dirty:
            return
        try:
            content = self.path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            return
        if content != self._disk_text:
            pos = self.text.index("insert")
            top = self.text.yview()[0]
            self.load(self.path)
            self.text.mark_set("insert", pos)
            self.text.yview_moveto(top)

    def save(self):
        if self.path is None:
            return False
        content = self.text.get("1.0", "end-1c")
        try:
            self.path.write_text(content, encoding="utf-8")
        except OSError as exc:
            messagebox.showerror("Save failed", str(exc))
            return False
        self._disk_text = content
        self.dirty = False
        self._update_label()
        return True

    def highlight(self):
        self._hl_job = None
        t = self.text
        for tag in ("kw", "str", "com", "num", "builtin", "deco", "ducky_cmd", "ducky_key", "ducky_arg"):
            t.tag_remove(tag, "1.0", "end")
        src = t.get("1.0", "end-1c")
        if len(src) > 200_000:
            return
        is_ducky = self.path is not None and self.app.emu.project is not None and self.app.emu.project.is_ducky(self.path)
        if is_ducky:
            for n, line in enumerate(src.split("\n"), start=1):
                stripped = line.strip()
                if not stripped:
                    continue
                word = stripped.split()[0]
                start = line.index(word)
                if word.upper() == "REM":
                    t.tag_add("com", "%d.%d" % (n, start), "%d.end" % n)
                elif word.upper() in DUCKY_CMDS:
                    t.tag_add("ducky_cmd", "%d.%d" % (n, start), "%d.%d" % (n, start + len(word)))
                    if word.upper() in ("STRING", "STRINGLN", "PRINT"):
                        t.tag_add("ducky_arg", "%d.%d" % (n, start + len(word)), "%d.end" % n)
                else:
                    col = 0
                    for tok in line.split(" "):
                        if tok.upper() in DUCKY_KEYS:
                            t.tag_add("ducky_key", "%d.%d" % (n, col), "%d.%d" % (n, col + len(tok)))
                        col += len(tok) + 1
            return
        pattern = re.compile(
            r"(?P<com>#[^\n]*)|(?P<str>[rbfu]{0,2}(\"\"\"[\s\S]*?\"\"\"|'''[\s\S]*?'''|\"[^\"\n]*\"|'[^'\n]*'))"
            r"|(?P<deco>@\w+)|(?P<num>\b\d[\d_]*(\.\d+)?\b|\b0x[0-9a-fA-F]+\b)|(?P<word>\b[A-Za-z_]\w*\b)")
        for m in pattern.finditer(src):
            kind = m.lastgroup
            if kind == "word":
                word = m.group("word")
                if keyword.iskeyword(word):
                    kind = "kw"
                elif word in PY_BUILTINS:
                    kind = "builtin"
                else:
                    continue
            t.tag_add(kind, "1.0+%dc" % m.start(), "1.0+%dc" % m.end())


# =========================================================================== app
class App:
    def __init__(self, root, initial=None):
        self.root = root
        self.emu = Emulator()
        root.title("PicoDucky Emulator")
        root.geometry("1440x900")
        root.minsize(1100, 700)
        setup_theme(root)
        self._log_last_id = 0
        self._log_last_text = None
        self._log_version = -1
        self._usb_text = None
        self._files_version = -1
        self._hist = []
        self._hist_i = 0
        self._build()
        self._bind_keys()

        target = Path(initial).expanduser() if initial else ensure_default_workspace()
        self.open_path(target, plug=True)
        self.root.after(30, self._tick)

    # ------------------------------------------------------------------ layout
    def _build(self):
        root = self.root
        top = ttk.Frame(root, style="Bar.TFrame")
        top.pack(fill="x", padx=10, pady=(8, 4))
        ttk.Label(top, text="◆ PicoDucky Emulator", style="Title.TLabel").pack(side="left", padx=(0, 14))
        ttk.Button(top, text="Open File…", command=self.open_file_dialog).pack(side="left")
        ttk.Button(top, text="Open Folder…", command=self.open_folder_dialog).pack(side="left", padx=4)
        ex = ttk.Menubutton(top, text="Examples")
        menu = tk.Menu(ex, tearoff=False)
        for path, title in list_examples():
            menu.add_command(label=title, command=lambda p=path: self.open_example(p))
        ex["menu"] = menu
        ex.pack(side="left")
        ttk.Separator(top, orient="vertical").pack(side="left", fill="y", padx=10)
        ttk.Button(top, text="▶ Run  F5", style="Accent.TButton", command=self.run_code).pack(side="left")
        ttk.Button(top, text="■ Stop", command=self.emu.ctrl_c).pack(side="left", padx=4)
        ttk.Button(top, text="⟲ Reset", command=lambda: self.emu.reset("RESET_PIN")).pack(side="left")
        self.plug_btn = ttk.Button(top, text="Unplug", command=self.toggle_plug)
        self.plug_btn.pack(side="left", padx=4)
        self.status = ttk.Label(top, text="", style="Status.TLabel")
        self.status.pack(side="left", padx=14)
        self.path_label = ttk.Label(top, text="", style="Dim.TLabel", background=C["bg"])
        self.path_label.pack(side="right")

        main = ttk.PanedWindow(root, orient="horizontal")
        main.pack(fill="both", expand=True, padx=10, pady=(0, 10))

        left = ttk.PanedWindow(main, orient="vertical")
        main.add(left, weight=5)
        board_frame = ttk.Frame(left)
        self.board = BoardView(board_frame, self.emu, height=300)
        self.board.pack(fill="both", expand=True)
        left.add(board_frame, weight=2)

        pc = ttk.Frame(left)
        head = ttk.Frame(pc)
        head.pack(fill="x", padx=8, pady=(6, 4))
        self.pc_title = ttk.Label(head, text="Virtual PC", style="Head.TLabel")
        self.speed_var = tk.StringVar(value="Realistic")
        sp = ttk.Combobox(head, textvariable=self.speed_var, values=list(SPEEDS), state="readonly", width=10)
        sp.pack(side="right")
        sp.bind("<<ComboboxSelected>>", lambda e: self.emu.host.set_speed(SPEEDS[self.speed_var.get()]))
        ttk.Label(head, text="App launch speed", style="Dim.TLabel").pack(side="right", padx=(10, 4))
        self.os_var = tk.StringVar(value=OS_NAMES["windows"])
        osb = ttk.Combobox(head, textvariable=self.os_var, values=list(OS_NAMES.values()), state="readonly", width=10)
        osb.pack(side="right")
        osb.bind("<<ComboboxSelected>>", self._os_changed)
        ttk.Label(head, text="Host OS", style="Dim.TLabel").pack(side="right", padx=(10, 4))
        ttk.Button(head, text="Reset PC", command=self.emu.host.reset_desktop).pack(side="right", padx=4)
        self.pc_title.pack(side="left", fill="x", expand=True)
        self.desktop = DesktopView(pc, self.emu.host)
        self.desktop.pack(fill="both", expand=True, padx=8, pady=(0, 4))
        leds = ttk.Frame(pc)
        leds.pack(fill="x", padx=8, pady=(0, 6))
        ttk.Label(leds, text="Host keyboard LEDs (click to toggle):", style="Dim.TLabel").pack(side="left")
        self.led_btns = {}
        for bit, name in ((1, "Num Lock"), (2, "Caps Lock"), (4, "Scroll Lock")):
            b = tk.Label(leds, text="● " + name, bg=C["panel"], fg=C["dim"], cursor="hand2", padx=6)
            b.pack(side="left")
            b.bind("<Button-1>", lambda e, bit=bit: self.emu.host.toggle_led(bit))
            self.led_btns[bit] = b
        left.add(pc, weight=3)

        right = ttk.PanedWindow(main, orient="vertical")
        main.add(right, weight=4)
        nb_top = ttk.Notebook(right)
        right.add(nb_top, weight=3)
        self.editor = Editor(nb_top, self)
        nb_top.add(self.editor, text="Code")
        usb = ttk.Frame(nb_top)
        self.usb_text = text_widget(usb, wrap="none")
        with_scrollbar(usb, self.usb_text)
        nb_top.add(usb, text="USB")
        gpio = ttk.Frame(nb_top)
        self.gpio = ttk.Treeview(gpio, columns=("fn", "mode", "level", "pull"), show="tree headings", height=10)
        self.gpio.heading("#0", text="Pin")
        self.gpio.column("#0", width=60, stretch=False)
        for col, title, width in (("fn", "PicoDucky function", 190), ("mode", "Mode", 90), ("level", "Level / duty", 150),
                                  ("pull", "Pull", 60)):
            self.gpio.heading(col, text=title)
            self.gpio.column(col, width=width, stretch=col == "fn")
        with_scrollbar(gpio, self.gpio)
        nb_top.add(gpio, text="GPIO")
        about = ttk.Frame(nb_top)
        about_text = text_widget(about)
        with_scrollbar(about, about_text)
        about_text.insert("1.0", ABOUT)
        about_text.configure(state="disabled")
        nb_top.add(about, text="Help")

        nb_bot = ttk.Notebook(right)
        right.add(nb_bot, weight=2)
        serial = ttk.Frame(nb_bot)
        nb_bot.add(serial, text="Serial")
        sbar = ttk.Frame(serial)
        sbar.pack(fill="x", side="bottom", padx=6, pady=6)
        self.chan_var = tk.StringVar(value="console")
        ttk.Combobox(sbar, textvariable=self.chan_var, values=["console", "data"], state="readonly",
                     width=8).pack(side="left")
        self.entry = tk.Entry(sbar, bg=C["panel2"], fg=C["fg"], insertbackground=C["fg"], relief="flat",
                              font=("DejaVu Sans Mono", 10), highlightthickness=1, highlightbackground=C["border"],
                              highlightcolor=C["accent"])
        self.entry.pack(side="left", fill="x", expand=True, padx=6, ipady=3)
        self.entry.bind("<Return>", self._send_line)
        self.entry.bind("<Up>", lambda e: self._history(-1))
        self.entry.bind("<Down>", lambda e: self._history(1))
        self.entry.bind("<Control-c>", lambda e: (self.emu.ctrl_c(), "break")[1])
        self.entry.bind("<Control-d>", lambda e: (self.emu.ctrl_d(), "break")[1])
        ttk.Button(sbar, text="Ctrl+C", command=self.emu.ctrl_c).pack(side="left")
        ttk.Button(sbar, text="Ctrl+D", command=self.emu.ctrl_d).pack(side="left", padx=4)
        ttk.Button(sbar, text="Clear", command=lambda: self.serial.delete("1.0", "end")).pack(side="left")
        sframe = ttk.Frame(serial)
        sframe.pack(fill="both", expand=True)
        self.serial = text_widget(sframe, wrap="char")
        with_scrollbar(sframe, self.serial)
        for tag, color in (("sys", C["dim"]), ("err", C["red"]), ("boot", C["blue"]), ("ducky", "#9aa0aa"),
                           ("echo", C["cyan"]), ("data", C["purple"]), ("console", C["fg"])):
            self.serial.tag_configure(tag, foreground=color)
        self.serial.bind("<Key>", self._serial_key)

        log = ttk.Frame(nb_bot)
        nb_bot.add(log, text="Host log (HID)")
        lbar = ttk.Frame(log)
        lbar.pack(fill="x", side="bottom", padx=6, pady=4)
        ttk.Label(lbar, text="Every USB HID report the virtual PC received, decoded. Times are since the device connected.",
                  style="Dim.TLabel").pack(side="left")
        ttk.Button(lbar, text="Clear", command=self._clear_log).pack(side="right")
        lframe = ttk.Frame(log)
        lframe.pack(fill="both", expand=True)
        self.log = text_widget(lframe, wrap="word")
        with_scrollbar(lframe, self.log)
        for tag, color in (("key", C["blue"]), ("type", C["fg"]), ("warn", C["orange"]), ("cmd", C["red"]),
                           ("mouse", "#82aaff"), ("media", C["purple"]), ("usb", C["cyan"]), ("info", C["dim"]),
                           ("raw", C["dim"]), ("time", "#5c6370")):
            self.log.tag_configure(tag, foreground=color)
        self.log.configure(state="disabled")
        self.nb_bot = nb_bot
        self.main_pane = main
        self.root.after(50, lambda: main.sashpos(0, int(self.root.winfo_width() * 0.53)))

    def _bind_keys(self):
        r = self.root
        r.bind("<F5>", lambda e: self.run_code())
        r.bind("<Control-s>", lambda e: (self.editor.save(), "break")[1])
        r.bind("<Control-o>", lambda e: self.open_file_dialog())
        r.bind("<Control-O>", lambda e: self.open_folder_dialog())
        r.protocol("WM_DELETE_WINDOW", self._quit)

    # ------------------------------------------------------------------ actions
    def open_path(self, path, plug=False):
        path = Path(path).resolve()
        if path.is_dir():
            self.emu.open_project(path)
            code = self.emu.project.code_path()
        else:
            self.emu.open_project(path.parent, path)
            code = path
        self.path_label.configure(text=str(self.emu.project.root))
        self.editor.path = None
        if code is not None:
            self.editor.load(code)
        else:
            new = self.emu.project.root / "code.py"
            self.editor.path = new
            self.editor.text.delete("1.0", "end")
            self.editor.text.insert("1.0", "# New code.py\nprint('Hello from PicoDucky!')\n")
            self.editor._disk_text = None
            self.editor.dirty = True
            self.editor._update_label()
        self.editor.refresh_files()
        self._files_version = self.emu.files_version
        if plug and not self.emu.plugged:
            self.emu.plug()

    def open_file_dialog(self):
        if not self._confirm_discard():
            return
        path = filedialog.askopenfilename(
            title="Open code.py or payload",
            filetypes=[("CircuitPython / DuckyScript", "*.py *.txt *.dd"), ("All files", "*.*")])
        if path:
            self.open_path(path)

    def open_folder_dialog(self):
        if not self._confirm_discard():
            return
        path = filedialog.askdirectory(title="Open a CIRCUITPY folder (with code.py, boot.py, lib/)")
        if path:
            self.open_path(path)

    def open_example(self, src):
        if not self._confirm_discard():
            return
        dest = APP_DIR / "examples" / src.name
        if dest.exists():
            differs = any((dest / f.name).read_bytes() != f.read_bytes() for f in src.iterdir()
                          if f.is_file() and (dest / f.name).exists())
            if differs and not messagebox.askyesno(
                    "Example", "You've edited this example before.\n\nYes = restore the original\nNo = open your edited copy"):
                self.open_path(dest)
                return
            shutil.rmtree(dest)
        shutil.copytree(src, dest)
        self.open_path(dest)

    def _confirm_discard(self):
        if self.editor.dirty:
            return messagebox.askyesno("Unsaved changes", "Discard unsaved changes to %s?" % self.editor.path.name)
        return True

    def run_code(self):
        if self.editor.dirty:
            if not self.editor.save():
                return
        self.editor.refresh_files()
        self.emu.run()

    def toggle_plug(self):
        if self.emu.plugged:
            self.emu.unplug()
        else:
            self.emu.plug()

    def _os_changed(self, event=None):
        name = {v: k for k, v in OS_NAMES.items()}[self.os_var.get()]
        self.emu.host.set_os(name)

    def _clear_log(self):
        self.emu.host.clear_log()
        self.log.configure(state="normal")
        self.log.delete("1.0", "end")
        self.log.configure(state="disabled")
        self._log_last_id = 0
        self._log_last_text = None

    def _send_line(self, event=None):
        line = self.entry.get()
        self.entry.delete(0, "end")
        if line:
            self._hist.append(line)
        self._hist_i = len(self._hist)
        channel = self.chan_var.get()
        if channel == "console":
            self._append_serial(line + "\n", "echo")
        else:
            self._append_serial("[to data port] %s\n" % line, "echo")
        self.emu.send_input(channel, (line + "\n").encode())
        return "break"

    def _history(self, step):
        if not self._hist:
            return "break"
        self._hist_i = max(0, min(len(self._hist), self._hist_i + step))
        self.entry.delete(0, "end")
        if self._hist_i < len(self._hist):
            self.entry.insert(0, self._hist[self._hist_i])
        return "break"

    def _serial_key(self, event):
        if event.keysym in ("c", "C") and event.state & 0x4:
            return None  # allow copying text out of the console
        self.entry.focus_set()
        if event.char and event.char.isprintable():
            self.entry.insert("end", event.char)
        elif event.keysym == "Return":
            self._send_line()
        return "break"

    def _append_serial(self, text, tag):
        at_end = self.serial.yview()[1] > 0.98
        self.serial.insert("end", text, tag)
        lines = int(self.serial.index("end-1c").split(".")[0])
        if lines > 5000:
            self.serial.delete("1.0", "%d.0" % (lines - 4000))
        if at_end:
            self.serial.see("end")

    def _quit(self):
        if self.editor.dirty and not messagebox.askyesno("Quit", "Quit without saving %s?" % self.editor.path.name):
            return
        self.emu.unplug(quiet=True)
        self.root.destroy()

    # ------------------------------------------------------------------ periodic refresh
    def _tick(self):
        try:
            self.emu.poll()
            self._pump_serial()
            self.board.update_view()
            self.desktop.redraw()
            self._refresh_log()
            self._refresh_status()
            if self.emu.files_version != self._files_version:
                self._files_version = self.emu.files_version
                self.editor.reload_if_changed_on_disk()
                self.editor.refresh_files()
        except Exception as exc:  # keep the UI alive no matter what
            print("UI tick error:", repr(exc), file=sys.stderr)
        self.root.after(33, self._tick)

    def _pump_serial(self):
        items = self.emu.drain_output()
        if not items:
            return
        merged = []
        for text, tag in items:
            if merged and merged[-1][1] == tag:
                merged[-1][0] += text
            else:
                merged.append([text, tag])
        for text, tag in merged:
            self._append_serial(text, tag)

    def _refresh_log(self):
        host = self.emu.host
        if host.log_version == self._log_version:
            return
        self._log_version = host.log_version
        with host.lock:
            entries = [dict(e) for e in host.log[-400:]]
        self.log.configure(state="normal")
        at_end = self.log.yview()[1] > 0.98
        for e in entries:
            if e["id"] < self._log_last_id:
                continue
            line_tag = e["kind"]
            if e["id"] == self._log_last_id:
                if e["text"] == self._log_last_text:
                    continue
                self.log.delete("end-2l linestart", "end-1c")
            self.log.insert("end", "%8.3fs  " % e["t"], "time")
            label = {"key": "KEY  ", "type": "TYPE ", "warn": "WARN ", "cmd": "RUN  ", "mouse": "MOUSE",
                     "media": "MEDIA", "usb": "USB  ", "info": "PC   ", "raw": "HID  "}.get(e["kind"], "     ")
            self.log.insert("end", label + "  ", line_tag)
            self.log.insert("end", e["text"] + "\n", line_tag)
            self._log_last_id = e["id"]
            self._log_last_text = e["text"]
        lines = int(self.log.index("end-1c").split(".")[0])
        if lines > 3000:
            self.log.delete("1.0", "%d.0" % (lines - 2500))
        if at_end:
            self.log.see("end")
        self.log.configure(state="disabled")

    def _refresh_status(self):
        emu = self.emu
        mode = emu.mode
        text, color = STATUS.get(mode, (mode, C["fg"]))
        if mode == "running" and emu.awaiting_input:
            text, color = "Waiting for input() — type in the Serial tab", C["accent"]
        if mode == "done" and emu.last_error:
            text, color = "Stopped with error: " + emu.last_error[:60], C["red"]
        project = emu.project
        if mode in ("running", "done") and project is not None:
            code = project.code_path()
            if code is not None and mode == "running":
                text = "Running " + code.name
        self.status.configure(text="● " + text, foreground=color)
        self.plug_btn.configure(text="Unplug" if emu.plugged else "Plug in")
        self.pc_title.configure(text=self.desktop.title_text())
        for bit, label in self.led_btns.items():
            label.configure(fg=C["green"] if emu.host.leds & bit else C["dim"])
        now = time.monotonic()
        if getattr(self, "_slow_at", 0) < now:
            self._slow_at = now + 0.25
            usb = emu.usb_report_text()
            if usb != self._usb_text:
                self._usb_text = usb
                self.usb_text.configure(state="normal")
                self.usb_text.delete("1.0", "end")
                self.usb_text.insert("1.0", usb)
                self.usb_text.configure(state="disabled")
            self._refresh_gpio()

    def _refresh_gpio(self):
        hw = self.emu.hw
        rows = []
        with hw.lock:
            for n, p in enumerate(hw.pins):
                if p.mode is None and n not in PIN_FUNCTIONS:
                    continue
                mode = {"in": "input", "out": "output", "od": "open-drain", "pwm": "PWM", None: "—"}[p.mode]
                if p.mode == "pwm":
                    level = "%5.1f%% @ %d Hz" % (p.duty / 655.35, p.frequency)
                elif p.mode in ("out", "od"):
                    level = "HIGH" if p.value else "LOW"
                elif p.mode == "in":
                    level = "reads " + ("HIGH" if hw.read(n) else "LOW")
                else:
                    level = ""
                if n == 11:
                    level += "   (button %s)" % ("pressed" if hw.button_pressed else "released")
                rows.append(("GP%d" % n, PIN_FUNCTIONS.get(n, "not connected"), mode, level, p.pull or ""))
        existing = self.gpio.get_children()
        if len(existing) != len(rows):
            self.gpio.delete(*existing)
            for r in rows:
                self.gpio.insert("", "end", text=r[0], values=r[1:])
        else:
            for item, r in zip(existing, rows):
                if self.gpio.item(item, "text") != r[0] or tuple(self.gpio.item(item, "values")) != r[1:]:
                    self.gpio.item(item, text=r[0], values=r[1:])


ABOUT = """PicoDucky Emulator

Run PicoDucky code without the board. Your code runs against an emulation of
CircuitPython 9 on the Raspberry Pi Pico 2 / RP2350 build, with the PicoDucky's
wiring:

  GP11            programmable button (to GND, use Pull.UP)
  GP12/13/14      LED1 red/green/blue  (common anode: LOW = on, use invert_pwm=True)
  GP19/20/21      LED0 red/green/blue
  B               BOOTSEL (only read while the board powers up)

HOW TO USE
  * Open File... / Open Folder...: point it at code.py, a payload (.dd), or a
    whole CIRCUITPY folder (code.py + boot.py + lib/ + settings.toml).
  * Saving any file reloads code.py automatically (like the real CIRCUITPY drive).
    You can edit in the built-in editor or in your own editor.
  * Click or hold the board's button, or focus the board and hold Space.
    Right-click latches it pressed.
  * The Virtual PC receives your USB HID reports. Keystrokes, shortcuts,
    mouse moves and media keys show up on its screen and in the Host log.
  * App launch speed simulates how long the PC takes to open Run / Notepad /
    Terminal. If your payload types before a window has opened, the keystrokes
    are LOST, just like on a real computer. Try "Slow PC" to stress-test your delays.
  * Serial: print() output, input(), tracebacks and the REPL (press Enter after
    "Code done running"). Ctrl+C stops code, Ctrl+D reloads.
  * Reset re-runs boot.py. Click B to hold it, then press Reset to see BOOTSEL mode.

EMULATED MODULES
  board, digitalio, pwmio, microcontroller, time, usb_hid, usb_cdc, usb_midi,
  storage, supervisor, keypad, rainbowio, rtc, os, sys, gc, micropython,
  traceback, plus the libraries adafruit_hid, adafruit_rgbled,
  adafruit_debouncer and adafruit_ticks (you don't need lib/ copies).
  Pure-Python (.py) libraries in lib/ also work. Compiled .mpy libraries can't
  run, so use the .py versions from the Adafruit bundle.

DUCKYSCRIPT
  payload.dd (or any .dd file) runs through a built-in DuckyScript 1.0
  interpreter: REM, DELAY, STRING, STRINGLN, DEFAULT_DELAY, REPEAT, key combos,
  HOLD/RELEASE, plus LED_R / LED_G / LED_OFF and WAIT_FOR_BUTTON_PRESS (GP11).

NOT EMULATED
  UF2 firmware images (C/C++ Pico SDK builds such as PicoFIDO or the USB webcam
  project), PIO, and cycle-accurate timing. The virtual PC never executes the
  commands your payload types. It records them in the Host log.
"""


def main(argv=None):
    parser = argparse.ArgumentParser(prog="picoducky-emu", description="PicoDucky emulator")
    parser.add_argument("path", nargs="?", help="code.py, a .dd payload, or a CIRCUITPY folder")
    parser.add_argument("--version", action="version", version=__version__)
    args = parser.parse_args(argv)
    if sys.platform == "win32":
        try:
            import ctypes
            ctypes.windll.shcore.SetProcessDpiAwareness(1)
        except Exception:
            pass
    root = tk.Tk()
    App(root, args.path)
    root.mainloop()


if __name__ == "__main__":
    main()
