#!/usr/bin/env bash
# Gera todos os ícones do aplicativo a partir dos três SVG desta pasta.
# Requer: rsvg-convert (librsvg2-bin) e ImageMagick. Uso: rapina/branding/gerar.sh
set -euo pipefail
cd "$(dirname "$0")/../.."
src=rapina/branding
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
png() { rsvg-convert -w "$1" -h "$1" "$src/icone.svg" -o "$2"; }
files=()
for s in 16 20 24 32 40 48 64 96 128 256; do png "$s" "$tmp/$s.png"; files+=("$tmp/$s.png"); done
convert "${files[@]}" "$tmp/icon.ico"
cp "$tmp/icon.ico" res/icon.ico
cp "$tmp/icon.ico" flutter/windows/runner/resources/app_icon.ico
cp "$tmp/icon.ico" flutter/assets/icon.ico
convert "$tmp/32.png" res/tray-icon.ico
png 32 res/32x32.png; png 64 res/64x64.png; png 128 res/128x128.png; png 256 "res/128x128@2x.png"
png 1024 res/icon.png
png 256 flutter/assets/icon.png
cp "$src/icone.svg" flutter/assets/icon.svg
cp "$src/icone.svg" res/scalable.svg
rsvg-convert -w 600 "$src/logo-claro.svg" -o flutter/assets/logo_light.png
rsvg-convert -w 600 "$src/logo-escuro.svg" -o flutter/assets/logo_dark.png
# Tela mostrada enquanto o executável portátil se extrai.
# 96x32 sobre o mesmo cinza de BG_COLOR em libs/portable/src/ui.rs.
rsvg-convert -w 92 "$src/logo-escuro.svg" -o "$tmp/label.png"
convert "$tmp/label.png" -background '#24252B' -gravity center -extent 96x32 -flatten libs/portable/src/res/label.png
echo "Ícones gerados."
