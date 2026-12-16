<p align="center"><img src="assets/icon.png" width="96" alt="Lichtschnitt"></p>

<h1 align="center">Lichtschnitt</h1>

Snipping-Tool für Linux (X11): Bildschirmbereich ausschneiden, direkt im Overlay skizzieren und optional Text daraus erkennen. Geschrieben in Rust mit egui und Software-Renderer – schlank, ohne GPU-Zwang, ohne Hintergrunddienst.

## Funktionen

- **Auswahl**: Bildschirm wird eingefroren, der Bereich per Maus aufgezogen. Außenbereich abgedunkelt, Fadenkreuz, Live-Größenanzeige und Pixel-Lupe mit Koordinaten.
- **Skizzieren**: Rechteck, Ellipse, Pfeil, Freihandstift, Textmarker, Text und Mosaik (Bereich verpixeln). Sechs Farben, Strichstärke 1–12, Undo/Redo.
- **Kopieren**: `Enter` oder `Strg+C`. Ein kleiner Helferprozess hält das Bild in der X11-Zwischenablage, bis ein anderes Programm sie übernimmt.
- **Speichern**: `Strg+S` als PNG nach `~/Bilder/Schnipsel/Lichtschnitt_JJJJ-MM-TT_HH-MM-SS.png`.
- **OCR**: `O` oder Knopf „OCR“ erkennt Text im Ausschnitt über Tesseract (Deutsch + Englisch voreingestellt). Der Ausschnitt wird vorher um das 1,5-Fache vergrößert (`ocr_scale`), weil Tesseract kleine Bildschirmschrift auf skalierten Bildern deutlich zuverlässiger liest. Das Ergebnis erscheint in einem Panel, ist editierbar und lässt sich kopieren oder als `.txt` speichern. Die Erkennung läuft auf dem unannotierten Ausschnitt, damit Striche nicht stören.

## Bedienung

| Taste / Maus | Funktion |
|---|---|
| Ziehen | Bereich auswählen bzw. Form zeichnen |
| `Enter` | Auswahl bestätigen (beim Aufziehen) / Bild kopieren (im Editor) |
| `Strg+C` | Bild kopieren und schließen |
| `Strg+S` | Als PNG speichern und schließen |
| `O` | Texterkennung starten |
| `Strg+Z` / `Strg+Umschalt+Z` | zurücknehmen / wiederholen |
| `Rücktaste` | Auswahl verwerfen und neu aufziehen |
| `Esc` | abbrechen bzw. schließen |
| Klick mit Text-Werkzeug | Texteingabe öffnen (Größe einstellbar) |

Die Werkzeugleiste erscheint nach dem Aufziehen direkt unter (oder über) der Auswahl. Farbfelder, Stärke-Regler und die Knöpfe **Kopieren**, **Speichern**, **OCR** und **Neu** liegen in zwei Reihen.

## Kommandozeile

```bash
lichtschnitt               # Startfenster (Aufnahme, Einstellungen, Verlauf)
lichtschnitt --region      # direkt Bereich auswählen
lichtschnitt --full        # ganzen Bildschirm bearbeiten
lichtschnitt --delay 3     # 3 Sekunden warten (z. B. für Menüs)
lichtschnitt --ocr bild.png   # nur Texterkennung, Text nach stdout
lichtschnitt --version
lichtschnitt --help
```

## Voraussetzungen

- X11-Sitzung (Wayland wird noch nicht unterstützt)
- **OCR:** `tesseract` sowie Sprachpakete, z. B. `tesseract-data-deu` und `tesseract-data-eng`
- **Text-Annotationen:** eine Systemschrift wie `ttf-dejavu` oder `noto-fonts` (DejaVu Sans, Noto Sans, Liberation Sans werden gesucht)

Unter CachyOS/Arch:

```bash
sudo pacman -S tesseract tesseract-data-deu tesseract-data-eng ttf-dejavu
```

Fehlt Tesseract, meldet Lichtschnitt das im Editor; alles andere funktioniert weiter.

## Konfiguration

`~/.config/lichtschnitt/config.toml` (wird bei Bedarf mit Standardwerten angenommen):

```toml
save_dir = "~/Bilder/Schnipsel"
ocr_languages = "deu+eng"
ocr_psm = 3
ocr_scale = 1.5
```

`ocr_psm` ist der Tesseract-Seitenmodus: `3` automatisch, `6` ein Textblock, `11` verstreuter Text (oft besser bei Bildschirmfotos mit verstreuten Beschriftungen). `ocr_scale` vergrößert den Ausschnitt vor der Erkennung (1.0 = aus, sinnvoll 1.0–3.0); 1.5 ist ein guter Kompromiss für normale Bildschirmschrift, für große Schrift reicht 1.0.

## Starten und bauen

```bash
git clone https://github.com/domi7602/lichtschnitt.git
cd lichtschnitt
./run.sh
```

`run.sh` baut beim ersten Start automatisch die Release-Binary und startet sie danach direkt. Alternativ:

```bash
cargo build --release
./target/release/lichtschnitt
```

Für das System gibt es eine `PKGBUILD` (`lichtschnitt-git`), die Binary, `.desktop`-Datei und Icon installiert.

### Tastenkürzel in Cinnamon

1. Systemeinstellungen → Tastatur → Tastenkürzel → **Benutzerdefinierte Tastenkürzel**
2. Neu anlegen: Name „Lichtschnitt“, Befehl `lichtschnitt --region` (oder absoluter Pfad zur Binary), Tastenkombination z. B. `Super+Shift+S` oder `Druck`.
3. Falls Cinnamons eigenes Screenshot-Kürzel auf `Druck` liegt, dieses vorher entfernen.

> **Achtung bei `Super+Shift+S`:** Das Sound-Applet (Medienspieler in der Leiste) belegt diese Kombination standardmäßig für sein Menü – dann startet statt Lichtschnitt der Medienspieler. Das Kürzel dort leeren: Rechtsklick auf das Lautsprecher-Symbol → Einstellungen → bei „Menü anzeigen“ („Show menu“) die Belegung löschen (gespeichert als leerer Wert in `~/.config/cinnamon/spices/sound@cinnamon.org/11.json`). Die Änderung bleibt nach einem Neustart erhalten.

## Technik

- **Oberfläche:** egui 0.34 mit `egui_software_backend` auf `softbuffer` – derselbe GPU-unabhängige Stack wie beim System-Dashboard.
- **Screenshot:** X11 `GetImage` auf das Root-Fenster über `x11rb`, Umwandlung in RGBA8.
- **Rendering:** Vorschau zeichnet egui, Export rastert dieselbe Shape-Liste mit `tiny-skia` (Formen) und `ab_glyph` (Text). Einheiten sind Bildpixel; die Auswahl wird auf ganze Pixel beschnitten.
- **Zwischenablage:** eigener X11-Selection-Besitzer als Helferprozess (`--clipboard-host`), inklusive INCR-Übertragung für große PNGs. Läuft, bis ein anderes Programm kopiert.
- **OCR:** Tesseract-CLI im Hintergrund-Thread; Eingabe ist ein temporäres PNG des unannotierten Ausschnitts.

## Tests

```bash
cargo test
```

Abgedeckt sind Geometrie, Dateinamen/Kollisionen, Konfigurations-Rundreise sowie die Rasterung aller Werkzeuge (Rechteck, Pfeil, Stift, Marker, Mosaik, Text) inklusive Ausschnittsverschiebung.

## Bekannte Grenzen

- Nur X11; Wayland braucht Portale und eine eigene Capture-/Clipboard-Schicht.
- Ein Bildschirm (die Auswahl öffnet auf dem aktuellen Monitor).
- Die Auswahl lässt sich nach dem Aufziehen nicht mehr an den Kanten ziehen – `Neu`/`Rücktaste` verwirft sie und startet neu.
- Text wird einzeilig eingegeben; das Mosaik arbeitet mit festen 12-Pixel-Blöcken.
- OCR auf dem unannotierten Bild; Markierungen über Text werden nicht mitgelesen.

## Lizenz

MIT – siehe [LICENSE](LICENSE).
