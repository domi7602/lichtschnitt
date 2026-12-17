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
                Ok(clean_ocr_text(&String::from_utf8_lossy(&out.stdout)))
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

/// Bereinigt rohe Tesseract-Ausgabe:
/// - entfernt Form-Feed (`\x0c`) und `\r`
/// - entfernt Leerzeichen am Zeilenende
/// - fasst mehrere Leerzeilen auf maximal eine zusammen
/// - entfernt führende und abschließende Leerzeilen
pub fn clean_ocr_text(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n").replace(['\r', '\x0c'], "");
    let mut lines: Vec<&str> = Vec::new();
    let mut blank_run = 0usize;

    for line in normalized.lines() {
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            if !lines.is_empty() && blank_run == 0 {
                lines.push("");
                blank_run = 1;
            }
        } else {
            lines.push(trimmed);
            blank_run = 0;
        }
    }

    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }

    lines.join("\n")
}

/// Fügt umgebrochene Zeilen innerhalb von Absätzen zu Fließtext zusammen;
/// Leerzeilen zwischen Absätzen bleiben erhalten.
pub fn join_wrapped_lines(text: &str) -> String {
    let cleaned = clean_ocr_text(text);
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();

    for line in cleaned.lines() {
        if line.is_empty() {
            if !current.is_empty() {
                paragraphs.push(current.join(" "));
                current.clear();
            }
        } else {
            current.push(line.trim());
        }
    }
    if !current.is_empty() {
        paragraphs.push(current.join(" "));
    }

    paragraphs.join("\n\n")
}

/// Erkennt Text in einer Bilddatei mit den Einstellungen aus der
/// Konfiguration. PNGs werden vorab skaliert und für Tesseract aufbereitet
/// (Graustufen, Dark-Mode-Invertierung, Rand); andere Formate gehen
/// unverändert an Tesseract.
pub fn ocr_path(path: &Path, config: &Config) -> Result<String, OcrError> {
    if let Ok(bytes) = fs::read(path) {
        if let Ok(prepared) = crate::render::prepare_ocr_png_bytes(&bytes, config.ocr_scale) {
            return ocr_png_bytes(&prepared, &config.ocr_languages, config.ocr_psm);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_ocr_text_entfernt_muell_und_leere_raender() {
        let raw = "\n  \r\nHallo Welt   \r\n\n\n\nZweite Zeile\t \n\x0c\n";
        assert_eq!(clean_ocr_text(raw), "Hallo Welt\n\nZweite Zeile");
    }

    #[test]
    fn join_wrapped_lines_verbindet_absaetze_sauber() {
        let text = "Erste Zeile\n  zweite Zeile\n\nNeuer Absatz\nmit Fortsetzung";
        assert_eq!(
            join_wrapped_lines(text),
            "Erste Zeile zweite Zeile\n\nNeuer Absatz mit Fortsetzung"
        );
    }
}
