//! Dateinamen und Ablage gespeicherter Schnipsel.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};

/// `Lichtschnitt_2026-12-14_19-05-33.png`
pub fn png_file_name(now: DateTime<Local>) -> String {
    format!("Lichtschnitt_{}.png", now.format("%Y-%m-%d_%H-%M-%S"))
}

pub fn txt_file_name(png_name: &str) -> String {
    let stem = png_name.strip_suffix(".png").unwrap_or(png_name);
    format!("{stem}.txt")
}

/// Schreibt `bytes` nach `dir/name`; existiert die Datei, wird `_2`, `_3` …
/// angehängt, damit nichts überschrieben wird.
pub fn save_bytes(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let mut candidate = dir.join(name);
    if candidate.exists() {
        let (stem, ext) = match name.rsplit_once('.') {
            Some((stem, ext)) => (stem.to_string(), format!(".{ext}")),
            None => (name.to_string(), String::new()),
        };
        for n in 2u32.. {
            let next = dir.join(format!("{stem}_{n}{ext}"));
            if !next.exists() {
                candidate = next;
                break;
            }
        }
    }
    fs::write(&candidate, bytes)?;
    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lichtschnitt-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn dateiname_hat_zeitstempel() {
        let now = Local.with_ymd_and_hms(2026, 12, 14, 19, 5, 33).unwrap();
        assert_eq!(png_file_name(now), "Lichtschnitt_2026-12-14_19-05-33.png");
        assert_eq!(
            txt_file_name("Lichtschnitt_2026-12-14_19-05-33.png"),
            "Lichtschnitt_2026-12-14_19-05-33.txt"
        );
    }

    #[test]
    fn kollision_bekommt_zaehler() {
        let dir = temp_dir("kollision");
        let a = save_bytes(&dir, "bild.png", b"eins").unwrap();
        let b = save_bytes(&dir, "bild.png", b"zwei").unwrap();
        let c = save_bytes(&dir, "bild.png", b"drei").unwrap();
        assert_eq!(a.file_name().unwrap(), "bild.png");
        assert_eq!(b.file_name().unwrap(), "bild_2.png");
        assert_eq!(c.file_name().unwrap(), "bild_3.png");
        assert_eq!(fs::read(&b).unwrap(), b"zwei");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn legt_ordner_an() {
        let dir = temp_dir("ordner").join("tief/innen");
        let path = save_bytes(&dir, "x.txt", b"ok").unwrap();
        assert!(path.exists());
        fs::remove_dir_all(dir.parent().unwrap().parent().unwrap()).unwrap();
    }
}
