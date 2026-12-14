//! Grundgeometrie in Bildpixeln. Bewusst frei von GUI-Typen, damit sie
//! testbar bleibt.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pt {
    pub x: f32,
    pub y: f32,
}

impl Pt {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn dist(&self, other: Pt) -> f32 {
        ((self.x - other.x).powi(2) + (self.y - other.y).powi(2)).sqrt()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Rechteck aus zwei beliebigen Eckpunkten (auch „rückwärts" gezogen).
    pub fn from_points(a: Pt, b: Pt) -> Self {
        Self {
            x: a.x.min(b.x),
            y: a.y.min(b.y),
            w: (a.x - b.x).abs(),
            h: (a.y - b.y).abs(),
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn contains(&self, p: Pt) -> bool {
        p.x >= self.x && p.y >= self.y && p.x <= self.right() && p.y <= self.bottom()
    }

    /// Beschneidet das Rechteck auf das Bild `[0, w] × [0, h]`.
    pub fn clamp_to(&self, w: f32, h: f32) -> Self {
        let x0 = self.x.clamp(0.0, w);
        let y0 = self.y.clamp(0.0, h);
        let x1 = self.right().clamp(0.0, w);
        let y1 = self.bottom().clamp(0.0, h);
        Self {
            x: x0,
            y: y0,
            w: (x1 - x0).max(0.0),
            h: (y1 - y0).max(0.0),
        }
    }

    #[allow(dead_code)]
    pub fn intersect(&self, other: &Self) -> Self {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        Self {
            x: x0,
            y: y0,
            w: (x1 - x0).max(0.0),
            h: (y1 - y0).max(0.0),
        }
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    /// Kleine versehentliche Wischer erzeugen keine Auswahl.
    pub fn is_usable(&self) -> bool {
        self.w >= MIN_SELECTION && self.h >= MIN_SELECTION
    }
}

pub const MIN_SELECTION: f32 = 3.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_points_normalisiert_rueckwaerts_ziehen() {
        let r = Rect::from_points(Pt::new(100.0, 80.0), Pt::new(20.0, 10.0));
        assert_eq!(r, Rect::new(20.0, 10.0, 80.0, 70.0));
    }

    #[test]
    fn contains_prueft_raender() {
        let r = Rect::new(10.0, 10.0, 50.0, 20.0);
        assert!(r.contains(Pt::new(10.0, 10.0)));
        assert!(r.contains(Pt::new(60.0, 30.0)));
        assert!(!r.contains(Pt::new(60.1, 30.0)));
        assert!(!r.contains(Pt::new(5.0, 5.0)));
    }

    #[test]
    fn clamp_to_begrenzt_auf_bild() {
        let r = Rect::new(-10.0, -5.0, 120.0, 60.0).clamp_to(100.0, 50.0);
        assert_eq!(r, Rect::new(0.0, 0.0, 100.0, 50.0));
        let outside = Rect::new(200.0, 200.0, 10.0, 10.0).clamp_to(100.0, 50.0);
        assert_eq!(outside.w, 0.0);
        assert!(outside.is_empty());
    }

    #[test]
    fn intersect_schneidet() {
        let a = Rect::new(0.0, 0.0, 100.0, 100.0);
        let b = Rect::new(50.0, 60.0, 100.0, 100.0);
        assert_eq!(a.intersect(&b), Rect::new(50.0, 60.0, 50.0, 40.0));
    }

    #[test]
    fn usable_lehnt_winzige_auswahl_ab() {
        assert!(!Rect::new(0.0, 0.0, 2.0, 50.0).is_usable());
        assert!(Rect::new(0.0, 0.0, 3.0, 3.0).is_usable());
    }
}
