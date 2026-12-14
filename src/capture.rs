//! Bildschirmfoto über X11 (Root-Window). Liefert RGBA8 in Bildschirmpixeln.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, ImageFormat, ImageOrder};

/// Kompletter Bildschirm als RGBA8, zeilenweise von oben nach unten.
#[derive(Clone)]
pub struct ScreenImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl ScreenImage {
    /// Pixel an (x, y) als RGBA; außerhalb `None`.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = ((y * self.width + x) * 4) as usize;
        Some([
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ])
    }

    pub fn from_pixels(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        debug_assert_eq!(rgba.len(), (width * height * 4) as usize);
        Self {
            width,
            height,
            rgba,
        }
    }
}

pub fn capture_screen() -> Result<ScreenImage, Box<dyn std::error::Error>> {
    let (conn, screen_num) = x11rb::connect(None)?;
    let setup = conn.setup();
    let screen = &setup.roots[screen_num];
    let width = screen.width_in_pixels as u32;
    let height = screen.height_in_pixels as u32;
    if width > u16::MAX as u32 || height > u16::MAX as u32 {
        return Err("Bildschirm ist für einen einzelnen X11-Schnappschuss zu groß".into());
    }
    let reply = conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            screen.root,
            0,
            0,
            width as u16,
            height as u16,
            !0,
        )?
        .reply()?;

    let bits_per_pixel = setup
        .pixmap_formats
        .iter()
        .find(|f| f.depth == reply.depth)
        .map(|f| f.bits_per_pixel)
        .unwrap_or(32) as usize;
    let lsb = setup.image_byte_order == ImageOrder::LSB_FIRST;

    let needed = width as usize * height as usize * 4;
    if reply.data.len() < needed {
        return Err(format!(
            "Unerwartete Bilddaten: {} Bytes für {}×{}",
            reply.data.len(),
            width,
            height
        )
        .into());
    }

    let src = &reply.data;
    let mut rgba = vec![0u8; needed];
    match (bits_per_pixel, lsb) {
        (32, true) => {
            // B, G, R, X auf little-endian Maschinen (Standardfall X11).
            for (chunk, out) in src.chunks_exact(4).zip(rgba.chunks_exact_mut(4)) {
                out[0] = chunk[2];
                out[1] = chunk[1];
                out[2] = chunk[0];
                out[3] = 255;
            }
        }
        (32, false) => {
            // X, R, G, B auf big-endian Maschinen.
            for (chunk, out) in src.chunks_exact(4).zip(rgba.chunks_exact_mut(4)) {
                out[0] = chunk[1];
                out[1] = chunk[2];
                out[2] = chunk[3];
                out[3] = 255;
            }
        }
        (24, true) => {
            for (chunk, out) in src.chunks_exact(3).zip(rgba.chunks_exact_mut(4)) {
                out[0] = chunk[2];
                out[1] = chunk[1];
                out[2] = chunk[0];
                out[3] = 255;
            }
        }
        (24, false) => {
            for (chunk, out) in src.chunks_exact(3).zip(rgba.chunks_exact_mut(4)) {
                out[0] = chunk[0];
                out[1] = chunk[1];
                out[2] = chunk[2];
                out[3] = 255;
            }
        }
        (bpp, _) => return Err(format!("Nicht unterstütztes Pixelformat: {bpp} Bit/Pixel").into()),
    }

    Ok(ScreenImage::from_pixels(width, height, rgba))
}
