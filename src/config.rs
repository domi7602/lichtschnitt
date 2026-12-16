//! Konfiguration unter `~/.config/lichtschnitt/config.toml`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_SAVE_DIR: &str = "~/Bilder/Schnipsel";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Zielordner für gespeicherte Schnipsel (Tilde wird aufgelöst).
    pub save_dir: String,
    /// Tesseract-Sprachen, z. B. "deu+eng".
    pub ocr_languages: String,
    /// Tesseract-Seitenmodus (3 = automatisch, 6 = ein Textblock, 11 = verstreut).
    pub ocr_psm: u32,
    /// Vergrößerung des Ausschnitts vor der Texterkennung (1.0 = aus,
    /// 1.5 = gut für Bildschirmtext mit kleiner Schrift; max. 3.0).
    pub ocr_scale: f32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            save_dir: DEFAULT_SAVE_DIR.to_string(),
            ocr_languages: "deu+eng".to_string(),
            ocr_psm: 3,
            ocr_scale: 1.5,
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        config_dir().join("lichtschnitt").join("config.toml")
    }

    pub fn load() -> Self {
        let path = Self::path();
        match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str::<Config>(&text) {
                Ok(cfg) => cfg,
                Err(err) => {
                    eprintln!(
                        "lichtschnitt: Konfiguration {} unlesbar: {err}",
                        path.display()
                    );
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path();
        ensure_parent(&path)?;
        let text = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::other(e))?;
        std::fs::write(path, text)
    }

    pub fn save_dir_path(&self) -> PathBuf {
        expand_tilde(&self.save_dir)
    }
}

pub fn expand_tilde(path: &str) -> PathBuf {
    if path == "~" {
        return home_dir();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return home_dir().join(rest);
    }
    PathBuf::from(path)
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"))
}

pub fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// Kleiner Helfer für Tests und Aufrufer, die einen Pfad direkt brauchen.
#[allow(dead_code)]
pub fn ensure_parent(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fehlende_felder_nehmen_standardwerte() {
        let cfg: Config = toml::from_str("save_dir = \"/tmp/snips\"").unwrap();
        assert_eq!(cfg.save_dir, "/tmp/snips");
        assert_eq!(cfg.ocr_languages, "deu+eng");
        assert_eq!(cfg.ocr_psm, 3);
        assert_eq!(cfg.ocr_scale, 1.5);
    }

    #[test]
    fn runde_reise_durch_toml() {
        let cfg = Config {
            save_dir: "~/Bilder/Test".into(),
            ocr_languages: "deu+eng+osd".into(),
            ocr_psm: 6,
            ocr_scale: 2.0,
        };
        let text = toml::to_string(&cfg).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back, cfg);
    }

    #[test]
    fn tilde_und_absolute_pfade() {
        let home = home_dir();
        assert_eq!(
            expand_tilde("~/Bilder/Schnipsel"),
            home.join("Bilder/Schnipsel")
        );
        assert_eq!(expand_tilde("~"), home);
        assert_eq!(expand_tilde("/tmp/x"), PathBuf::from("/tmp/x"));
    }
}
