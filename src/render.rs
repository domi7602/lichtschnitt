//! Rasterung des Ausschnitts und der Annotationen für Speichern und
//! Zwischenablage (tiny-skia + ab_glyph). Die Vorschau in der Oberfläche
//! zeichnet dieselben Shapes mit egui.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap,
    PixmapPaint, Stroke, Transform,
};

use crate::capture::ScreenImage;
use crate::geometry::{Pt, Rect};
use crate::shapes::{arrow_geometry, marker_width, Rgb, Shape, MARKER_ALPHA};

/// Eine Schriftdatei für den Text-Export (Systemschrift, nicht eingebettet).
pub struct FontData {
    bytes: Vec<u8>,
}

impl FontData {
    /// Sucht eine gut lesbare Systemschrift (DejaVu Sans, Noto Sans, …).
    pub fn load() -> Result<Self, String> {
        let mut candidates: Vec<std::path::PathBuf> = vec![
            "/usr/share/fonts/TTF/DejaVuSans.ttf".into(),
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into(),
            "/usr/share/fonts/noto/NotoSans-Regular.ttf".into(),
            "/usr/share/fonts/TTF/NotoSans-Regular.ttf".into(),
            "/usr/share/fonts/liberation/LiberationSans-Regular.ttf".into(),
        ];
        if let Some(home) = std::env::var_os("HOME") {
            candidates
                .push(std::path::PathBuf::from(home).join(".local/share/fonts/DejaVuSans.ttf"));
        }
        candidates.retain(|p| p.is_file());
        if candidates.is_empty() {
            if let Ok(out) = std::process::Command::new("fc-match")
                .args(["--format=%{file}", "sans:lang=de"])
                .output()
            {
                let found = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !found.is_empty() && std::path::Path::new(&found).is_file() {
                    candidates.push(found.into());
                }
            }
        }
        for path in candidates {
            if let Ok(bytes) = std::fs::read(&path) {
                if FontRef::try_from_slice(&bytes).is_ok() {
                    return Ok(Self { bytes });
                }
            }
        }
        Err(
            "Keine Systemschrift für Text-Annotationen gefunden (z. B. ttf-dejavu oder noto-fonts)"
                .into(),
        )
    }

    fn font(&self) -> Result<FontRef<'_>, String> {
        FontRef::try_from_slice(&self.bytes).map_err(|_| "Schriftdatei ist unlesbar".to_string())
    }
}

/// Ganzzahliger Ausschnitt in Bildpixeln: (x, y, breite, höhe).
pub fn crop_rect(sel: Rect, width: u32, height: u32) -> (u32, u32, u32, u32) {
    let max_w = width as f32;
    let max_h = height as f32;
    let x0 = sel.x.floor().clamp(0.0, max_w) as u32;
    let y0 = sel.y.floor().clamp(0.0, max_h) as u32;
    let x1 = (sel.x + sel.w).ceil().clamp(0.0, max_w) as u32;
    let y1 = (sel.y + sel.h).ceil().clamp(0.0, max_h) as u32;
    let cw = x1
        .saturating_sub(x0)
        .max(1)
        .min(width.saturating_sub(x0).max(1));
    let ch = y1
        .saturating_sub(y0)
        .max(1)
        .min(height.saturating_sub(y0).max(1));
    (
        x0.min(width.saturating_sub(1)),
        y0.min(height.saturating_sub(1)),
        cw,
        ch,
    )
}

/// Schneidet den Ausschnitt aus dem Bildschirmfoto aus.
pub fn base_crop_pixmap(screen: &ScreenImage, sel: Rect) -> Result<Pixmap, String> {
    let (x0, y0, cw, ch) = crop_rect(sel, screen.width, screen.height);
    let mut pm = Pixmap::new(cw, ch).ok_or_else(|| "Ausschnitt ist zu groß".to_string())?;
    let dst = pm.data_mut();
    for row in 0..ch {
        let src_off = (((y0 + row) * screen.width + x0) * 4) as usize;
        let dst_off = (row * cw * 4) as usize;
        let len = (cw * 4) as usize;
        dst[dst_off..dst_off + len].copy_from_slice(&screen.rgba[src_off..src_off + len]);
    }
    Ok(pm)
}

/// Rastert den Ausschnitt inklusive aller Annotationen.
pub fn render_selection(
    screen: &ScreenImage,
    sel: Rect,
    shapes: &[Shape],
    font: Option<&FontData>,
) -> Result<Pixmap, String> {
    let mut pm = base_crop_pixmap(screen, sel)?;
    // Shape-Koordinaten sind relativ zur linken oberen Ecke der Auswahl
    // (f32). Der Ausschnitt beginnt bei floor(sel.x/y); die Sub-Pixel-Differenz
    // wird beim Zeichnen ausgeglichen.
    let (x0, y0, _, _) = crop_rect(sel, screen.width, screen.height);
    let off_x = sel.x - x0 as f32;
    let off_y = sel.y - y0 as f32;
    for shape in shapes {
        draw_shape(&mut pm, shape, font, off_x, off_y);
    }
    Ok(pm)
}

/// Skaliert ein Bild (Vorbereitung für die Texterkennung); 1.0 = unverändert.
/// Werte werden auf 1.0–3.0 begrenzt.
pub fn scale_pixmap(pm: &Pixmap, scale: f32) -> Result<Pixmap, String> {
    let scale = if scale.is_finite() {
        scale.clamp(1.0, 3.0)
    } else {
        1.0
    };
    if (scale - 1.0).abs() < 0.01 {
        return Ok(pm.clone());
    }
    let w = ((pm.width() as f32 * scale).ceil() as u32).max(1);
    let h = ((pm.height() as f32 * scale).ceil() as u32).max(1);
    let mut out = Pixmap::new(w, h).ok_or_else(|| "Bild ist zu groß zum Skalieren".to_string())?;
    let paint = PixmapPaint {
        quality: FilterQuality::Bicubic,
        ..PixmapPaint::default()
    };
    let transform =
        Transform::from_scale(w as f32 / pm.width() as f32, h as f32 / pm.height() as f32);
    out.draw_pixmap(0, 0, pm.as_ref(), &paint, transform, None);
    Ok(out)
}

const OCR_PADDING: u32 = 16;

/// Bereitet ein Bild für Tesseract vor: Graustufen, automatische Invertierung
/// bei dunklem Hintergrund (Dark Mode) und ein weißer Rand (Quiet Zone), damit
/// Buchstaben am Bildrand nicht abgeschnitten werden.
pub fn prepare_ocr_pixmap(pm: &Pixmap) -> Result<Pixmap, String> {
    let w = pm.width();
    let h = pm.height();
    let src = pm.data();
    let mut lumas = Vec::with_capacity((w * h) as usize);
    let mut sum: u64 = 0;

    for px in src.chunks_exact(4) {
        // Premultiplied RGBA auf weißen Hintergrund komponieren
        let inv_a = 255 - px[3];
        let r = px[0].saturating_add(inv_a) as u32;
        let g = px[1].saturating_add(inv_a) as u32;
        let b = px[2].saturating_add(inv_a) as u32;
        let luma = ((299 * r + 587 * g + 114 * b + 500) / 1000).min(255) as u8;
        lumas.push(luma);
        sum += luma as u64;
    }

    let mean = if lumas.is_empty() {
        255
    } else {
        sum / lumas.len() as u64
    };
    let invert = mean < 128;

    let out_w = w
        .checked_add(OCR_PADDING * 2)
        .ok_or_else(|| "Bild ist für OCR-Rand zu groß".to_string())?;
    let out_h = h
        .checked_add(OCR_PADDING * 2)
        .ok_or_else(|| "Bild ist für OCR-Rand zu groß".to_string())?;
    let mut out =
        Pixmap::new(out_w, out_h).ok_or_else(|| "Bild ist zu groß für OCR".to_string())?;
    out.fill(Color::WHITE);

    let dst = out.data_mut();
    let out_stride = out_w as usize * 4;
    let pad = OCR_PADDING as usize;

    for y in 0..h as usize {
        let row_src = &lumas[y * w as usize..(y + 1) * w as usize];
        let row_dst = &mut dst[(y + pad) * out_stride + pad * 4..];
        for (x, &luma) in row_src.iter().enumerate() {
            let v = if invert { 255 - luma } else { luma };
            let off = x * 4;
            row_dst[off] = v;
            row_dst[off + 1] = v;
            row_dst[off + 2] = v;
            row_dst[off + 3] = 255;
        }
    }

    Ok(out)
}

/// Skaliert PNG-Bytes (z. B. für Tests).
#[allow(dead_code)]
pub fn scale_png_bytes(png: &[u8], scale: f32) -> Result<Vec<u8>, String> {
    let pm = Pixmap::decode_png(png).map_err(|err| format!("PNG nicht lesbar: {err}"))?;
    let scaled = scale_pixmap(&pm, scale)?;
    scaled
        .encode_png()
        .map_err(|err| format!("PNG-Kodierung fehlgeschlagen: {err}"))
}

/// Skaliert PNG-Bytes und bereitet sie für Tesseract auf (für `--ocr datei.png`).
pub fn prepare_ocr_png_bytes(png: &[u8], scale: f32) -> Result<Vec<u8>, String> {
    let pm = Pixmap::decode_png(png).map_err(|err| format!("PNG nicht lesbar: {err}"))?;
    let scaled = scale_pixmap(&pm, scale)?;
    let prepared = prepare_ocr_pixmap(&scaled)?;
    prepared
        .encode_png()
        .map_err(|err| format!("PNG-Kodierung fehlgeschlagen: {err}"))
}

/// Nur der unannotierte Ausschnitt als PNG.
/// `scale` vergrößert den Ausschnitt.
#[allow(dead_code)]
pub fn base_crop_png(screen: &ScreenImage, sel: Rect, scale: f32) -> Result<Vec<u8>, String> {
    let pm = base_crop_pixmap(screen, sel)?;
    let pm = scale_pixmap(&pm, scale)?;
    pm.encode_png()
        .map_err(|err| format!("PNG-Kodierung fehlgeschlagen: {err}"))
}

/// Unannotierter Ausschnitt als PNG, zusätzlich für Tesseract aufbereitet
/// (Skalierung, Graustufen, Dark-Mode-Invertierung, weißer Rand).
pub fn ocr_crop_png(screen: &ScreenImage, sel: Rect, scale: f32) -> Result<Vec<u8>, String> {
    let pm = base_crop_pixmap(screen, sel)?;
    let pm = scale_pixmap(&pm, scale)?;
    let pm = prepare_ocr_pixmap(&pm)?;
    pm.encode_png()
        .map_err(|err| format!("PNG-Kodierung fehlgeschlagen: {err}"))
}

/// Zeichnet eine Form; `off_x`/`off_y` verschieben die shape-lokalen
/// Koordinaten in den Ausschnitt (die Rundung von `crop_rect`).
pub fn draw_shape(pm: &mut Pixmap, shape: &Shape, font: Option<&FontData>, off_x: f32, off_y: f32) {
    match shape {
        Shape::Rect { rect, color, width } => {
            let r = shift_rect(*rect, off_x, off_y);
            if let Some(r) = sk_rect(r) {
                let path = PathBuilder::from_rect(r);
                stroke(pm, &path, *color, 1.0, *width);
            }
        }
        Shape::Ellipse { rect, color, width } => {
            let r = shift_rect(*rect, off_x, off_y);
            if let Some(r) = sk_rect(r) {
                if let Some(path) = PathBuilder::from_oval(r) {
                    stroke(pm, &path, *color, 1.0, *width);
                }
            }
        }
        Shape::Arrow {
            from,
            to,
            color,
            width,
        } => {
            let from = shift_pt(*from, off_x, off_y);
            let to = shift_pt(*to, off_x, off_y);
            let Some(geom) = arrow_geometry(from, to, *width) else {
                return;
            };
            if let Some(path) = line_path(from, geom.line_end) {
                stroke(pm, &path, *color, 1.0, *width);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(geom.head[0].x, geom.head[0].y);
            pb.line_to(geom.head[1].x, geom.head[1].y);
            pb.line_to(geom.head[2].x, geom.head[2].y);
            pb.close();
            if let Some(path) = pb.finish() {
                fill(pm, &path, *color, 1.0);
            }
        }
        Shape::Pen {
            points,
            color,
            width,
        } => draw_stroke_points(pm, points, *color, 1.0, *width, off_x, off_y),
        Shape::Marker {
            points,
            color,
            width,
        } => {
            let w = marker_width(*width);
            draw_stroke_points(pm, points, *color, MARKER_ALPHA, w, off_x, off_y);
        }
        Shape::Text {
            pos,
            text,
            color,
            size,
        } => {
            if let Some(font) = font {
                let pos = shift_pt(*pos, off_x, off_y);
                draw_text(pm, font, pos, text, *size, *color);
            }
        }
        Shape::Mosaic { rect, block } => {
            let r = shift_rect(*rect, off_x, off_y);
            pixelate(pm, r, *block);
        }
    }
}

fn shift_pt(p: Pt, dx: f32, dy: f32) -> Pt {
    Pt::new(p.x + dx, p.y + dy)
}

fn shift_rect(r: Rect, dx: f32, dy: f32) -> Rect {
    Rect::new(r.x + dx, r.y + dy, r.w, r.h)
}

fn sk_rect(r: Rect) -> Option<tiny_skia::Rect> {
    if r.w <= 0.0 || r.h <= 0.0 {
        return None;
    }
    tiny_skia::Rect::from_xywh(r.x, r.y, r.w, r.h)
}

fn paint_for(color: Rgb, alpha: f32) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(Color::from_rgba8(
        color.r,
        color.g,
        color.b,
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    ));
    paint
}

fn stroke(pm: &mut Pixmap, path: &Path, color: Rgb, alpha: f32, width: f32) {
    if width <= 0.0 {
        return;
    }
    let stroke = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pm.stroke_path(
        path,
        &paint_for(color, alpha),
        &stroke,
        Transform::identity(),
        None,
    );
}

fn fill(pm: &mut Pixmap, path: &Path, color: Rgb, alpha: f32) {
    pm.fill_path(
        path,
        &paint_for(color, alpha),
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

fn line_path(from: Pt, to: Pt) -> Option<Path> {
    if from.dist(to) < 0.25 {
        return None;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(from.x, from.y);
    pb.line_to(to.x, to.y);
    pb.finish()
}

fn draw_stroke_points(
    pm: &mut Pixmap,
    points: &[Pt],
    color: Rgb,
    alpha: f32,
    width: f32,
    off_x: f32,
    off_y: f32,
) {
    if points.is_empty() {
        return;
    }
    if points.len() == 1 {
        let p = shift_pt(points[0], off_x, off_y);
        if let Some(path) = PathBuilder::from_circle(p.x, p.y, (width / 2.0).max(0.5)) {
            fill(pm, &path, color, alpha);
        }
        return;
    }
    let mut pb = PathBuilder::new();
    let first = shift_pt(points[0], off_x, off_y);
    pb.move_to(first.x, first.y);
    for p in &points[1..] {
        let p = shift_pt(*p, off_x, off_y);
        pb.line_to(p.x, p.y);
    }
    if let Some(path) = pb.finish() {
        stroke(pm, &path, color, alpha, width);
    }
}

/// Ersetzt einen Rechtecksbereich durch gemittelte Blöcke (Mosaik).
pub fn pixelate(pm: &mut Pixmap, rect: Rect, block: u32) {
    let w = pm.width();
    let h = pm.height();
    let x0 = rect.x.floor().clamp(0.0, w as f32) as u32;
    let y0 = rect.y.floor().clamp(0.0, h as f32) as u32;
    let x1 = (rect.x + rect.w).ceil().clamp(0.0, w as f32) as u32;
    let y1 = (rect.y + rect.h).ceil().clamp(0.0, h as f32) as u32;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let block = block.max(1);
    let mut y = y0;
    while y < y1 {
        let by1 = (y + block).min(y1);
        let mut x = x0;
        while x < x1 {
            let bx1 = (x + block).min(x1);
            let (mut sr, mut sg, mut sb, mut n) = (0u64, 0u64, 0u64, 0u64);
            {
                let data = pm.data();
                for yy in y..by1 {
                    for xx in x..bx1 {
                        let i = ((yy * w + xx) * 4) as usize;
                        sr += data[i] as u64;
                        sg += data[i + 1] as u64;
                        sb += data[i + 2] as u64;
                        n += 1;
                    }
                }
            }
            let (r, g, b) = ((sr / n) as u8, (sg / n) as u8, (sb / n) as u8);
            let data = pm.data_mut();
            for yy in y..by1 {
                for xx in x..bx1 {
                    let i = ((yy * w + xx) * 4) as usize;
                    data[i] = r;
                    data[i + 1] = g;
                    data[i + 2] = b;
                    data[i + 3] = 255;
                }
            }
            x = bx1;
        }
        y = by1;
    }
}

/// Zeichnet mehrzeiligen Text; `pos` ist die linke obere Ecke der ersten Zeile.
pub fn draw_text(pm: &mut Pixmap, font: &FontData, pos: Pt, text: &str, size: f32, color: Rgb) {
    let Ok(font) = font.font() else {
        return;
    };
    let size = size.max(4.0);
    let scale = PxScale::from(size);
    let scaled = font.as_scaled(scale);
    let line_height = (scaled.height() + scaled.line_gap()).max(size);
    let w = pm.width() as i32;
    let h = pm.height() as i32;
    let mut baseline = pos.y + scaled.ascent();
    for line in text.split('\n') {
        let mut pen = pos.x;
        for ch in line.chars() {
            let id = font.glyph_id(ch);
            let glyph = id.with_scale_and_position(scale, ab_glyph::point(pen, baseline));
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                let ox = bounds.min.x as i32;
                let oy = bounds.min.y as i32;
                let data = pm.data_mut();
                outlined.draw(|gx, gy, coverage| {
                    let x = ox + gx as i32;
                    let y = oy + gy as i32;
                    if x < 0 || y < 0 || x >= w || y >= h {
                        return;
                    }
                    let cov = coverage.clamp(0.0, 1.0);
                    if cov <= 0.0 {
                        return;
                    }
                    let i = ((y as u32 * w as u32 + x as u32) * 4) as usize;
                    let blend = |dst: u8, src: u8| -> u8 {
                        (dst as f32 * (1.0 - cov) + src as f32 * cov).round() as u8
                    };
                    data[i] = blend(data[i], color.r);
                    data[i + 1] = blend(data[i + 1], color.g);
                    data[i + 2] = blend(data[i + 2], color.b);
                });
            }
            pen += scaled.h_advance(id);
        }
        baseline += line_height;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::{Tool, PALETTE};

    fn white_screen(w: u32, h: u32) -> ScreenImage {
        ScreenImage::from_pixels(w, h, vec![255u8; (w * h * 4) as usize])
    }

    fn px(pm: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * pm.width() + x) * 4) as usize;
        let d = pm.data();
        [d[i], d[i + 1], d[i + 2], d[i + 3]]
    }

    #[test]
    fn crop_rect_beschraenkt_und_rundet() {
        assert_eq!(
            crop_rect(Rect::new(0.0, 0.0, 50.0, 40.0), 200, 100),
            (0, 0, 50, 40)
        );
        assert_eq!(
            crop_rect(Rect::new(-5.0, -5.0, 30.0, 30.0), 200, 100),
            (0, 0, 25, 25)
        );
        let (x0, y0, cw, ch) = crop_rect(Rect::new(150.0, 80.0, 100.0, 100.0), 200, 100);
        assert_eq!((x0, y0, cw, ch), (150, 80, 50, 20));
        let (_, _, cw, ch) = crop_rect(Rect::new(300.0, 300.0, 10.0, 10.0), 200, 100);
        assert!(cw >= 1 && ch >= 1);
    }

    #[test]
    fn rechteck_zeichnet_rand_aber_keine_mitte() {
        let screen = white_screen(100, 100);
        let red = PALETTE[0].1;
        let shapes = vec![Shape::Rect {
            rect: Rect::new(10.0, 10.0, 60.0, 40.0),
            color: red,
            width: 4.0,
        }];
        let pm =
            render_selection(&screen, Rect::new(0.0, 0.0, 100.0, 100.0), &shapes, None).unwrap();
        // Oberkante bei y=10, Mitte x=40
        let edge = px(&pm, 40, 10);
        assert!(
            edge[0] > 180 && edge[1] < 140,
            "Kante sollte rot sein: {edge:?}"
        );
        // Inneres bleibt weiß
        assert_eq!(px(&pm, 40, 30), [255, 255, 255, 255]);
        // Außenbereich an derselben Spalte bleibt weiß
        assert_eq!(px(&pm, 40, 80), [255, 255, 255, 255]);
    }

    #[test]
    fn ausschnitt_verschiebt_annotationskoordinaten() {
        let screen = white_screen(100, 100);
        let red = PALETTE[0].1;
        // Shape lokal bei (0,0,10,10), Auswahl beginnt bei (50,60)
        let shapes = vec![Shape::Rect {
            rect: Rect::new(0.0, 0.0, 10.0, 10.0),
            color: red,
            width: 3.0,
        }];
        let pm =
            render_selection(&screen, Rect::new(50.0, 60.0, 30.0, 30.0), &shapes, None).unwrap();
        assert_eq!((pm.width(), pm.height()), (30, 30));
        let edge = px(&pm, 5, 0);
        assert!(
            edge[0] > 180 && edge[1] < 140,
            "lokale Kante oben: {edge:?}"
        );
    }

    #[test]
    fn pfeil_zeichnet_kopf_und_schaft() {
        let screen = white_screen(120, 60);
        let blue = PALETTE[3].1;
        let shapes = vec![Shape::Arrow {
            from: Pt::new(10.0, 30.0),
            to: Pt::new(110.0, 30.0),
            color: blue,
            width: 4.0,
        }];
        let pm =
            render_selection(&screen, Rect::new(0.0, 0.0, 120.0, 60.0), &shapes, None).unwrap();
        let shaft = px(&pm, 40, 30);
        assert!(shaft[2] > 180 && shaft[0] < 150, "Schaft: {shaft:?}");
        let head = px(&pm, 105, 30);
        assert!(head[2] > 180 && head[0] < 150, "Pfeilkopf: {head:?}");
        assert_eq!(px(&pm, 40, 5), [255, 255, 255, 255]);
    }

    #[test]
    fn stift_und_marker_zeichnen() {
        let screen = white_screen(60, 60);
        let green = PALETTE[2].1;
        let shapes = vec![
            Shape::Pen {
                points: vec![Pt::new(5.0, 10.0), Pt::new(55.0, 10.0)],
                color: green,
                width: 4.0,
            },
            Shape::Marker {
                points: vec![Pt::new(5.0, 40.0), Pt::new(55.0, 40.0)],
                color: green,
                width: 4.0,
            },
        ];
        let pm = render_selection(&screen, Rect::new(0.0, 0.0, 60.0, 60.0), &shapes, None).unwrap();
        let pen = px(&pm, 30, 10);
        assert!(pen[1] > 150 && pen[0] < 150, "Stift: {pen:?}");
        let marker = px(&pm, 30, 40);
        // Marker ist halbtransparent: grünlicher Mix, aber nicht voll deckend
        assert!(marker[1] > 180 && marker[0] < 250, "Marker: {marker:?}");
        assert_ne!(marker, pen);
    }

    #[test]
    fn mosaik_mittelt_bloecke() {
        // 24×24, roter Kanal = x*10 (0..230), grün/blau 0
        let mut rgba = vec![0u8; 24 * 24 * 4];
        for y in 0..24u32 {
            for x in 0..24u32 {
                let i = ((y * 24 + x) * 4) as usize;
                rgba[i] = (x * 10) as u8;
                rgba[i + 3] = 255;
            }
        }
        let screen = ScreenImage::from_pixels(24, 24, rgba);
        let shapes = vec![Shape::Mosaic {
            rect: Rect::new(0.0, 0.0, 24.0, 24.0),
            block: 12,
        }];
        let pm = render_selection(&screen, Rect::new(0.0, 0.0, 24.0, 24.0), &shapes, None).unwrap();
        // Block 1: x 0..12 → Mittelwert von 0,10,…,110 = 55
        assert_eq!(px(&pm, 2, 2)[0], 55);
        assert_eq!(px(&pm, 11, 11)[0], 55);
        // Block 2: x 12..24 → Mittelwert 120..230 = 175
        assert_eq!(px(&pm, 12, 2)[0], 175);
        assert_eq!(px(&pm, 23, 23)[0], 175);
    }

    #[test]
    fn text_erzeugt_dunkle_pixel() {
        let Ok(font) = FontData::load() else {
            return; // ohne Systemschrift überspringen
        };
        let screen = white_screen(160, 60);
        let black = PALETTE[4].1;
        let shapes = vec![Shape::Text {
            pos: Pt::new(10.0, 10.0),
            text: "Hallo".into(),
            color: black,
            size: 28.0,
        }];
        let pm = render_selection(
            &screen,
            Rect::new(0.0, 0.0, 160.0, 60.0),
            &shapes,
            Some(&font),
        )
        .unwrap();
        let dark = pm
            .data()
            .chunks_exact(4)
            .filter(|p| p[0] < 100 && p[1] < 100 && p[2] < 100)
            .count();
        assert!(dark > 30, "erwarte Textpixel, fand {dark}");
    }

    #[test]
    fn skalieren_aendert_masse_und_erhaelt_farbe() {
        let screen = white_screen(40, 20);
        let png = base_crop_png(&screen, Rect::new(0.0, 0.0, 40.0, 20.0), 1.5).unwrap();
        let pm = Pixmap::decode_png(&png).unwrap();
        assert_eq!((pm.width(), pm.height()), (60, 30));
        assert_eq!(px(&pm, 30, 15), [255, 255, 255, 255]);

        let png1 = base_crop_png(&screen, Rect::new(0.0, 0.0, 40.0, 20.0), 1.0).unwrap();
        let pm1 = Pixmap::decode_png(&png1).unwrap();
        assert_eq!((pm1.width(), pm1.height()), (40, 20));
    }

    #[test]
    fn skalieren_begrenzt_auf_drei_und_faellt_bei_unsinn_zurueck() {
        let pm = Pixmap::new(10, 10).unwrap();
        let big = scale_pixmap(&pm, 99.0).unwrap();
        assert_eq!(big.width(), 30);
        let nan = scale_pixmap(&pm, f32::NAN).unwrap();
        assert_eq!(nan.width(), 10);
        let tiny = scale_pixmap(&pm, 0.2).unwrap();
        assert_eq!(tiny.width(), 10);
    }

    #[test]
    fn scale_png_bytes_lehnt_kaputte_daten_ab() {
        assert!(scale_png_bytes(b"kein png", 1.5).is_err());
    }

    #[test]
    fn prepare_ocr_pixmap_invertiert_dunkle_bilder_und_ergaenzt_rand() {
        let mut dark = Pixmap::new(10, 10).unwrap();
        dark.fill(Color::from_rgba8(20, 20, 20, 255));
        let out = prepare_ocr_pixmap(&dark).unwrap();
        assert_eq!(out.width(), 10 + OCR_PADDING * 2);
        assert_eq!(out.height(), 10 + OCR_PADDING * 2);
        // Rand oben links ist weiß
        let corner = out.pixel(0, 0).unwrap();
        assert_eq!(
            [corner.red(), corner.green(), corner.blue(), corner.alpha()],
            [255, 255, 255, 255]
        );
        // Inneres wurde von 20 auf 235 invertiert
        let center = out.pixel(OCR_PADDING + 2, OCR_PADDING + 2).unwrap();
        assert_eq!(
            [center.red(), center.green(), center.blue(), center.alpha()],
            [235, 235, 235, 255]
        );
    }

    #[test]
    fn prepare_ocr_pixmap_laesst_helle_bilder_uninvertiert() {
        let mut light = Pixmap::new(8, 8).unwrap();
        light.fill(Color::from_rgba8(240, 240, 240, 255));
        let out = prepare_ocr_pixmap(&light).unwrap();
        let center = out.pixel(OCR_PADDING + 1, OCR_PADDING + 1).unwrap();
        assert_eq!(
            [center.red(), center.green(), center.blue(), center.alpha()],
            [240, 240, 240, 255]
        );
    }

    #[test]
    fn tool_liste_ist_vollstaendig() {
        assert_eq!(Tool::ALL.len(), 7);
        assert_eq!(Tool::Mosaic.label(), "Mosaik");
    }
}
