//! Startfenster: Aufnahme starten, Verlauf ansehen, Einstellungen ändern.

use std::path::PathBuf;
use std::process::Command;

use egui::{Color32, CornerRadius, RichText, Stroke, Ui, ViewportBuilder};

use crate::config::Config;
use crate::gallery::Gallery;
use crate::runner::Screen;

const ACCENT: Color32 = Color32::from_rgb(0x4c, 0x8d, 0xff);
const PANEL: Color32 = Color32::from_rgb(0x1b, 0x1e, 0x24);
const CARD: Color32 = Color32::from_rgb(0x25, 0x29, 0x31);
const CARD_HOVER: Color32 = Color32::from_rgb(0x2e, 0x33, 0x3d);

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Capture,
    History,
    Settings,
}

pub struct Launcher {
    tab: Tab,
    gallery: Gallery,
    config: Config,
    saved: Config,
    delay: u32,
    ocr_file: String,
    ocr_result: Option<String>,
    status: String,
    styled: bool,
    exit: bool,
}

impl Launcher {
    pub fn new(config: Config) -> Self {
        Self {
            tab: Tab::Capture,
            gallery: Gallery::default(),
            saved: config.clone(),
            config,
            delay: 0,
            ocr_file: String::new(),
            ocr_result: None,
            status: String::new(),
            styled: false,
            exit: false,
        }
    }

    /// Startet die Aufnahme als eigener Prozess und schließt das Startfenster.
    /// Mindestens 1 s Verzögerung, damit dieses Fenster nicht im Bild landet.
    fn capture(&mut self, full: bool) {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("lichtschnitt"));
        let mut cmd = Command::new(exe);
        cmd.arg(if full { "--full" } else { "--region" });
        cmd.arg("--delay").arg(self.delay.max(1).to_string());
        match cmd.spawn() {
            Ok(_) => self.exit = true,
            Err(err) => self.status = format!("Start fehlgeschlagen: {err}"),
        }
    }

    fn apply_style(ctx: &egui::Context) {
        let mut style = (*ctx.global_style()).clone();
        let v = &mut style.visuals;
        v.panel_fill = PANEL;
        v.window_fill = PANEL;
        v.extreme_bg_color = Color32::from_rgb(0x14, 0x16, 0x1a);
        v.selection.bg_fill = ACCENT;
        v.hyperlink_color = ACCENT;
        let round = CornerRadius::same(8);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = round;
        }
        v.widgets.inactive.bg_fill = CARD;
        v.widgets.inactive.weak_bg_fill = CARD;
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.hovered.bg_fill = CARD_HOVER;
        v.widgets.hovered.weak_bg_fill = CARD_HOVER;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
        v.widgets.active.bg_fill = ACCENT;
        v.widgets.active.weak_bg_fill = ACCENT;
        style.spacing.item_spacing = egui::vec2(10.0, 10.0);
        style.spacing.button_padding = egui::vec2(14.0, 7.0);
        style.spacing.interact_size.y = 30.0;
        ctx.set_global_style(style);
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Lichtschnitt").size(24.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (tab, label) in [
                    (Tab::Settings, "Einstellungen"),
                    (Tab::History, "Verlauf"),
                    (Tab::Capture, "Aufnahme"),
                ] {
                    let on = self.tab == tab;
                    let text = if on {
                        RichText::new(label).strong().color(Color32::WHITE)
                    } else {
                        RichText::new(label)
                    };
                    let fill = if on { ACCENT } else { Color32::TRANSPARENT };
                    if ui.add(egui::Button::new(text).fill(fill)).clicked() {
                        self.tab = tab;
                    }
                }
            });
        });
    }

    /// Große Aufnahme-Karte; liefert `true` bei Klick.
    fn card(ui: &mut Ui, size: egui::Vec2, icon: &str, title: &str, hint: &str) -> bool {
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        let fill = if resp.hovered() { CARD_HOVER } else { CARD };
        let stroke = if resp.hovered() {
            Stroke::new(1.5_f32, ACCENT)
        } else {
            Stroke::NONE
        };
        ui.painter()
            .rect(rect, CornerRadius::same(12), fill, stroke, egui::StrokeKind::Inside);
        let mut inner = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink(16.0))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        inner.label(RichText::new(icon).size(34.0).color(ACCENT));
        inner.label(RichText::new(title).size(17.0).strong());
        inner.label(RichText::new(hint).weak());
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    fn capture_tab(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        let w = (ui.available_width() - 10.0) / 2.0;
        let size = egui::vec2(w, 140.0);
        ui.horizontal(|ui| {
            if Self::card(ui, size, "✂", "Bereich", "Ausschnitt aufziehen") {
                self.capture(false);
            }
            if Self::card(ui, size, "🖵", "Ganzer Bildschirm", "Alles aufnehmen") {
                self.capture(true);
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Verzögerung");
            for s in [0u32, 3, 5, 10] {
                let label = if s == 0 { "Keine".to_string() } else { format!("{s} s") };
                ui.selectable_value(&mut self.delay, s, label);
            }
        });
        ui.add_space(8.0);
        ui.label(RichText::new("Tipp: Mit Super+Umschalt+S startest du direkt die Bereichsauswahl.").weak());
    }

    fn settings_tab(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(4.0);
            ui.label(RichText::new("Speichern").strong());
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.config.save_dir)
                        .desired_width(ui.available_width() - 130.0),
                );
                if ui.button("Ordner öffnen").clicked() {
                    let dir = self.config.save_dir_path();
                    let _ = std::fs::create_dir_all(&dir);
                    if let Err(err) = Command::new("xdg-open").arg(&dir).spawn() {
                        self.status = format!("xdg-open fehlgeschlagen: {err}");
                    }
                }
            });

            ui.add_space(6.0);
            ui.label(RichText::new("Texterkennung").strong());
            egui::Grid::new("ocr").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
                ui.label("Sprachen");
                ui.text_edit_singleline(&mut self.config.ocr_languages);
                ui.end_row();
                ui.label("Seitenmodus");
                egui::ComboBox::from_id_salt("psm")
                    .selected_text(match self.config.ocr_psm {
                        3 => "3 – automatisch",
                        6 => "6 – ein Textblock",
                        11 => "11 – verstreut",
                        _ => "benutzerdefiniert",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.config.ocr_psm, 3, "3 – automatisch");
                        ui.selectable_value(&mut self.config.ocr_psm, 6, "6 – ein Textblock");
                        ui.selectable_value(&mut self.config.ocr_psm, 11, "11 – verstreut");
                    });
                ui.end_row();
                ui.label("Vergrößerung");
                ui.add(egui::Slider::new(&mut self.config.ocr_scale, 1.0..=3.0).step_by(0.1));
                ui.end_row();
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let dirty = self.config != self.saved;
                if ui
                    .add_enabled(dirty, egui::Button::new(RichText::new("Speichern").strong()).fill(if dirty { ACCENT } else { CARD }))
                    .clicked()
                {
                    match self.config.save() {
                        Ok(()) => {
                            self.saved = self.config.clone();
                            self.status = "Einstellungen gespeichert".into();
                        }
                        Err(err) => self.status = format!("Speichern fehlgeschlagen: {err}"),
                    }
                }
                if ui.add_enabled(dirty, egui::Button::new("Zurücksetzen")).clicked() {
                    self.config = self.saved.clone();
                }
            });

            ui.add_space(10.0);
            ui.separator();
            ui.label(RichText::new("Text aus Bilddatei erkennen").strong());
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.ocr_file)
                        .hint_text("/Pfad/zum/bild.png")
                        .desired_width(ui.available_width() - 110.0),
                );
                if ui.button("Erkennen").clicked() {
                    let path = crate::config::expand_tilde(self.ocr_file.trim());
                    self.ocr_result = Some(if path.is_file() {
                        match crate::ocr::ocr_path(&path, &self.config) {
                            Ok(text) => text,
                            Err(err) => format!("Fehler: {err}"),
                        }
                    } else {
                        "Datei nicht gefunden".into()
                    });
                }
            });
            if let Some(text) = &mut self.ocr_result {
                ui.add(
                    egui::TextEdit::multiline(text)
                        .desired_rows(5)
                        .desired_width(f32::INFINITY),
                );
                if ui.button("Text kopieren").clicked() {
                    let clean = crate::ocr::clean_ocr_text(text);
                    match crate::clipboard::copy_text(&clean) {
                        Ok(()) => self.status = "Text in die Zwischenablage kopiert".into(),
                        Err(err) => self.status = format!("Kopieren fehlgeschlagen: {err}"),
                    }
                }
            }
        });
    }
}

impl Screen for Launcher {
    fn viewport(&self) -> ViewportBuilder {
        ViewportBuilder::default()
            .with_title("Lichtschnitt")
            .with_app_id("lichtschnitt")
            .with_inner_size([620.0, 560.0])
            .with_min_inner_size([480.0, 420.0])
    }

    fn forced_size(&self) -> Option<(u32, u32)> {
        None
    }

    fn should_exit(&self) -> bool {
        self.exit
    }

    fn ui(&mut self, root: &mut Ui) {
        if !self.styled {
            Self::apply_style(root.ctx());
            self.styled = true;
        }
        egui::Panel::bottom("status").show_inside(root, |ui| {
            ui.add_space(2.0);
            ui.label(RichText::new(if self.status.is_empty() { " " } else { &self.status }).weak());
        });
        egui::CentralPanel::default().show_inside(root, |ui| {
            ui.add_space(6.0);
            self.header(ui);
            ui.add_space(2.0);
            match self.tab {
                Tab::Capture => self.capture_tab(ui),
                Tab::History => {
                    let dir = self.config.save_dir_path();
                    self.gallery.ui(ui, &dir, &mut self.status);
                }
                Tab::Settings => self.settings_tab(ui),
            }
        });
    }
}
