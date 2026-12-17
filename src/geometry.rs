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

    /// Verschiebt das Rechteck um `(dx, dy)`, behält Größe bei und klemmt
    /// es in `[0, max_w] × [0, max_h]`.
    pub fn move_clamped(&self, dx: f32, dy: f32, max_w: f32, max_h: f32) -> Self {
        let max_x = (max_w - self.w).max(0.0);
        let max_y = (max_h - self.h).max(0.0);
        Self {
            x: (self.x + dx).clamp(0.0, max_x),
            y: (self.y + dy).clamp(0.0, max_y),
            w: self.w.min(max_w),
            h: self.h.min(max_h),
        }
    }

    /// Zieht einen der 8 Griffe an `pos`, hält dabei `min_size` ein und
    /// klemmt auf `[0, max_w] × [0, max_h]`.
    pub fn resize_handle(
        &self,
        handle: Handle,
        pos: Pt,
        min_size: f32,
        max_w: f32,
        max_h: f32,
    ) -> Self {
        let min_s = min_size.max(1.0);
        let mut x0 = self.x;
        let mut y0 = self.y;
        let mut x1 = self.right();
        let mut y1 = self.bottom();
        let px = pos.x.clamp(0.0, max_w);
        let py = pos.y.clamp(0.0, max_h);

        match handle {
            Handle::TopLeft | Handle::Left | Handle::BottomLeft => {
                x0 = px.min(x1 - min_s).max(0.0);
            }
            Handle::TopRight | Handle::Right | Handle::BottomRight => {
                x1 = px.max(x0 + min_s).min(max_w);
            }
            Handle::Top | Handle::Bottom => {}
        }

        match handle {
            Handle::TopLeft | Handle::Top | Handle::TopRight => {
                y0 = py.min(y1 - min_s).max(0.0);
            }
            Handle::BottomLeft | Handle::Bottom | Handle::BottomRight => {
                y1 = py.max(y0 + min_s).min(max_h);
            }
            Handle::Left | Handle::Right => {}
        }

        Self {
            x: x0,
            y: y0,
            w: (x1 - x0).max(min_s),
            h: (y1 - y0).max(min_s),
        }
    }

    /// Prüft, ob `p` innerhalb `radius` auf einem der 8 Griffe liegt (Ecken zuerst).
    pub fn hit_handle(&self, p: Pt, radius: f32) -> Option<Handle> {
        Handle::ALL
            .into_iter()
            .find(|h| h.anchor(*self).dist(p) <= radius)
    }

    /// Prüft, ob `p` nahe am Rahmen des Rechtecks liegt (zum Verschieben).
    pub fn on_border(&self, p: Pt, margin: f32) -> bool {
        let outer = Self::new(
            self.x - margin,
            self.y - margin,
            self.w + margin * 2.0,
            self.h + margin * 2.0,
        );
        let inner = Self::new(
            self.x + margin,
            self.y + margin,
            (self.w - margin * 2.0).max(0.0),
            (self.h - margin * 2.0).max(0.0),
        );
        outer.contains(p) && !inner.contains(p)
    }
}

pub const MIN_SELECTION: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Top,
    Bottom,
    Left,
    Right,
}

impl Handle {
    /// Ecken vor Kanten, damit kleine Auswahlen an den Ecken greifbar bleiben.
    pub const ALL: [Handle; 8] = [
        Handle::TopLeft,
        Handle::TopRight,
        Handle::BottomLeft,
        Handle::BottomRight,
        Handle::Top,
        Handle::Bottom,
        Handle::Left,
        Handle::Right,
    ];

    pub fn anchor(&self, r: Rect) -> Pt {
        let mx = r.x + r.w * 0.5;
        let my = r.y + r.h * 0.5;
        match self {
            Handle::TopLeft => Pt::new(r.x, r.y),
            Handle::Top => Pt::new(mx, r.y),
            Handle::TopRight => Pt::new(r.right(), r.y),
            Handle::Right => Pt::new(r.right(), my),
            Handle::BottomRight => Pt::new(r.right(), r.bottom()),
            Handle::Bottom => Pt::new(mx, r.bottom()),
            Handle::BottomLeft => Pt::new(r.x, r.bottom()),
            Handle::Left => Pt::new(r.x, my),
        }
    }
}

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

    #[test]
    fn move_clamped_haelt_groesse_und_bildgrenzen() {
        let r = Rect::new(50.0, 40.0, 100.0, 60.0);
        assert_eq!(
            r.move_clamped(30.0, -10.0, 300.0, 200.0),
            Rect::new(80.0, 30.0, 100.0, 60.0)
        );
        // Klemmt an oberen/rechten Rand
        assert_eq!(
            r.move_clamped(500.0, -200.0, 300.0, 200.0),
            Rect::new(200.0, 0.0, 100.0, 60.0)
        );
    }

    #[test]
    fn resize_handle_passt_kanten_an_und_unterschreitet_min_nicht() {
        let r = Rect::new(100.0, 100.0, 80.0, 60.0);
        let resized = r.resize_handle(Handle::TopLeft, Pt::new(60.0, 80.0), 8.0, 500.0, 500.0);
        assert_eq!(resized, Rect::new(60.0, 80.0, 120.0, 80.0));

        // Zu weit nach rechts gezogen: Mindestbreite 8 bleibt erhalten
        let clamped = r.resize_handle(Handle::Left, Pt::new(250.0, 120.0), 8.0, 500.0, 500.0);
        assert_eq!(clamped, Rect::new(172.0, 100.0, 8.0, 60.0));
    }

    #[test]
    fn hit_handle_und_on_border() {
        let r = Rect::new(100.0, 100.0, 80.0, 60.0);
        assert_eq!(r.hit_handle(Pt::new(101.0, 99.0), 8.0), Some(Handle::TopLeft));
        assert_eq!(r.hit_handle(Pt::new(140.0, 161.0), 8.0), Some(Handle::Bottom));
        assert_eq!(r.hit_handle(Pt::new(140.0, 130.0), 8.0), None);
        assert!(r.on_border(Pt::new(120.0, 101.0), 6.0));
        assert!(!r.on_border(Pt::new(140.0, 130.0), 6.0));
    }
}
