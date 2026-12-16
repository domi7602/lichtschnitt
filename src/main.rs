mod app;
mod capture;
mod clipboard;
mod config;
mod export;
mod gallery;
mod geometry;
mod launcher;
mod ocr;
mod render;
mod runner;
mod shapes;

use std::error::Error;
use std::path::{Path, PathBuf};
use std::time::Duration;

use config::Config;

const USAGE: &str = "\
Lichtschnitt – Bildschirmbereich ausschneiden, skizzieren, Texte erkennen

Verwendung:
  lichtschnitt               Startfenster öffnen
  lichtschnitt --region      Bereich auswählen und bearbeiten
  lichtschnitt --full        ganzen Bildschirm bearbeiten
  lichtschnitt --delay <s>   vor dem Aufnehmen <s> Sekunden warten
  lichtschnitt --ocr <bild>  Texterkennung für eine Bilddatei (Text nach stdout)
  lichtschnitt --version
  lichtschnitt --help

Kürzel im Editor:
  Enter / Strg+C   kopieren        Strg+S   als PNG speichern
  O                Texterkennung   Esc      abbrechen / schließen
  Strg+Z           zurücknehmen    Strg+Umschalt+Z  wiederholen
  Rücktaste        Auswahl verwerfen und neu aufziehen

Konfiguration: ~/.config/lichtschnitt/config.toml (save_dir, ocr_languages, ocr_psm)";

fn main() {
    if let Err(err) = run() {
        eprintln!("lichtschnitt: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut full = false;
    let mut region = false;
    let mut delay = 0u64;
    let mut ocr_path: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--version" | "-V" => {
                println!("lichtschnitt {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--clipboard-host" => {
                let Some(kind) = args.get(i + 1) else {
                    return Err("--clipboard-host braucht einen Typ (text|image)".into());
                };
                let Some(path) = args.get(i + 2) else {
                    return Err("--clipboard-host braucht einen Dateipfad".into());
                };
                return clipboard::run_host(kind, Path::new(path));
            }
            "--ocr" => {
                let Some(path) = args.get(i + 1) else {
                    return Err("--ocr braucht einen Dateipfad".into());
                };
                ocr_path = Some(PathBuf::from(path));
                i += 2;
            }
            "--region" => {
                region = true;
                i += 1;
            }
            "--full" => {
                full = true;
                i += 1;
            }
            "--delay" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--delay braucht eine Sekundenzahl".into());
                };
                delay = value
                    .parse()
                    .map_err(|_| "--delay erwartet eine ganze Zahl in Sekunden")?;
                i += 2;
            }
            other => {
                return Err(format!("Unbekannte Option: {other} (siehe --help)").into());
            }
        }
    }

    let config = Config::load();

    if !full && !region && delay == 0 && ocr_path.is_none() && args.is_empty() {
        return runner::run(Box::new(launcher::Launcher::new(config)));
    }

    if let Some(path) = ocr_path {
        if !path.is_file() {
            return Err(format!("Datei nicht gefunden: {}", path.display()).into());
        }
        let text = ocr::ocr_path(&path, &config)?;
        println!("{text}");
        return Ok(());
    }

    if delay > 0 {
        std::thread::sleep(Duration::from_secs(delay));
    }

    let screen = capture::capture_screen()
        .map_err(|err| format!("Bildschirmfoto fehlgeschlagen (läuft nur unter X11): {err}"))?;
    let app = app::App::new(screen, config, full);
    runner::run(Box::new(app))
}
