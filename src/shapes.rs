//! Annotationen als Vektormodell in auswahl-lokalen Bildpixeln
//! (0,0 = linke obere Ecke des Ausschnitts). Vorschau und Export lesen
//! dieselben Shapes.

use crate::geometry::{Pt, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Rect,
    Ellipse,
    Arrow,
    Pen,
    Marker,
    Text,
    Mosaic,
}

impl Tool {
    pub const ALL: [Tool; 7] = [
        Tool::Rect,
        Tool::Ellipse,
        Tool::Arrow,
        Tool::Pen,
        Tool::Marker,
        Tool::Text,
        Tool::Mosaic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Rect => "Rechteck",
            Tool::Ellipse => "Ellipse",
            Tool::Arrow => "Pfeil",
            Tool::Pen => "Stift",
            Tool::Marker => "Marker",
            Tool::Text => "Text",
            Tool::Mosaic => "Mosaik",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

pub const PALETTE: [(&str, Rgb); 6] = [
    (
        "Rot",
        Rgb {
            r: 229,
            g: 72,
            b: 77,
        },
    ),
    (
        "Gelb",
        Rgb {
            r: 245,
            g: 197,
            b: 66,
        },
    ),
    (
        "Grün",
        Rgb {
            r: 61,
            g: 187,
            b: 107,
        },
    ),
    (
        "Blau",
        Rgb {
            r: 59,
            g: 130,
            b: 246,
        },
    ),
    (
        "Schwarz",
        Rgb {
            r: 17,
            g: 17,
            b: 17,
        },
    ),
    (
        "Weiß",
        Rgb {
            r: 255,
            g: 255,
            b: 255,
        },
    ),
];

/// Deckkraft des Textmarkers.
pub const MARKER_ALPHA: f32 = 0.38;
/// Kantenlänge eines Mosaikblocks in Pixeln.
pub const MOSAIC_BLOCK: u32 = 12;

pub fn marker_width(width: f32) -> f32 {
    (width * 3.0).max(10.0)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Rect {
        rect: Rect,
        color: Rgb,
        width: f32,
    },
    Ellipse {
        rect: Rect,
        color: Rgb,
        width: f32,
    },
    Arrow {
        from: Pt,
        to: Pt,
        color: Rgb,
        width: f32,
    },
    Pen {
        points: Vec<Pt>,
        color: Rgb,
        width: f32,
    },
    Marker {
        points: Vec<Pt>,
        color: Rgb,
        width: f32,
    },
    Text {
        pos: Pt,
        text: String,
        color: Rgb,
        size: f32,
    },
    Mosaic {
        rect: Rect,
        block: u32,
    },
}

impl Shape {
    /// Verschiebt eine Form um `(dx, dy)` in lokalen Bildpixeln.
    pub fn translate(&mut self, dx: f32, dy: f32) {
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        match self {
            Shape::Rect { rect, .. } | Shape::Ellipse { rect, .. } | Shape::Mosaic { rect, .. } => {
                rect.x += dx;
                rect.y += dy;
            }
            Shape::Arrow { from, to, .. } => {
                from.x += dx;
                from.y += dy;
                to.x += dx;
                to.y += dy;
            }
            Shape::Pen { points, .. } | Shape::Marker { points, .. } => {
                for p in points {
                    p.x += dx;
                    p.y += dy;
                }
            }
            Shape::Text { pos, .. } => {
                pos.x += dx;
                pos.y += dy;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArrowGeom {
    /// Ende des Schafts; der Pfeilkopf übernimmt die Spitze.
    pub line_end: Pt,
    /// Spitze, linke und rechte Ecke des Dreiecks.
    pub head: [Pt; 3],
}

/// Berechnet Schaft-Ende und Pfeilkopf-Dreieck. `None`, wenn die Strecke
/// zu kurz für einen sinnvollen Pfeil ist.
pub fn arrow_geometry(from: Pt, to: Pt, width: f32) -> Option<ArrowGeom> {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 2.0 {
        return None;
    }
    let ux = dx / len;
    let uy = dy / len;
    let head_len = (12.0 + width * 2.5).min(len * 0.6);
    let half_w = (4.5 + width * 1.1).min(head_len * 0.6);
    let base = Pt::new(to.x - ux * head_len, to.y - uy * head_len);
    let (px, py) = (-uy, ux);
    Some(ArrowGeom {
        line_end: base,
        head: [
            to,
            Pt::new(base.x + px * half_w, base.y + py * half_w),
            Pt::new(base.x - px * half_w, base.y - py * half_w),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pfeilspitze_zeigt_nach_to() {
        let g = arrow_geometry(Pt::new(10.0, 10.0), Pt::new(110.0, 10.0), 3.0).unwrap();
        assert_eq!(g.head[0], Pt::new(110.0, 10.0));
        // Kopf sitzt links der Spitze, Basis senkrecht zur Richtung.
        assert!(g.line_end.x < 110.0);
        assert!((g.head[1].x - g.head[2].x).abs() < 1e-4);
        assert!((g.head[1].y - g.head[2].y).abs() > 1.0);
    }

    #[test]
    fn zu_kurzer_pfeil_hat_keine_geometrie() {
        assert!(arrow_geometry(Pt::new(0.0, 0.0), Pt::new(1.0, 0.0), 2.0).is_none());
    }

    #[test]
    fn marker_ist_mindestens_zehn_pixel_breit() {
        assert_eq!(marker_width(2.0), 10.0);
        assert_eq!(marker_width(6.0), 18.0);
    }
}
