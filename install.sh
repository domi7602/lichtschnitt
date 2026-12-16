#!/usr/bin/env bash
# Baut Lichtschnitt (Release) und installiert es für den aktuellen Benutzer.
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"

cargo build --release

install -Dm755 target/release/lichtschnitt "$HOME/.local/bin/lichtschnitt"
install -Dm644 assets/icon.png "$HOME/.local/share/icons/hicolor/256x256/apps/lichtschnitt.png"
install -Dm644 lichtschnitt.desktop "$HOME/.local/share/applications/lichtschnitt.desktop"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true

echo "Installiert: $HOME/.local/bin/lichtschnitt"
case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) echo "Hinweis: ~/.local/bin ist nicht im PATH" ;; esac
