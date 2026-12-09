# Maintainer: Dudu <dudu-martins>
pkgname=bodega
pkgver=0.1.0
pkgrel=1
pkgdesc="Loja de apps para Arch Linux — oficial + AUR (desligado por padrão) + Flatpak opcional"
arch=('x86_64')
url="https://github.com/dudu-martins/bodega"
license=('MIT')
depends=('paru' 'base-devel' 'git' 'qt6-declarative' 'quickshell')
makedepends=('cargo' 'rust')
optdepends=('flatpak: suporte a Flatpak')
source=("$pkgname-$pkgver.tar.gz::$url/archive/v$pkgver.tar.gz")
sha256sums=('SKIP')

# O paru/base-devel/git já vêm instalados, mas dormentes:
# o bodegad só deixa usar o AUR quando aur_enabled=true.
# É isso que faz o "ligar com 1 clique" não precisar baixar nada.

build() {
  cd "$pkgname-$pkgver"
  cargo build --release --locked
}

package() {
  cd "$pkgname-$pkgver"
  install -Dm755 "target/release/bodegad" "$pkgdir/usr/bin/bodegad"
  install -Dm644 ui/qml/Main.qml "$pkgdir/usr/share/bodega/qml/Main.qml"
  install -Dm644 inir/bodega-tile.qml "$pkgdir/usr/share/inir/modules/bodega/bodega-tile.qml"
  install -Dm644 bodegad.service "$pkgdir/usr/lib/systemd/user/bodegad.service"
  install -Dm644 README.md "$pkgdir/usr/share/doc/bodega/README.md"
}
