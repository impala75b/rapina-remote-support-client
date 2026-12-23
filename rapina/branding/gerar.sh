#!/usr/bin/env bash
# Gera todos os ícones do aplicativo a partir dos arquivos desta pasta:
#   icone.ico                       ícone do executável e da janela
#   icone.png                       a mesma arte em alta resolução
#   icone.svg, logo-*.svg           contorno vetorial da arte, sozinho e com o nome
# Requer: rsvg-convert (librsvg2-bin), ImageMagick e a fonte Roboto. Uso: rapina/branding/gerar.sh
set -euo pipefail
cd "$(dirname "$0")/../.."
src=rapina/branding
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
png() { convert "$src/icone.png" -filter Lanczos -resize "$1x$1" -strip "PNG32:$2"; }
# Tamanhos usados pelo Windows com a tela em 125%, 150% e 200% e que não estão no icone.ico.
for s in 20 24 40 96; do png "$s" "$tmp/$s.png"; done
# Os demais saem do icone.ico, sem alterar os pixels.
convert "$src/icone.ico" "$tmp/ico-%d.png"
for f in "$tmp"/ico-*.png; do mv "$f" "$tmp/$(identify -format %w "$f").png"; done
files=(); for s in 16 20 24 32 40 48 64 96 128 256; do files+=("$tmp/$s.png"); done
convert "${files[@]}" "$tmp/icon.ico"
cp "$tmp/icon.ico" res/icon.ico
cp "$tmp/icon.ico" flutter/windows/runner/resources/app_icon.ico
cp "$tmp/icon.ico" flutter/assets/icon.ico
convert "$tmp/32.png" res/tray-icon.ico
cp "$tmp/32.png" res/32x32.png; cp "$tmp/64.png" res/64x64.png
cp "$tmp/128.png" res/128x128.png; cp "$tmp/256.png" "res/128x128@2x.png"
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
