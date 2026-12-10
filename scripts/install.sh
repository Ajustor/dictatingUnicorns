#!/bin/sh
# Install dictatingUnicorns on Linux (x86_64) or macOS (Apple Silicon):
#
#   curl -fsSL https://ajustor.github.io/dictatingUnicorns/install.sh | sh
#
# Installs into ~/.local/bin (override with DICTATINGUNICORNS_INSTALL_DIR) and,
# on Linux, adds dictatingUnicorns to the applications menu. The download is
# checked against the SHA-256 published with the release. Run it again to
# update.
set -eu

BASE="https://ajustor.github.io/dictatingUnicorns"
DIR="${DICTATINGUNICORNS_INSTALL_DIR:-$HOME/.local/bin}"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) ASSET="dictatingUnicorns-linux-x64" ;;
  Darwin-arm64) ASSET="dictatingUnicorns-macos-arm64" ;;
  *) echo "Plateforme non prise en charge : $(uname -s) $(uname -m)" >&2; exit 1 ;;
esac

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

curl -fsSL "$BASE/SHA256SUMS" -o "$tmp/SHA256SUMS"
line=$(grep "/$ASSET\$" "$tmp/SHA256SUMS" || true)
if [ -z "$line" ]; then
  echo "Aucun binaire $ASSET dans la dernière version." >&2
  exit 1
fi
expected=${line%% *}
path=${line##* }

echo "Téléchargement de $path…"
curl -fL --progress-bar "$BASE/$path" -o "$tmp/$ASSET"

if command -v sha256sum >/dev/null 2>&1; then
  actual=$(sha256sum "$tmp/$ASSET" | cut -d' ' -f1)
else
  actual=$(shasum -a 256 "$tmp/$ASSET" | cut -d' ' -f1)
fi
if [ "$actual" != "$expected" ]; then
  echo "Empreinte SHA-256 incorrecte (attendu $expected, obtenu $actual)." >&2
  exit 1
fi

mkdir -p "$DIR"
install -m 755 "$tmp/$ASSET" "$DIR/dictatingUnicorns"
echo "dictatingUnicorns installé dans $DIR/dictatingUnicorns"

# Linux: an entry in the applications menu, with the icon.
if [ "$(uname -s)" = Linux ]; then
  share="${XDG_DATA_HOME:-$HOME/.local/share}"
  mkdir -p "$share/applications" "$share/icons/hicolor/256x256/apps"
  curl -fsSL "$BASE/icon.png" -o "$share/icons/hicolor/256x256/apps/dictatingUnicorns.png" || true
  cat > "$share/applications/dictatingUnicorns.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=dictatingUnicorns
Comment=Dictée vocale hors ligne
Exec=$DIR/dictatingUnicorns
Icon=dictatingUnicorns
Categories=Utility;Accessibility;
EOF
  echo "Ajouté au menu des applications."
fi

echo "Au premier lancement, il télécharge le modèle de transcription (environ 490 Mo), une seule fois."
case ":$PATH:" in
  *":$DIR:"*) echo "Lancez : dictatingUnicorns" ;;
  *) echo "Lancez : $DIR/dictatingUnicorns" ;;
esac
