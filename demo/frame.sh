#!/bin/bash
# frame.sh <picture> <out.webp> [button.png]: a window with round corners, a soft
# shadow and, if given, Mojo's button half outside, the way it looks on a Mac.
set -euo pipefail
t=$(mktemp -d)
magick "$1" \
  -fill '#ff5f57' -draw 'circle 42,42 54,42' -fill '#febc2e' -draw 'circle 82,42 94,42' -fill '#28c840' -draw 'circle 122,42 134,42' \
  \( -size 2480x1600 xc:black -fill white -draw 'roundrectangle 0,0 2479,1599 44,44' \) -alpha off -compose CopyOpacity -composite "$t/w.png"
magick -size 2640x1840 xc:none \( "$t/w.png" -background black -shadow 45x36+0+0 \) -gravity north -geometry +0+34 -compose over -composite "$t/w.png" -geometry +0+60 -composite "$t/f.png"
if [ -n "${3:-}" ]; then
  # The middle of the page beside the sidebar.
  magick "$t/f.png" "$3" -gravity northwest -geometry "+${4:-1376}+1442" -composite "$t/f.png"
fi
magick "$t/f.png" -resize 1600x -strip "$t/s.png"
cwebp -quiet -q 88 -alpha_q 95 "$t/s.png" -o "$2"
rm -r "$t"
