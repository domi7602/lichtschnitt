# Maintainer: Dominik <domi7602@users.noreply.github.com>
pkgname=lichtschnitt-git
pkgver=0.1.0
pkgrel=1
pkgdesc="Snipping-Tool für Linux: ausschneiden, skizzieren und Texte erkennen (Rust, egui, X11)"
arch=('x86_64')
url="https://github.com/domi7602/lichtschnitt"
license=('MIT')
depends=()
optdepends=(
  'tesseract: Texterkennung (OCR)'
  'tesseract-data-deu: deutsches Sprachpaket für OCR'
  'tesseract-data-eng: englisches Sprachpaket für OCR'
  'ttf-dejavu: Schrift für Text-Annotationen (oder noto-fonts)'
)
makedepends=('git' 'rust' 'pkgconf' 'libx11' 'libxcursor' 'libxrandr' 'libxi' 'libxkbcommon' 'wayland')
provides=('lichtschnitt')
conflicts=('lichtschnitt')
source=("$pkgname::git+$url.git")
sha256sums=('SKIP')

pkgver() {
  cd "$pkgname"
  printf 'r%s.%s' "$(git rev-list --count HEAD)" "$(git rev-parse --short HEAD)"
}

build() {
  cd "$pkgname"
  export CARGO_TARGET_DIR="$srcdir/target"
  cargo build --locked --release
}

package() {
  cd "$pkgname"
  install -Dm755 "$srcdir/target/release/lichtschnitt" "$pkgdir/usr/bin/lichtschnitt"
  install -Dm644 lichtschnitt.desktop "$pkgdir/usr/share/applications/lichtschnitt.desktop"
  install -Dm644 assets/icon.png "$pkgdir/usr/share/icons/hicolor/256x256/apps/lichtschnitt.png"
}
