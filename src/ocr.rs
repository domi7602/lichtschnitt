//! Texterkennung über die Tesseract-CLI (Tesseract 5, Pakete tesseract +
//! tesseract-data-*). Läuft auf Wunsch in einem eigenen Thread.

use std::fmt;
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::config::{runtime_dir, Config};

#[derive(Debug, Clone, PartialEq)]
pub enum OcrError {
    Missing,
    Failed(String),
}

impl fmt::Display for OcrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OcrError::Missing => write!(
                f,
                "Tesseract ist nicht installiert. Bitte „tesseract“ sowie die Sprachpakete \
                 tesseract-data-deu und tesseract-data-eng installieren."
            ),
            OcrError::Failed(msg) => write!(f, "Texterkennung fehlgeschlagen: {msg}"),
        }
    }
}

impl std::error::Error for OcrError {}

/// Erkennt Text in einer Bilddatei (PNG, JPEG, TIFF, …), die Tesseract lesen kann.
pub fn ocr_file(path: &Path, languages: &str, psm: u32) -> Result<String, OcrError> {
    let output = Command::new("tesseract")
        .arg(path)
        .arg("stdout")
        .arg("-l")
        .arg(languages)
        .arg("--psm")
        .arg(psm.to_string())
        .output();
    match output {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Err(OcrError::Missing),
        Err(err) => Err(OcrError::Failed(err.to_string())),
        Ok(out) => {
            if out.status.success() {
                Ok(String::from_utf8_lossy(&out.stdout)
                    .trim_end_matches(['\n', '\r', ' ', '\t'])
                    .to_string())
            } else {
                let stderr = String::from_utf8_lossy(&out.stderr);
                let msg = stderr.trim();
                Err(OcrError::Failed(if msg.is_empty() {
                    format!("tesseract endete mit {}", out.status)
                } else {
                    msg.to_string()
                }))
            }
        }
    }
}

/// Erkennt Text in einer Bilddatei mit den Einstellungen aus der
/// Konfiguration. PNGs werden vorher um `ocr_scale` vergrößert (Tesseract
/// erkennt kleine Bildschirmschrift auf hochskalierten Bildern deutlich
/// besser); andere Formate gehen unverändert an Tesseract.
pub fn ocr_path(path: &Path, config: &Config) -> Result<String, OcrError> {
    let scale = config.ocr_scale;
    if scale.is_finite() && scale > 1.01 {
        if let Ok(bytes) = fs::read(path) {
            if let Ok(scaled) = crate::render::scale_png_bytes(&bytes, scale) {
                return ocr_png_bytes(&scaled, &config.ocr_languages, config.ocr_psm);
            }
        }
    }
    ocr_file(path, &config.ocr_languages, config.ocr_psm)
}

/// Erkennt Text in PNG-Bytes: schreibt sie in ein temporäres Verzeichnis,
/// ruft Tesseract auf und räumt danach auf.
pub fn ocr_png_bytes(png: &[u8], languages: &str, psm: u32) -> Result<String, OcrError> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = runtime_dir().join(format!("lichtschnitt-ocr-{}-{nanos}", std::process::id()));
    if let Err(err) = fs::create_dir_all(&dir) {
        return Err(OcrError::Failed(format!(
            "Temp-Ordner {} lässt sich nicht anlegen: {err}",
            dir.display()
        )));
    }
    let input = dir.join("ausschnitt.png");
    let result = fs::write(&input, png)
        .map_err(|err| OcrError::Failed(format!("Temp-Bild nicht schreibbar: {err}")))
        .and_then(|_| ocr_file(&input, languages, psm));
    let _ = fs::remove_dir_all(&dir);
    result
}
