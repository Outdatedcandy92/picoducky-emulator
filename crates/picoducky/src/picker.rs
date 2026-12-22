//! Firmware file picker. Windows uses the native dialog; on Linux (where a
//! portal / GTK may be missing, e.g. WSL) a small built-in browser is used.

use std::path::{Path, PathBuf};

use egui::{RichText, Ui};

use crate::theme::Pal;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PickMode {
    Firmware,
    Project,
}

pub struct Picker {
    pub open: bool,
    pub mode: PickMode,
    dir: PathBuf,
    entries: Vec<(String, PathBuf, bool)>,
    path_text: String,
}

impl Default for Picker {
    fn default() -> Self {
        let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from);
        let mut p = Self {
            open: false,
            mode: PickMode::Firmware,
            dir: home,
            entries: Vec::new(),
            path_text: String::new(),
        };
        p.refresh();
        p
    }
}

impl Picker {
    /// Open a native dialog where available; returns a path immediately in
    /// that case, otherwise shows the built-in browser.
    pub fn request(&mut self) -> Option<PathBuf> {
        self.mode = PickMode::Firmware;
        #[cfg(windows)]
        {
            return rfd::FileDialog::new()
                .add_filter("RP2350 firmware", &["uf2", "elf"])
                .set_title("Flash firmware to the PicoDucky")
                .pick_file();
        }
        #[cfg(not(windows))]
        {
            self.refresh();
            self.open = true;
            None
        }
    }

    /// Pick a project folder (or a single file) to copy onto CIRCUITPY.
    pub fn request_project(&mut self) -> Option<PathBuf> {
        self.mode = PickMode::Project;
        #[cfg(windows)]
        {
            return rfd::FileDialog::new()
                .set_title("Folder to copy onto CIRCUITPY")
                .pick_folder();
        }
        #[cfg(not(windows))]
        {
            self.refresh();
            self.open = true;
            None
        }
    }

    pub fn set_dir(&mut self, dir: &Path) {
        if dir.is_dir() {
            self.dir = dir.to_path_buf();
            self.refresh();
        }
    }

    fn refresh(&mut self) {
        self.path_text = self.dir.display().to_string();
        let mut v: Vec<(String, PathBuf, bool)> = std::fs::read_dir(&self.dir)
            .map(|rd| {
                rd.filter_map(Result::ok)
                    .filter_map(|e| {
                        let name = e.file_name().to_string_lossy().to_string();
                        if name.starts_with('.') {
                            return None;
                        }
                        let path = e.path();
                        let is_dir = path.is_dir();
                        let ext = path.extension().map(|x| x.to_string_lossy().to_lowercase());
                        let fw = matches!(ext.as_deref(), Some("uf2" | "elf"));
                        if is_dir
                            || (fw && self.mode == PickMode::Firmware)
                            || self.mode == PickMode::Project
                        {
                            Some((name, path, is_dir))
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        v.sort_by(|a, b| {
            b.2.cmp(&a.2)
                .then(a.0.to_lowercase().cmp(&b.0.to_lowercase()))
        });
        self.entries = v;
    }

    /// Draw the browser (if open). Returns the chosen file.
    pub fn ui(&mut self, ctx: &egui::Context, p: &Pal) -> Option<PathBuf> {
        if !self.open {
            return None;
        }
        let mut chosen = None;
        let modal = egui::Modal::new(egui::Id::unique("fw-picker")).show(ctx, |ui: &mut Ui| {
            ui.set_width(560.0);
            if self.mode == PickMode::Firmware {
                ui.heading("Flash firmware");
                ui.label(RichText::new("Pick a .uf2 (or .elf) built for the RP2350 / Pico 2.").color(p.text2));
            } else {
                ui.heading("Copy to CIRCUITPY");
                ui.label(RichText::new("Open your project folder (code.py, lib/…) and press \"Copy this folder\", or click a single file.").color(p.text2));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Up").on_hover_text("Parent folder").clicked()
                    && let Some(parent) = self.dir.parent().map(Path::to_path_buf)
                {
                    self.set_dir(&parent);
                }
                if ui.button("Home").clicked()
                    && let Some(h) = std::env::var_os("HOME")
                {
                    self.set_dir(Path::new(&h));
                }
                let resp = ui.add(egui::TextEdit::singleline(&mut self.path_text).desired_width(f32::INFINITY));
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    let pth = PathBuf::from(self.path_text.trim());
                    if pth.is_file() {
                        chosen = Some(pth);
                    } else {
                        self.set_dir(&pth);
                    }
                }
            });
            ui.add_space(6.0);
            egui::Frame::new()
                .fill(p.window)
                .corner_radius(8)
                .inner_margin(6)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, false]).show(ui, |ui| {
                        if self.entries.is_empty() {
                            ui.label(RichText::new("No folders or .uf2 files here").color(p.text3));
                        }
                        let mut go = None;
                        for (name, path, is_dir) in &self.entries {
                            let icon = if *is_dir { "📁" } else { "▣" };
                            let r = ui.add(
                                egui::Button::new(RichText::new(format!("{icon}  {name}")).color(if *is_dir { p.text } else { p.accent }))
                                    .frame(false)
                                    .min_size(egui::vec2(ui.available_width(), 22.0)),
                            );
                            if r.clicked() {
                                go = Some((path.clone(), *is_dir));
                            }
                        }
                        if let Some((path, is_dir)) = go {
                            if is_dir {
                                self.set_dir(&path);
                            } else {
                                chosen = Some(path);
                            }
                        }
                    });
                });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Tip: you can also drop a .uf2 file onto the window.").color(p.text3).small());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.mode == PickMode::Project && crate::widgets::button(ui, "Copy this folder", true, p).clicked() {
                        chosen = Some(self.dir.clone());
                    }
                    if crate::widgets::button(ui, "Cancel", false, p).clicked() {
                        self.open = false;
                    }
                });
            });
        });
        if modal.should_close() {
            self.open = false;
        }
        if let Some(c) = &chosen {
            self.open = false;
            if c.is_file()
                && let Some(parent) = c.parent()
            {
                self.dir = parent.to_path_buf();
            }
        }
        chosen
    }
}
