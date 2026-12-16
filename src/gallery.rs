//! Verlauf: Miniaturen der gespeicherten Schnipsel im Speicherordner.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use egui::{ColorImage, TextureHandle, TextureOptions, Ui};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

const MAX_ITEMS: usize = 40;
const THUMB: f32 = 170.0;

struct Item {
    path: PathBuf,
    name: String,
    size: Option<(u32, u32)>,
    thumb: Option<TextureHandle>,
}

#[derive(Default)]
pub struct Gallery {
    items: Vec<Item>,
    loaded: bool,
}

impl Gallery {
    /// Liest den Ordner neu ein (neueste zuerst, höchstens `MAX_ITEMS`).
    pub fn refresh(&mut self, ctx: &egui::Context, dir: &Path) {
        let mut files: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("png")))
            .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
            .collect();
        files.sort_by(|a, b| b.0.cmp(&a.0));
        files.truncate(MAX_ITEMS);
        self.items = files
            .into_iter()
            .map(|(_, path)| {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let (size, thumb) = match load_thumb(&path) {
                    Some((size, img)) => (
                        Some(size),
                        Some(ctx.load_texture(&name, img, TextureOptions::LINEAR)),
                    ),
                    None => (None, None),
                };
                Item { path, name, size, thumb }
            })
            .collect();
        self.loaded = true;
    }

    pub fn ui(&mut self, ui: &mut Ui, dir: &Path, status: &mut String) {
        if !self.loaded {
            self.refresh(ui.ctx(), dir);
        }
        ui.horizontal(|ui| {
            if ui.button("Aktualisieren").clicked() {
                self.refresh(ui.ctx(), dir);
            }
            ui.weak(format!("{} Schnipsel", self.items.len()));
        });
        if self.items.is_empty() {
            ui.add_space(8.0);
            ui.weak(format!("Noch keine Bilder in {}", dir.display()));
            return;
        }
        let mut delete: Option<usize> = None;
        let card_w = THUMB + 20.0;
        let gap = ui.spacing().item_spacing.x;
        let cols = (((ui.available_width() + gap) / (card_w + gap)) as usize).max(1);
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("verlauf").spacing([gap, gap]).show(ui, |ui| {
                for (i, item) in self.items.iter().enumerate() {
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgb(0x25, 0x29, 0x31))
                        .corner_radius(10)
                        .inner_margin(10)
                        .show(ui, |ui| {
                            ui.set_width(THUMB);
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(THUMB, THUMB * 0.65),
                                egui::Sense::hover(),
                            );
                            if let Some(tex) = &item.thumb {
                                let s = tex.size_vec2();
                                let k = (rect.width() / s.x).min(rect.height() / s.y);
                                let img = egui::Rect::from_center_size(rect.center(), s * k);
                                ui.painter().image(
                                    tex.id(),
                                    img,
                                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                    egui::Color32::WHITE,
                                );
                            }
                            let short = item.name.trim_start_matches("Lichtschnitt_").trim_end_matches(".png");
                            ui.label(egui::RichText::new(short).small());
                            if let Some((w, h)) = item.size {
                                ui.label(egui::RichText::new(format!("{w} × {h}")).small().weak());
                            }
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.spacing_mut().button_padding = egui::vec2(6.0, 3.0);
                                if ui.small_button("Öffnen").clicked() {
                                    if let Err(e) = Command::new("xdg-open").arg(&item.path).spawn() {
                                        *status = format!("xdg-open fehlgeschlagen: {e}");
                                    }
                                }
                                if ui.small_button("Kopieren").clicked() {
                                    *status = match std::fs::read(&item.path)
                                        .map_err(|e| e.to_string())
                                        .and_then(|b| crate::clipboard::copy_png(&b))
                                    {
                                        Ok(()) => "Bild kopiert".into(),
                                        Err(e) => format!("Kopieren fehlgeschlagen: {e}"),
                                    };
                                }
                                if ui.small_button("🗑").on_hover_text("Löschen").clicked() {
                                    delete = Some(i);
                                }
                            });
                        });
                    if (i + 1) % cols == 0 {
                        ui.end_row();
                    }
                }
            });
        });
        if let Some(i) = delete {
            match std::fs::remove_file(&self.items[i].path) {
                Ok(()) => {
                    self.items.remove(i);
                    *status = "Datei gelöscht".into();
                }
                Err(e) => *status = format!("Löschen fehlgeschlagen: {e}"),
            }
        }
    }
}

fn load_thumb(path: &Path) -> Option<((u32, u32), ColorImage)> {
    let pm = Pixmap::load_png(path).ok()?;
    let (w, h) = (pm.width(), pm.height());
    let k = (2.0 * THUMB / w.max(h) as f32).min(1.0);
    let (tw, th) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
    let mut out = Pixmap::new(tw, th)?;
    let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
    out.draw_pixmap(0, 0, pm.as_ref(), &paint, Transform::from_scale(k, k), None);
    let img = ColorImage::from_rgba_premultiplied([tw as usize, th as usize], out.data());
    Some(((w, h), img))
}
