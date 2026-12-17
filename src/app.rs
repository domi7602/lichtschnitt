//! Oberfläche und Zustandsmaschine: Auswahl → Bearbeiten → Ergebnis.
//! Gezeichnet wird mit egui auf einem eingefrorenen Bildschirmfoto; der
//! Export läuft über `render` mit derselben Shape-Liste.

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use chrono::Local;
use egui::{
    pos2, vec2, Align2, Color32, Context, CursorIcon, FontId, Frame, Id, Pos2, Rect as EguiRect,
    Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, ViewportBuilder,
};

use crate::capture::ScreenImage;
use crate::clipboard;
use crate::config::Config;
use crate::export;
use crate::geometry::{Handle, Pt, Rect};
use crate::ocr;
use crate::render::{self, FontData};
use crate::shapes::{
    arrow_geometry, marker_width, Rgb, Shape, Tool, MARKER_ALPHA, MOSAIC_BLOCK, PALETTE,
};

const ACCENT: Color32 = Color32::from_rgb(92, 168, 255);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Selecting,
    Editing,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Copy,
    Save,
    Ocr,
    Reselect,
    Close,
    Undo,
    Redo,
}

enum Active {
    Rect { start: Pt, cur: Pt },
    Ellipse { start: Pt, cur: Pt },
    Arrow { from: Pt, to: Pt },
    Pen { points: Vec<Pt> },
    Marker { points: Vec<Pt> },
    Mosaic { start: Pt, cur: Pt },
}

enum SelDrag {
    Move { origin_sel: Rect, origin_px: Pt },
    Resize(Handle),
}

struct TextInput {
    pos: Pt,
    text: String,
    size: f32,
}

struct Toast {
    text: String,
    until: Instant,
    error: bool,
}

pub struct App {
    screen: ScreenImage,
    config: Config,
    font: Option<FontData>,
    screen_tex: Option<TextureHandle>,
    stage: Stage,
    sel: Option<Rect>,
    drag_start: Option<Pt>,
    sel_drag: Option<SelDrag>,
    tool: Option<Tool>,
    color_idx: usize,
    width: f32,
    shapes: Vec<Shape>,
    redo: Vec<Shape>,
    active: Option<Active>,
    text_input: Option<TextInput>,
    text_focus: bool,
    text_commit: bool,
    ocr_rx: Option<Receiver<Result<String, String>>>,
    ocr_panel: Option<String>,
    toast: Option<Toast>,
    toolbar_size: Vec2,
    exit_at: Option<Instant>,
    queued: Option<Action>,
    pub should_exit: bool,
}

fn color32(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb.r, rgb.g, rgb.b)
}

fn color32_alpha(rgb: Rgb, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        rgb.r,
        rgb.g,
        rgb.b,
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

fn stroke(width: f32, color: Color32) -> Stroke {
    Stroke::new(width, color)
}

fn handle_cursor(h: Handle) -> CursorIcon {
    match h {
        Handle::TopLeft | Handle::BottomRight => CursorIcon::ResizeNwSe,
        Handle::TopRight | Handle::BottomLeft => CursorIcon::ResizeNeSw,
        Handle::Top | Handle::Bottom => CursorIcon::ResizeVertical,
        Handle::Left | Handle::Right => CursorIcon::ResizeHorizontal,
    }
}

fn tool_hint(tool: Tool) -> &'static str {
    match tool {
        Tool::Rect => "Rechteck zeichnen",
        Tool::Ellipse => "Ellipse zeichnen",
        Tool::Arrow => "Pfeil zeichnen",
        Tool::Pen => "Freihand zeichnen",
        Tool::Marker => "Textmarker (halbtransparent)",
        Tool::Text => "Text setzen (klicken)",
        Tool::Mosaic => "Bereich verpixeln (unkenntlich machen)",
    }
}

impl App {
    pub fn new(screen: ScreenImage, config: Config, start_full: bool) -> Self {
        let font = match FontData::load() {
            Ok(font) => Some(font),
            Err(err) => {
                eprintln!("lichtschnitt: {err}");
                None
            }
        };
        let (stage, sel) = if start_full {
            (
                Stage::Editing,
                Some(Rect::new(
                    0.0,
                    0.0,
                    screen.width as f32,
                    screen.height as f32,
                )),
            )
        } else {
            (Stage::Selecting, None)
        };
        Self {
            screen,
            config,
            font,
            screen_tex: None,
            stage,
            sel,
            drag_start: None,
            sel_drag: None,
            tool: None,
            color_idx: 0,
            width: 3.0,
            shapes: Vec::new(),
            redo: Vec::new(),
            active: None,
            text_input: None,
            text_focus: false,
            text_commit: false,
            ocr_rx: None,
            ocr_panel: None,
            toast: None,
            toolbar_size: vec2(640.0, 76.0),
            exit_at: None,
            queued: None,
            should_exit: false,
        }
    }

    pub fn viewport(&self) -> ViewportBuilder {
        ViewportBuilder::default()
            .with_title("Lichtschnitt")
            .with_app_id("lichtschnitt")
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top()
            .with_position([0.0, 0.0])
            .with_inner_size([self.screen.width as f32, self.screen.height as f32])
    }

    pub fn screen_size(&self) -> (u32, u32) {
        (self.screen.width, self.screen.height)
    }

    // ---------------------------------------------------------------- Panels

    fn toast_msg(&mut self, text: String, duration: Duration) {
        self.toast = Some(Toast {
            text,
            until: Instant::now() + duration,
            error: false,
        });
    }

    fn toast_error(&mut self, text: String) {
        self.toast = Some(Toast {
            text,
            until: Instant::now() + Duration::from_secs(6),
            error: true,
        });
    }

    // ------------------------------------------------------------------ UI

    pub fn ui(&mut self, root: &mut Ui) {
        let ctx = root.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let sw = self.screen.width as f32;
        let sh = self.screen.height as f32;
        if self.screen_tex.is_none() {
            let img = egui::ColorImage::from_rgba_unmultiplied(
                [self.screen.width as usize, self.screen.height as usize],
                &self.screen.rgba,
            );
            self.screen_tex = Some(ctx.load_texture("bildschirm", img, TextureOptions::NEAREST));
        }
        let tex_id = self.screen_tex.as_ref().unwrap().id();
        let screen_pts = vec2(sw / ppp, sh / ppp);
        let mut ui_rects: Vec<EguiRect> = Vec::new();

        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show_inside(root, |ui| {
                let painter = ui.painter().clone();
                let full = EguiRect::from_min_size(Pos2::ZERO, screen_pts);
                painter.image(
                    tex_id,
                    full,
                    EguiRect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                match self.stage {
                    Stage::Selecting => self.draw_selecting(&painter, ppp, screen_pts),
                    Stage::Editing => self.draw_editing(&painter, ppp, screen_pts),
                }
            });

        if self.stage == Stage::Editing {
            self.show_toolbar(&ctx, ppp, screen_pts, &mut ui_rects);
        }
        if self.text_input.is_some() {
            self.show_text_dialog(&ctx, ppp, screen_pts, &mut ui_rects);
        }
        if self.ocr_panel.is_some() {
            self.show_ocr_panel(&ctx, &mut ui_rects);
        }
        self.show_toast(&ctx, &mut ui_rects);

        self.handle_input(&ctx, ppp, &ui_rects);

        // Mauszeiger
        let cursor = if self.text_input.is_some() {
            CursorIcon::Text
        } else {
            match self.stage {
                Stage::Selecting => CursorIcon::Crosshair,
                Stage::Editing => {
                    let (latest, alt_down) =
                        ctx.input(|i| (i.pointer.latest_pos(), i.modifiers.alt));
                    match &self.sel_drag {
                        Some(SelDrag::Move { .. }) => CursorIcon::Grabbing,
                        Some(SelDrag::Resize(h)) => handle_cursor(*h),
                        None => latest
                            .zip(self.sel)
                            .filter(|(pos, _)| !ui_rects.iter().any(|r| r.contains(*pos)))
                            .map(|(pos, sel)| {
                                let px = Pt::new(pos.x * ppp, pos.y * ppp);
                                if let Some(h) = sel.hit_handle(px, 8.0 * ppp) {
                                    handle_cursor(h)
                                } else if sel.on_border(px, 6.0 * ppp)
                                    || ((alt_down || self.tool.is_none()) && sel.contains(px))
                                {
                                    CursorIcon::Grab
                                } else if sel.contains(px) {
                                    CursorIcon::Crosshair
                                } else {
                                    CursorIcon::Default
                                }
                            })
                            .unwrap_or(CursorIcon::Default),
                    }
                }
            }
        };
        ctx.set_cursor_icon(cursor);

        // Ablauf von Toast / verzögertem Beenden
        let now = Instant::now();
        if let Some(toast) = &self.toast {
            if now >= toast.until {
                self.toast = None;
            } else {
                ctx.request_repaint_after(toast.until - now);
            }
        }
        if let Some(at) = self.exit_at {
            if now >= at {
                self.should_exit = true;
            } else {
                ctx.request_repaint_after(at - now);
            }
        }

        if let Some(action) = self.queued.take() {
            self.perform_action(action, &ctx);
        }
    }

    // ------------------------------------------------------------ Selecting

    fn draw_selecting(&self, painter: &egui::Painter, ppp: f32, screen_pts: Vec2) {
        let full = EguiRect::from_min_size(Pos2::ZERO, screen_pts);
        let pointer = painter.ctx().input(|i| i.pointer.latest_pos());

        match self.sel {
            Some(sel) => {
                let r = self.rect_pts(sel, ppp);
                dim_outside(painter, full, r, Color32::from_black_alpha(120));
                painter.rect_stroke(r, 0.0, stroke(2.0, ACCENT), StrokeKind::Middle);
                let label = format!("{} × {}", sel.w.round() as i32, sel.h.round() as i32);
                let pos = if r.top() >= 28.0 {
                    pos2(r.left(), r.top() - 26.0)
                } else {
                    pos2(r.left() + 4.0, r.top() + 6.0)
                };
                draw_pill(painter, &label, pos);

                if let Some(p) = pointer {
                    if self.drag_start.is_some() {
                        draw_loupe(painter, &self.screen, ppp, screen_pts, p);
                    }
                }
            }
            None => {
                painter.rect_filled(full, 0.0, Color32::from_black_alpha(70));
                let text = "Bereich aufziehen  ·  Esc beendet";
                let galley = painter.layout_no_wrap(
                    text.to_string(),
                    FontId::proportional(14.0),
                    Color32::WHITE,
                );
                let size = galley.size();
                draw_pill(
                    painter,
                    text,
                    pos2((screen_pts.x - size.x) / 2.0 - 12.0, 22.0),
                );
            }
        }

        if let Some(p) = pointer {
            let c = Color32::from_white_alpha(45);
            painter.line_segment([pos2(p.x, 0.0), pos2(p.x, screen_pts.y)], stroke(1.0, c));
            painter.line_segment([pos2(0.0, p.y), pos2(screen_pts.x, p.y)], stroke(1.0, c));
        }
    }

    // ------------------------------------------------------------- Editing

    fn draw_editing(&self, painter: &egui::Painter, ppp: f32, screen_pts: Vec2) {
        let Some(sel) = self.sel else {
            return;
        };
        let full = EguiRect::from_min_size(Pos2::ZERO, screen_pts);
        let r = self.rect_pts(sel, ppp);
        dim_outside(painter, full, r, Color32::from_black_alpha(125));
        painter.rect_stroke(r, 0.0, stroke(1.5, ACCENT), StrokeKind::Middle);

        let clipped = painter.with_clip_rect(r);
        let origin = pos2(sel.x / ppp, sel.y / ppp);
        for shape in &self.shapes {
            self.draw_shape_preview(&clipped, shape, origin, ppp, sel);
        }
        if let Some(active) = &self.active {
            if let Some(shape) = self.shape_from_active(active) {
                self.draw_shape_preview(&clipped, &shape, origin, ppp, sel);
            }
        }
        if let Some(input) = &self.text_input {
            if !input.text.is_empty() {
                let pos = origin + vec2(input.pos.x / ppp, input.pos.y / ppp);
                clipped.text(
                    pos,
                    Align2::LEFT_TOP,
                    &input.text,
                    FontId::proportional((input.size / ppp).max(6.0)),
                    color32(PALETTE[self.color_idx].1),
                );
            }
        }

        // 8 Griffe zum Nachjustieren der Auswahl
        for h in Handle::ALL {
            let p = h.anchor(sel);
            let center = pos2(p.x / ppp, p.y / ppp);
            let handle_rect = EguiRect::from_center_size(center, vec2(8.0, 8.0));
            painter.rect_filled(handle_rect, 1.5, Color32::WHITE);
            painter.rect_stroke(handle_rect, 1.5, stroke(1.5, ACCENT), StrokeKind::Middle);
        }

        if self.sel_drag.is_some() {
            let label = format!("{} × {}", sel.w.round() as i32, sel.h.round() as i32);
            let pos = if r.top() >= 28.0 {
                pos2(r.left(), r.top() - 26.0)
            } else {
                pos2(r.left() + 4.0, r.top() + 6.0)
            };
            draw_pill(painter, &label, pos);
        }
    }

    fn rect_pts(&self, sel: Rect, ppp: f32) -> EguiRect {
        EguiRect::from_min_max(
            pos2(sel.x / ppp, sel.y / ppp),
            pos2((sel.x + sel.w) / ppp, (sel.y + sel.h) / ppp),
        )
    }

    fn draw_shape_preview(
        &self,
        painter: &egui::Painter,
        shape: &Shape,
        origin: Pos2,
        ppp: f32,
        sel: Rect,
    ) {
        let s = 1.0 / ppp;
        let map = |p: Pt| origin + vec2(p.x * s, p.y * s);
        let map_xy = |x: f32, y: f32| origin + vec2(x * s, y * s);
        match shape {
            Shape::Rect { rect, color, width } => {
                let r = EguiRect::from_min_max(
                    map_xy(rect.x, rect.y),
                    map_xy(rect.x + rect.w, rect.y + rect.h),
                );
                painter.rect_stroke(
                    r,
                    0.0,
                    stroke((width * s).max(1.0), color32(*color)),
                    StrokeKind::Middle,
                );
            }
            Shape::Ellipse { rect, color, width } => {
                let center = map_xy(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
                let radius = vec2((rect.w * 0.5 * s).max(0.5), (rect.h * 0.5 * s).max(0.5));
                painter.add(egui::Shape::ellipse_stroke(
                    center,
                    radius,
                    stroke((width * s).max(1.0), color32(*color)),
                ));
            }
            Shape::Arrow {
                from,
                to,
                color,
                width,
            } => {
                if let Some(geom) = arrow_geometry(*from, *to, *width) {
                    painter.line_segment(
                        [map(*from), map(geom.line_end)],
                        stroke((width * s).max(1.0), color32(*color)),
                    );
                    let tri: Vec<Pos2> = geom.head.iter().map(|p| map(*p)).collect();
                    painter.add(egui::Shape::convex_polygon(
                        tri,
                        color32(*color),
                        Stroke::NONE,
                    ));
                }
            }
            Shape::Pen {
                points,
                color,
                width,
            } => {
                draw_polyline(
                    painter,
                    points,
                    origin,
                    s,
                    color32(*color),
                    (width * s).max(1.0),
                );
            }
            Shape::Marker {
                points,
                color,
                width,
            } => {
                draw_polyline(
                    painter,
                    points,
                    origin,
                    s,
                    color32_alpha(*color, MARKER_ALPHA),
                    (marker_width(*width) * s).max(2.0),
                );
            }
            Shape::Text {
                pos,
                text,
                color,
                size,
            } => {
                painter.text(
                    map(*pos),
                    Align2::LEFT_TOP,
                    text,
                    FontId::proportional((size * s).max(4.0)),
                    color32(*color),
                );
            }
            Shape::Mosaic { rect, block } => {
                draw_mosaic_preview(painter, &self.screen, sel, *rect, *block, ppp);
            }
        }
    }

    // ------------------------------------------------------------- Toolbar

    fn show_toolbar(
        &mut self,
        ctx: &Context,
        ppp: f32,
        screen_pts: Vec2,
        ui_rects: &mut Vec<EguiRect>,
    ) {
        let Some(sel) = self.sel else {
            return;
        };
        let r = self.rect_pts(sel, ppp);
        let est = self.toolbar_size;
        let x = (r.center().x - est.x / 2.0).clamp(4.0, (screen_pts.x - est.x - 4.0).max(4.0));
        let y = if r.bottom() + 8.0 + est.y <= screen_pts.y {
            r.bottom() + 8.0
        } else if r.top() - 8.0 - est.y >= 0.0 {
            r.top() - 8.0 - est.y
        } else {
            (r.top() + 8.0).clamp(4.0, (screen_pts.y - est.y - 4.0).max(4.0))
        };

        let area = egui::Area::new(Id::new("werkzeugleiste"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(x, y));
        let resp = area.show(ctx, |ui| {
            Frame::popup(ui.style())
                .fill(Color32::from_rgb(26, 28, 32))
                .stroke(stroke(1.0, Color32::from_rgb(72, 78, 88)))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(self.tool.is_none(), "Verschieben")
                                .on_hover_text("Auswahl verschieben (Standard)")
                                .clicked()
                            {
                                self.tool = None;
                            }
                            for tool in Tool::ALL {
                                if ui
                                    .selectable_label(self.tool == Some(tool), tool.label())
                                    .on_hover_text(tool_hint(tool))
                                    .clicked()
                                {
                                    self.tool = if self.tool == Some(tool) {
                                        None
                                    } else {
                                        Some(tool)
                                    };
                                }
                            }
                            ui.separator();
                            let undo = ui
                                .add_enabled(!self.shapes.is_empty(), egui::Button::new("Rückgängig"))
                                .on_hover_text("Letzte Annotation zurücknehmen (Strg+Z)");
                            if undo.clicked() {
                                self.queued = Some(Action::Undo);
                            }
                            let redo = ui
                                .add_enabled(!self.redo.is_empty(), egui::Button::new("Wiederholen"))
                                .on_hover_text(
                                    "Zurückgenommene Annotation wiederherstellen (Strg+Umschalt+Z)",
                                );
                            if redo.clicked() {
                                self.queued = Some(Action::Redo);
                            }
                        });
                        ui.horizontal(|ui| {
                            for (i, (name, rgb)) in PALETTE.iter().enumerate() {
                                let stroke = if self.color_idx == i {
                                    stroke(2.0, Color32::WHITE)
                                } else {
                                    stroke(1.0, Color32::from_gray(90))
                                };
                                let btn = egui::Button::new("")
                                    .fill(color32(*rgb))
                                    .stroke(stroke)
                                    .min_size(vec2(22.0, 22.0))
                                    .corner_radius(4.0);
                                if ui.add(btn).on_hover_text(*name).clicked() {
                                    self.color_idx = i;
                                }
                            }
                            ui.separator();
                            ui.label("Stärke");
                            ui.add(
                                egui::Slider::new(&mut self.width, 1.0..=12.0)
                                    .show_value(true)
                                    .fixed_decimals(0),
                            );
                            ui.separator();
                            if ui
                                .button("Kopieren")
                                .on_hover_text("In die Zwischenablage kopieren (Enter, Strg+C)")
                                .clicked()
                            {
                                self.queued = Some(Action::Copy);
                            }
                            if ui
                                .button("Speichern")
                                .on_hover_text("Als PNG speichern (Strg+S)")
                                .clicked()
                            {
                                self.queued = Some(Action::Save);
                            }
                            let ocr_label = if self.ocr_rx.is_some() {
                                "OCR …"
                            } else {
                                "OCR"
                            };
                            let ocr = ui
                                .add_enabled(self.ocr_rx.is_none(), egui::Button::new(ocr_label))
                                .on_hover_text("Text im Ausschnitt erkennen (O)");
                            if ocr.clicked() {
                                self.queued = Some(Action::Ocr);
                            }
                            if ui
                                .button("Neu")
                                .on_hover_text("Auswahl verwerfen und neu aufziehen (Rücktaste)")
                                .clicked()
                            {
                                self.queued = Some(Action::Reselect);
                            }
                        });
                    });
                });
        });
        self.toolbar_size = resp.response.rect.size();
        ui_rects.push(resp.response.rect);
    }

    fn show_text_dialog(
        &mut self,
        ctx: &Context,
        ppp: f32,
        screen_pts: Vec2,
        ui_rects: &mut Vec<EguiRect>,
    ) {
        let Some(sel) = self.sel else {
            return;
        };
        let mut position = pos2(0.0, 0.0);
        if let Some(input) = &self.text_input {
            let abs = pos2(
                (sel.x + input.pos.x) / ppp,
                (sel.y + input.pos.y + input.size + 8.0) / ppp,
            );
            position = pos2(
                abs.x.clamp(4.0, (screen_pts.x - 320.0).max(4.0)),
                abs.y.clamp(4.0, (screen_pts.y - 96.0).max(4.0)),
            );
        }
        let area = egui::Area::new(Id::new("texteingabe"))
            .order(egui::Order::Foreground)
            .fixed_pos(position);
        let mut cancel = false;
        let resp = area.show(ctx, |ui| {
            Frame::popup(ui.style())
                .fill(Color32::from_rgb(26, 28, 32))
                .stroke(stroke(1.0, Color32::from_rgb(72, 78, 88)))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    if let Some(input) = &mut self.text_input {
                        ui.horizontal(|ui| {
                            let te = ui.add(
                                egui::TextEdit::singleline(&mut input.text)
                                    .hint_text("Text eingeben")
                                    .desired_width(200.0),
                            );
                            if self.text_focus {
                                te.request_focus();
                                self.text_focus = false;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Größe");
                            ui.add(
                                egui::Slider::new(&mut input.size, 10.0..=64.0)
                                    .show_value(true)
                                    .fixed_decimals(0),
                            );
                            if ui.button("OK").clicked() {
                                self.text_commit = true;
                            }
                            if ui.button("Abbrechen").clicked() {
                                cancel = true;
                            }
                        });
                    }
                });
        });
        ui_rects.push(resp.response.rect);
        if cancel {
            self.text_input = None;
        }
    }

    fn show_ocr_panel(&mut self, ctx: &Context, ui_rects: &mut Vec<EguiRect>) {
        let mut copy_clicked = false;
        let mut copy_joined_clicked = false;
        let mut save_clicked = false;
        let mut close_clicked = false;
        let area = egui::Area::new(Id::new("ocr_panel"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO);
        let resp = area.show(ctx, |ui| {
            Frame::popup(ui.style())
                .fill(Color32::from_rgb(26, 28, 32))
                .stroke(stroke(1.0, Color32::from_rgb(72, 78, 88)))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(430.0);
                    if let Some(text) = &mut self.ocr_panel {
                        ui.heading("Erkannter Text");
                        if text.trim().is_empty() {
                            ui.label("Im Ausschnitt wurde kein Text erkannt.");
                        } else {
                            ui.add(
                                egui::TextEdit::multiline(text)
                                    .desired_rows(8)
                                    .desired_width(f32::INFINITY)
                                    .font(egui::TextStyle::Monospace),
                            );
                        }
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    !text.trim().is_empty(),
                                    egui::Button::new("Text kopieren"),
                                )
                                .clicked()
                            {
                                copy_clicked = true;
                            }
                            if ui
                                .add_enabled(
                                    !text.trim().is_empty(),
                                    egui::Button::new("Fließtext kopieren"),
                                )
                                .on_hover_text(
                                    "Zeilenumbrüche innerhalb von Absätzen zu Leerzeichen zusammenfügen",
                                )
                                .clicked()
                            {
                                copy_joined_clicked = true;
                            }
                            if ui
                                .add_enabled(
                                    !text.trim().is_empty(),
                                    egui::Button::new("Als .txt speichern"),
                                )
                                .clicked()
                            {
                                save_clicked = true;
                            }
                            if ui.button("Schließen").clicked() {
                                close_clicked = true;
                            }
                        });
                    }
                });
        });
        ui_rects.push(resp.response.rect);

        if copy_clicked || copy_joined_clicked {
            if let Some(text) = self.ocr_panel.take() {
                let to_copy = if copy_joined_clicked {
                    ocr::join_wrapped_lines(&text)
                } else {
                    ocr::clean_ocr_text(&text)
                };
                match clipboard::copy_text(&to_copy) {
                    Ok(()) => self.toast_msg(
                        if copy_joined_clicked {
                            "Fließtext in die Zwischenablage kopiert".into()
                        } else {
                            "Text in die Zwischenablage kopiert".into()
                        },
                        Duration::from_secs(2),
                    ),
                    Err(err) => {
                        self.ocr_panel = Some(text);
                        self.toast_error(err);
                    }
                }
            }
        }
        if save_clicked {
            if let Some(text) = self.ocr_panel.clone() {
                let name = export::txt_file_name(&export::png_file_name(Local::now()));
                match export::save_bytes(&self.config.save_dir_path(), &name, text.as_bytes()) {
                    Ok(path) => self.toast_msg(
                        format!("Text gespeichert: {}", path.display()),
                        Duration::from_secs(3),
                    ),
                    Err(err) => self.toast_error(format!("Speichern fehlgeschlagen: {err}")),
                }
            }
        }
        if close_clicked {
            self.ocr_panel = None;
        }
    }

    fn show_toast(&mut self, ctx: &Context, ui_rects: &mut Vec<EguiRect>) {
        let now = Instant::now();
        let Some(toast) = &self.toast else {
            return;
        };
        if now >= toast.until {
            self.toast = None;
            return;
        }
        let area = egui::Area::new(Id::new("hinweis"))
            .order(egui::Order::Tooltip)
            .anchor(Align2::CENTER_TOP, vec2(0.0, 24.0));
        let resp = area.show(ctx, |ui| {
            Frame::popup(ui.style())
                .fill(Color32::from_rgb(28, 32, 38))
                .stroke(stroke(
                    1.0,
                    if toast.error {
                        Color32::from_rgb(200, 90, 90)
                    } else {
                        ACCENT
                    },
                ))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_max_width(540.0);
                    ui.add(
                        egui::Label::new(egui::RichText::new(&toast.text).color(Color32::WHITE))
                            .wrap(),
                    );
                });
        });
        ui_rects.push(resp.response.rect);
    }

    // -------------------------------------------------------------- Eingabe

    fn handle_input(&mut self, ctx: &Context, ppp: f32, ui_rects: &[EguiRect]) {
        // OCR-Ergebnis abholen
        if let Some(rx) = &self.ocr_rx {
            match rx.try_recv() {
                Ok(Ok(text)) => {
                    self.ocr_rx = None;
                    self.ocr_panel = Some(text);
                }
                Ok(Err(err)) => {
                    self.ocr_rx = None;
                    self.toast_error(err);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.ocr_rx = None;
                    self.toast_error("Texterkennung wurde unerwartet beendet".into());
                }
            }
        }

        let (pos, press_pos, pressed, down, released, key_events, copy_event) = ctx.input(|i| {
            let mut keys: Vec<(egui::Key, egui::Modifiers)> = Vec::new();
            let mut copy_event = false;
            for event in &i.events {
                match event {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => keys.push((*key, *modifiers)),
                    // egui-winit übersetzt Strg+C in Event::Copy statt in ein
                    // Key-Ereignis mit Key::C (Strg+X/V entsprechend Cut/Paste).
                    egui::Event::Copy => copy_event = true,
                    _ => {}
                }
            }
            (
                i.pointer.latest_pos(),
                i.pointer.press_origin(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                keys,
                copy_event,
            )
        });
        let mods_of = |key: egui::Key| -> Option<egui::Modifiers> {
            key_events
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, modifiers)| *modifiers)
        };
        // Unmodifizierte Taste (Strg/Umschalt/Alt dürfen nicht gedrückt sein).
        let plain = |key: egui::Key| {
            mods_of(key)
                .map(|m| !m.ctrl && !m.command && !m.shift && !m.alt)
                .unwrap_or(false)
        };
        // Strg-Kürzel: Die Modifikatoren kommen aus dem Tastatur-Ereignis selbst
        // und nicht aus dem Frame-Zustand – Strg kann im selben Frame, in dem
        // die Taste ankommt, schon wieder losgelassen sein.
        let ctrl_key = |key: egui::Key, shift: bool| {
            mods_of(key)
                .map(|m| (m.ctrl || m.command) && m.shift == shift && !m.alt)
                .unwrap_or(false)
        };
        let esc = mods_of(egui::Key::Escape).is_some();
        let enter = mods_of(egui::Key::Enter).is_some();
        let enter_plain = mods_of(egui::Key::Enter)
            .map(|m| !m.ctrl && !m.command && !m.alt)
            .unwrap_or(false);
        let backspace = plain(egui::Key::Backspace);
        let key_c = copy_event || ctrl_key(egui::Key::C, false);
        let key_s = ctrl_key(egui::Key::S, false);
        let undo = ctrl_key(egui::Key::Z, false);
        let redo = ctrl_key(egui::Key::Z, true) || ctrl_key(egui::Key::Y, false);
        let key_o = plain(egui::Key::O);
        let px = pos.map(|p| Pt::new(p.x * ppp, p.y * ppp));
        let blocked = |p: Pos2| ui_rects.iter().any(|r| r.contains(p));

        // Texteingabe hat Vorrang
        if self.text_input.is_some() {
            if esc {
                self.text_input = None;
                self.text_commit = false;
            } else if enter || self.text_commit {
                self.text_commit = false;
                self.commit_text();
                ctx.request_repaint();
            }
            return;
        }

        // OCR-Panel: nur Esc und keine Zeichenwerkzeuge
        if self.ocr_panel.is_some() {
            if esc {
                self.ocr_panel = None;
            }
            return;
        }

        let typing = ctx.memory(|m| m.focused().is_some());

        // Tastenkürzel
        if !typing && self.queued.is_none() {
            match self.stage {
                Stage::Selecting => {
                    if esc {
                        self.queued = Some(Action::Close);
                    } else if enter_plain && self.sel.map(|s| s.is_usable()).unwrap_or(false) {
                        self.stage = Stage::Editing;
                        ctx.request_repaint();
                    }
                }
                Stage::Editing => {
                    if esc {
                        self.queued = Some(Action::Close);
                    } else if enter_plain || key_c {
                        self.queued = Some(Action::Copy);
                    } else if key_s {
                        self.queued = Some(Action::Save);
                    } else if undo {
                        self.queued = Some(Action::Undo);
                    } else if redo {
                        self.queued = Some(Action::Redo);
                    } else if key_o {
                        self.queued = Some(Action::Ocr);
                    } else if backspace {
                        self.queued = Some(Action::Reselect);
                    }
                }
            }
        }

        // Maus
        match self.stage {
            Stage::Selecting => {
                if pressed {
                    if let Some(p) = press_pos.or(pos) {
                        if !blocked(p) {
                            let c = Pt::new(
                                (p.x * ppp).clamp(0.0, self.screen.width as f32),
                                (p.y * ppp).clamp(0.0, self.screen.height as f32),
                            );
                            self.drag_start = Some(c);
                            self.sel = Some(Rect::new(c.x, c.y, 0.0, 0.0));
                        }
                    }
                }
                if down {
                    if let (Some(start), Some(p)) = (self.drag_start, px) {
                        let cur = Pt::new(
                            p.x.clamp(0.0, self.screen.width as f32),
                            p.y.clamp(0.0, self.screen.height as f32),
                        );
                        self.sel = Some(
                            Rect::from_points(start, cur)
                                .clamp_to(self.screen.width as f32, self.screen.height as f32),
                        );
                    }
                }
                if released && self.drag_start.take().is_some() {
                    let usable = self.sel.map(|s| s.is_usable()).unwrap_or(false);
                    if usable {
                        self.stage = Stage::Editing;
                        ctx.request_repaint();
                    } else {
                        self.sel = None;
                    }
                }
            }
            Stage::Editing => {
                let Some(sel) = self.sel else {
                    return;
                };
                if pressed {
                    if let Some(p) = press_pos.or(pos) {
                        if !blocked(p) {
                            let press_px = Pt::new(p.x * ppp, p.y * ppp);
                            let alt_down = ctx.input(|i| i.modifiers.alt);
                            if let Some(handle) = sel.hit_handle(press_px, 8.0 * ppp) {
                                self.sel_drag = Some(SelDrag::Resize(handle));
                            } else if sel.on_border(press_px, 6.0 * ppp)
                                || ((alt_down || self.tool.is_none()) && sel.contains(press_px))
                            {
                                self.sel_drag = Some(SelDrag::Move {
                                    origin_sel: sel,
                                    origin_px: press_px,
                                });
                            } else if sel.contains(press_px) {
                                if let Some(tool) = self.tool {
                                    let local = Pt::new(press_px.x - sel.x, press_px.y - sel.y);
                                    match tool {
                                        Tool::Text => {
                                            if self.font.is_none() {
                                                self.toast_error(
                                                    "Keine Systemschrift gefunden – bitte ttf-dejavu oder noto-fonts installieren."
                                                        .into(),
                                                );
                                            } else {
                                                self.text_input = Some(TextInput {
                                                    pos: local,
                                                    text: String::new(),
                                                    size: 22.0,
                                                });
                                                self.text_focus = true;
                                                self.text_commit = false;
                                            }
                                        }
                                        Tool::Rect => {
                                            self.active = Some(Active::Rect {
                                                start: local,
                                                cur: local,
                                            })
                                        }
                                        Tool::Ellipse => {
                                            self.active = Some(Active::Ellipse {
                                                start: local,
                                                cur: local,
                                            })
                                        }
                                        Tool::Arrow => {
                                            self.active = Some(Active::Arrow {
                                                from: local,
                                                to: local,
                                            })
                                        }
                                        Tool::Pen => {
                                            self.active = Some(Active::Pen {
                                                points: vec![local],
                                            })
                                        }
                                        Tool::Marker => {
                                            self.active = Some(Active::Marker {
                                                points: vec![local],
                                            })
                                        }
                                        Tool::Mosaic => {
                                            self.active = Some(Active::Mosaic {
                                                start: local,
                                                cur: local,
                                            })
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if down {
                    if let (Some(sel_drag), Some(pix)) = (&self.sel_drag, px) {
                        let max_w = self.screen.width as f32;
                        let max_h = self.screen.height as f32;
                        match *sel_drag {
                            SelDrag::Move {
                                origin_sel,
                                origin_px,
                            } => {
                                let dx = pix.x - origin_px.x;
                                let dy = pix.y - origin_px.y;
                                self.sel = Some(origin_sel.move_clamped(dx, dy, max_w, max_h));
                            }
                            SelDrag::Resize(handle) => {
                                let new_sel = sel.resize_handle(handle, pix, 12.0, max_w, max_h);
                                let shift_x = sel.x - new_sel.x;
                                let shift_y = sel.y - new_sel.y;
                                if shift_x != 0.0 || shift_y != 0.0 {
                                    for s in &mut self.shapes {
                                        s.translate(shift_x, shift_y);
                                    }
                                    for s in &mut self.redo {
                                        s.translate(shift_x, shift_y);
                                    }
                                }
                                self.sel = Some(new_sel);
                            }
                        }
                    } else if let (Some(active), Some(pix), Some(sel)) =
                        (&mut self.active, px, self.sel)
                    {
                        let local = Pt::new(pix.x - sel.x, pix.y - sel.y);
                        match active {
                            Active::Rect { cur, .. }
                            | Active::Ellipse { cur, .. }
                            | Active::Mosaic { cur, .. } => *cur = local,
                            Active::Arrow { to, .. } => *to = local,
                            Active::Pen { points } | Active::Marker { points } => {
                                if points.last().map(|l| l.dist(local) >= 2.0).unwrap_or(true) {
                                    points.push(local);
                                }
                            }
                        }
                    }
                }
                if released {
                    self.sel_drag = None;
                    if let Some(active) = self.active.take() {
                        if let Some(shape) = self.shape_from_active(&active) {
                            if shape_is_valid(&shape) {
                                self.shapes.push(shape);
                                self.redo.clear();
                                ctx.request_repaint();
                            }
                        }
                    }
                }
            }
        }
    }

    // -------------------------------------------------------------- Shapes

    fn shape_from_active(&self, active: &Active) -> Option<Shape> {
        let color = PALETTE[self.color_idx].1;
        let width = self.width;
        match active {
            Active::Rect { start, cur } => {
                let rect = Rect::from_points(*start, *cur);
                if rect.w < 0.5 || rect.h < 0.5 {
                    None
                } else {
                    Some(Shape::Rect { rect, color, width })
                }
            }
            Active::Ellipse { start, cur } => {
                let rect = Rect::from_points(*start, *cur);
                if rect.w < 0.5 || rect.h < 0.5 {
                    None
                } else {
                    Some(Shape::Ellipse { rect, color, width })
                }
            }
            Active::Arrow { from, to } => arrow_geometry(*from, *to, width).map(|_| Shape::Arrow {
                from: *from,
                to: *to,
                color,
                width,
            }),
            Active::Pen { points } => {
                if points.is_empty() {
                    None
                } else {
                    Some(Shape::Pen {
                        points: points.clone(),
                        color,
                        width,
                    })
                }
            }
            Active::Marker { points } => {
                if points.is_empty() {
                    None
                } else {
                    Some(Shape::Marker {
                        points: points.clone(),
                        color,
                        width,
                    })
                }
            }
            Active::Mosaic { start, cur } => {
                let rect = Rect::from_points(*start, *cur);
                if rect.w < 0.5 || rect.h < 0.5 {
                    None
                } else {
                    Some(Shape::Mosaic {
                        rect,
                        block: MOSAIC_BLOCK,
                    })
                }
            }
        }
    }

    fn commit_text(&mut self) {
        if let Some(input) = self.text_input.take() {
            if !input.text.trim().is_empty() {
                let color = PALETTE[self.color_idx].1;
                self.shapes.push(Shape::Text {
                    pos: input.pos,
                    text: input.text,
                    color,
                    size: input.size,
                });
                self.redo.clear();
            }
        }
    }

    // ------------------------------------------------------------- Aktionen

    fn export_png(&self) -> Result<Vec<u8>, String> {
        let sel = self
            .sel
            .ok_or_else(|| "Kein Ausschnitt gewählt".to_string())?;
        let pm = render::render_selection(&self.screen, sel, &self.shapes, self.font.as_ref())?;
        pm.encode_png()
            .map_err(|err| format!("PNG-Kodierung fehlgeschlagen: {err}"))
    }

    fn start_ocr(&mut self, ctx: &Context) {
        if self.ocr_rx.is_some() {
            return;
        }
        let Some(sel) = self.sel else {
            return;
        };
        let png = match render::ocr_crop_png(&self.screen, sel, self.config.ocr_scale) {
            Ok(png) => png,
            Err(err) => {
                self.toast_error(err);
                return;
            }
        };
        let langs = self.config.ocr_languages.clone();
        let psm = self.config.ocr_psm;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = ocr::ocr_png_bytes(&png, &langs, psm).map_err(|err| err.to_string());
            let _ = tx.send(result);
        });
        self.ocr_rx = Some(rx);
        self.ocr_panel = None;
        ctx.request_repaint_after(Duration::from_millis(40));
    }

    fn perform_action(&mut self, action: Action, ctx: &Context) {
        match action {
            Action::Copy => {
                self.commit_text();
                match self.export_png() {
                    Ok(png) => match clipboard::copy_png(&png) {
                        Ok(()) => self.should_exit = true,
                        Err(err) => self.toast_error(err),
                    },
                    Err(err) => self.toast_error(err),
                }
            }
            Action::Save => {
                self.commit_text();
                match self.export_png() {
                    Ok(png) => {
                        let name = export::png_file_name(Local::now());
                        match export::save_bytes(&self.config.save_dir_path(), &name, &png) {
                            Ok(path) => {
                                self.toast_msg(
                                    format!("Gespeichert: {}", path.display()),
                                    Duration::from_millis(900),
                                );
                                self.exit_at = Some(Instant::now() + Duration::from_millis(900));
                            }
                            Err(err) => {
                                self.toast_error(format!("Speichern fehlgeschlagen: {err}"))
                            }
                        }
                    }
                    Err(err) => self.toast_error(err),
                }
            }
            Action::Ocr => self.start_ocr(ctx),
            Action::Reselect => {
                self.stage = Stage::Selecting;
                self.sel = None;
                self.drag_start = None;
                self.sel_drag = None;
                self.tool = None;
                self.shapes.clear();
                self.redo.clear();
                self.active = None;
                self.text_input = None;
                self.ocr_panel = None;
            }
            Action::Close => self.should_exit = true,
            Action::Undo => {
                if let Some(shape) = self.shapes.pop() {
                    self.redo.push(shape);
                }
            }
            Action::Redo => {
                if let Some(shape) = self.redo.pop() {
                    self.shapes.push(shape);
                }
            }
        }
    }
}

fn shape_is_valid(shape: &Shape) -> bool {
    match shape {
        Shape::Rect { rect, .. } | Shape::Ellipse { rect, .. } | Shape::Mosaic { rect, .. } => {
            rect.w >= 2.0 && rect.h >= 2.0
        }
        Shape::Arrow { .. } => true,
        Shape::Pen { points, .. } | Shape::Marker { points, .. } => !points.is_empty(),
        Shape::Text { text, .. } => !text.trim().is_empty(),
    }
}

fn dim_outside(painter: &egui::Painter, full: EguiRect, inner: EguiRect, color: Color32) {
    let inner = inner.intersect(full);
    let part = |x0: f32, y0: f32, x1: f32, y1: f32| {
        if x1 > x0 && y1 > y0 {
            painter.rect_filled(
                EguiRect::from_min_max(pos2(x0, y0), pos2(x1, y1)),
                0.0,
                color,
            );
        }
    };
    part(full.left(), full.top(), full.right(), inner.top());
    part(full.left(), inner.bottom(), full.right(), full.bottom());
    part(full.left(), inner.top(), inner.left(), inner.bottom());
    part(inner.right(), inner.top(), full.right(), inner.bottom());
}

fn draw_pill(painter: &egui::Painter, text: &str, top_left: Pos2) -> Vec2 {
    let galley =
        painter.layout_no_wrap(text.to_string(), FontId::proportional(13.0), Color32::WHITE);
    let pad = vec2(7.0, 3.0);
    let rect = EguiRect::from_min_size(top_left, galley.size() + pad * 2.0);
    painter.rect_filled(rect, 4.0, Color32::from_black_alpha(210));
    painter.galley(top_left + pad, galley, Color32::WHITE);
    rect.size()
}

fn draw_polyline(
    painter: &egui::Painter,
    points: &[Pt],
    origin: Pos2,
    s: f32,
    color: Color32,
    width: f32,
) {
    if points.is_empty() {
        return;
    }
    if points.len() == 1 {
        let p = origin + vec2(points[0].x * s, points[0].y * s);
        painter.circle_filled(p, width / 2.0, color);
        return;
    }
    let pts: Vec<Pos2> = points
        .iter()
        .map(|p| origin + vec2(p.x * s, p.y * s))
        .collect();
    painter.add(egui::Shape::line(pts, stroke(width, color)));
}

fn draw_mosaic_preview(
    painter: &egui::Painter,
    screen: &ScreenImage,
    sel: Rect,
    local: Rect,
    block: u32,
    ppp: f32,
) {
    let abs = Rect::new(sel.x + local.x, sel.y + local.y, local.w, local.h)
        .clamp_to(screen.width as f32, screen.height as f32);
    let x0 = abs.x.floor() as u32;
    let y0 = abs.y.floor() as u32;
    let x1 = (abs.x + abs.w).ceil().min(screen.width as f32) as u32;
    let y1 = (abs.y + abs.h).ceil().min(screen.height as f32) as u32;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let block = block.max(1);
    let w = screen.width;
    let mut y = y0;
    while y < y1 {
        let by1 = (y + block).min(y1);
        let mut x = x0;
        while x < x1 {
            let bx1 = (x + block).min(x1);
            let (mut sr, mut sg, mut sb, mut n) = (0u64, 0u64, 0u64, 0u64);
            for yy in y..by1 {
                for xx in x..bx1 {
                    let i = ((yy * w + xx) * 4) as usize;
                    sr += screen.rgba[i] as u64;
                    sg += screen.rgba[i + 1] as u64;
                    sb += screen.rgba[i + 2] as u64;
                    n += 1;
                }
            }
            let color = Color32::from_rgb((sr / n) as u8, (sg / n) as u8, (sb / n) as u8);
            let rect = EguiRect::from_min_size(
                pos2(x as f32 / ppp, y as f32 / ppp),
                vec2((bx1 - x) as f32 / ppp, (by1 - y) as f32 / ppp),
            );
            painter.rect_filled(rect, 0.0, color);
            x = bx1;
        }
        y = by1;
    }
}

fn draw_loupe(
    painter: &egui::Painter,
    screen: &ScreenImage,
    ppp: f32,
    screen_pts: Vec2,
    pointer: Pos2,
) {
    let cx = (pointer.x * ppp).floor() as i32;
    let cy = (pointer.y * ppp).floor() as i32;
    let n = 13i32;
    let half = n / 2;
    let cell = 7.0f32;
    let size = n as f32 * cell;
    let mut x0 = pointer.x + 20.0;
    let mut y0 = pointer.y + 20.0;
    if x0 + size + 6.0 > screen_pts.x {
        x0 = pointer.x - 20.0 - size;
    }
    if y0 + size + 26.0 > screen_pts.y {
        y0 = pointer.y - 20.0 - size;
    }
    x0 = x0.clamp(4.0, (screen_pts.x - size - 4.0).max(4.0));
    y0 = y0.clamp(4.0, (screen_pts.y - size - 26.0).max(4.0));
    let outer = EguiRect::from_min_size(pos2(x0, y0), vec2(size, size));
    painter.rect_filled(outer.expand(2.0), 3.0, Color32::from_black_alpha(220));
    for j in -half..=half {
        for i in -half..=half {
            let sx = cx + i;
            let sy = cy + j;
            let color = if sx >= 0 && sy >= 0 {
                screen
                    .pixel(sx as u32, sy as u32)
                    .map(|p| Color32::from_rgb(p[0], p[1], p[2]))
                    .unwrap_or(Color32::from_rgb(30, 30, 30))
            } else {
                Color32::from_rgb(30, 30, 30)
            };
            let rect = EguiRect::from_min_size(
                pos2(x0 + (i + half) as f32 * cell, y0 + (j + half) as f32 * cell),
                vec2(cell, cell),
            );
            painter.rect_filled(rect, 0.0, color);
        }
    }
    let center = EguiRect::from_min_size(
        pos2(x0 + half as f32 * cell, y0 + half as f32 * cell),
        vec2(cell, cell),
    );
    painter.rect_stroke(center, 0.0, stroke(1.5, ACCENT), StrokeKind::Middle);
    painter.rect_stroke(
        outer,
        2.0,
        stroke(1.0, Color32::from_white_alpha(200)),
        StrokeKind::Middle,
    );
    let label = format!(
        "{}, {}",
        cx.clamp(0, screen.width as i32 - 1),
        cy.clamp(0, screen.height as i32 - 1)
    );
    draw_pill(painter, &label, pos2(x0, outer.bottom() + 4.0));
}
