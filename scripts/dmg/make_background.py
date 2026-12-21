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
from make_dmg import ICON_SIZE, ICONS, WINDOW  # noqa: E402

# The app's accent blue (src/ui/theme.rs) and a gold, on a pale blue glow. The page is
# pure white at its edges: Finder fills the rest of a larger window with white, so no edge
# shows there. Finder writes icon names in black over any picture, so keep it light.
PAGE = (255, 255, 255)
GLOW = (218, 233, 251)
BLUE = (15, 111, 209)
GOLD = (255, 176, 32)
TEXT = 'Drag PhotoSort to Applications'
# Drawn this many times larger, then scaled down, for smooth edges.
SMOOTH = 4


def draw(scale):
    width, height = WINDOW
    size = (width*scale*SMOOTH, height*scale*SMOOTH)
    k = scale*SMOOTH
    # Pillow's gradient is 0 at the center and 255 in the corners, so about 180 at the middle
    # of each edge. Fade out fully by 176, eased at both ends.
    ease = [min(v/176, 1) for v in range(256)]
    fade = Image.radial_gradient('L').point([round(255*e*e*(3-2*e)) for e in ease])
    fade = fade.resize(size, Image.BICUBIC)
    image = Image.composite(Image.new('RGB', size, PAGE), Image.new('RGB', size, GLOW), fade)
    pixels = ImageDraw.Draw(image)
    font = ImageFont.truetype(str(ROOT/'resources/fonts/Inter-SemiBold.ttf'), 22*k)
    box = pixels.textbbox((0, 0), TEXT, font=font)
    pixels.text(((size[0]-(box[2]-box[0]))/2-box[0], 62*k-box[1]), TEXT, font=font, fill=BLUE)
    # A gold arrow between the two icons, at icon height.
    (left, y), (right, _) = ICONS['PhotoSort.app'], ICONS['Applications']
    gap = ICON_SIZE/2+18
    thick, head = 9*k, 20*k
    start, end, y = (left+gap)*k+thick/2, (right-gap)*k, y*k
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
