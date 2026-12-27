#!/bin/bash
# The app icon and the logo in the window: Mojo's face on a mango tile.
# Needs ImageMagick, and Mojo rendered first: python art/render.py mojo 1024 64
set -euo pipefail
cd "$(dirname "$0")"
t=$(mktemp -d)
magick out/mojo.png -trim +repage -resize 1130x "$t/mojo.png"
magick -size 824x824 xc:black -fill white -draw "roundrectangle 0,0 823,823 186,186" "$t/mask.png"
magick -size 824x824 -define gradient:angle=155 gradient:'#ffd04f-#f04a0c' \
  "$t/mojo.png" -gravity north -geometry +0+95 -composite \
  \( -size 824x824 xc:none -fill none -stroke 'rgba(255,255,255,0.45)' -strokewidth 4 -draw "roundrectangle 2,2 821,821 185,185" -blur 0x1 \) -composite \
  "$t/mask.png" -alpha off -compose CopyOpacity -composite "$t/tile.png"
# Apple's grid: an 824 px tile inside 1024.
magick -size 1024x1024 xc:none "$t/tile.png" -gravity center -composite -strip ../Resources/icon.png
magick "$t/tile.png" -resize 144x -strip ../ui/art/logo.png
rm -r "$t"
