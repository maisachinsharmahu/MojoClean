#!/bin/bash
# The README banner: the words are drawn by the app's own window, so the font
# is right; Mojo and the toys (art/render.py, 640 px) are put on top.
# banner.sh <words.png> <out.png>   where words.png is the "zbanner" picture
set -euo pipefail
t=$(mktemp -d); o=art/out
magick "$1" -crop 2480x1240+0+0 +repage "$t/b.png"
# The gap for the second "o" is marked in magenta.
read -r w h x y < <(magick "$t/b.png" -fill black +opaque '#ff00ff' -trim -format '%w %h %X %Y\n' info: | tr -d +)
magick "$t/b.png" -fill '#1b1009' -opaque '#ff00ff' "$t/b.png"
magick "$o/mojo.png" -trim +repage -resize "$((w * 112 / 100))x" "$t/m.png"
mh=$(magick identify -format %h "$t/m.png")
magick "$t/b.png" "$t/m.png" -geometry "+$((x - w * 6 / 100))+$((y + h - mh))" -composite "$t/b.png"
n=0
for toy in cleanup protect performance apps clutter dev; do
  magick "$o/t-$toy.png" -trim +repage -resize 300x300 "$t/t.png"
  read -r tw th < <(magick identify -format '%w %h\n' "$t/t.png")
  magick "$t/b.png" "$t/t.png" -geometry "+$((136 + n * 376 + 164 - tw / 2))+$((1000 - th))" -composite "$t/b.png"
  n=$((n + 1))
done
magick "$t/b.png" -strip "$2"; rm -r "$t"
