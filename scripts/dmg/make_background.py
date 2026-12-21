#!/usr/bin/env python3
"""Draw the Mac installer window's background: scripts/dmg/background.png and @2x.

Only needed when the picture changes; the release uses the committed PNGs.
Needs `pip install pillow`. The layout must match WINDOW and ICONS in make_dmg.py.

    python3 scripts/dmg/make_background.py
"""
from pathlib import Path
import sys

from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE.parent))
from make_dmg import ICONS, WINDOW  # noqa: E402

# The app's colors (src/ui/theme.rs): accent blue and gold, on a soft light page.
TOP = (250, 251, 253)
BOTTOM = (230, 237, 247)
INK = (26, 26, 26)
BLUE = (15, 111, 209)
GOLD = (255, 176, 32)
TEXT = 'Drag PhotoSort to Applications'
# Drawn this many times larger, then scaled down, for smooth edges.
SMOOTH = 4


def draw(scale):
    width, height = WINDOW
    size = (width*scale*SMOOTH, height*scale*SMOOTH)
    k = scale*SMOOTH
    image = Image.new('RGB', size)
    pixels = ImageDraw.Draw(image)
    for y in range(size[1]):
        t = y/(size[1]-1)
        pixels.line([(0, y), (size[0], y)], fill=tuple(round(a+(b-a)*t) for a, b in zip(TOP, BOTTOM)))
    # A thin blue band along the top edge.
    pixels.rectangle([0, 0, size[0], 4*k], fill=BLUE)
    font = ImageFont.truetype(str(ROOT/'resources/fonts/Inter-SemiBold.ttf'), 22*k)
    box = pixels.textbbox((0, 0), TEXT, font=font)
    pixels.text(((size[0]-(box[2]-box[0]))/2-box[0], 62*k-box[1]), TEXT, font=font, fill=INK)
    # A gold arrow between the two icons, at icon height.
    (left, y), (right, _) = ICONS['PhotoSort.app'], ICONS['Applications']
    start, end, y = (left+88)*k, (right-88)*k, y*k
    thick, head = 10*k, 26*k
    pixels.line([(start, y), (end-head, y)], fill=GOLD, width=thick)
    pixels.ellipse([start-thick/2, y-thick/2, start+thick/2, y+thick/2], fill=GOLD)
    pixels.polygon([(end, y), (end-head*1.3, y-head), (end-head*1.3, y+head)], fill=GOLD)
    return image.resize((width*scale, height*scale), Image.LANCZOS)


def main():
    for scale, name in ((1, 'background.png'), (2, 'background@2x.png')):
        image = draw(scale)
        image.save(HERE/name, dpi=(72*scale, 72*scale), optimize=True)
        print(HERE/name)


if __name__ == '__main__':
    main()
