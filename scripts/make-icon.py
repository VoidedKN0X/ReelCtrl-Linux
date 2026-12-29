# The app icon in the Ctrl style: ReelCtrl's glyph (a fuchsia film reel with a strip of film running
# off it, and a play triangle in the middle) on the dark Ctrl tile (#3A3C42 to #232428), rounded.
#   python3 -I scripts/make-icon.py data/icons/com.vknxworks.ReelCtrl.png
import math, sys
from PIL import Image, ImageDraw
out = sys.argv[1]
S = 4 * 256
top, bot = (0x3A, 0x3C, 0x42), (0x23, 0x24, 0x28)
dark = (0x23, 0x24, 0x28, 255)
tile = Image.new('RGBA', (S, S))
d = ImageDraw.Draw(tile)
for y in range(S):
    f = y / (S - 1)
    d.line([(0, y), (S, y)], fill=tuple(round(top[i] + (bot[i] - top[i]) * f) for i in range(3)) + (255,))
light, deep = (0xF5, 0xD0, 0xFE), (0xE8, 0x79, 0xF9)
def grad(w, h, a, b):
    g = Image.new('RGBA', (w, h))
    gd = ImageDraw.Draw(g)
    for y in range(h):
        f = y / max(1, h - 1)
        gd.line([(0, y), (w, y)], fill=tuple(round(a[i] + (b[i] - a[i]) * f) for i in range(3)) + (255,))
    return g
glyph = Image.new('RGBA', (S, S), (0, 0, 0, 0))
cx, cy, r = int(S * 0.44), int(S * 0.44), int(S * 0.27)
# The strip of film: from the reel's bottom to the right edge of the glyph area.
strip_h = int(S * 0.075)
sy = cy + r - strip_h
strip = grad(int(S * 0.36), strip_h, deep, deep)
sm = Image.new('L', strip.size, 0)
ImageDraw.Draw(sm).rounded_rectangle([0, 0, strip.size[0] - 1, strip_h - 1], radius=strip_h // 2, fill=255)
# The reel.
reel = grad(2 * r, 2 * r, light, deep)
m = Image.new('L', (2 * r, 2 * r), 0)
md = ImageDraw.Draw(m)
md.ellipse([0, 0, 2 * r - 1, 2 * r - 1], fill=255)
# Five holes around the middle.
hr, hd = int(r * 0.2), int(r * 0.58)
for k in range(5):
    a = -math.pi / 2 + k * 2 * math.pi / 5 + math.pi / 5
    x, y = r + hd * math.cos(a), r + hd * math.sin(a)
    md.ellipse([x - hr, y - hr, x + hr, y + hr], fill=0)
# The strip lies behind the reel: only what is outside the reel's disc shows, and nothing in its holes.
behind = Image.new('L', (S, S), 0)
behind.paste(sm, (cx, sy))
ImageDraw.Draw(behind).rectangle([cx, sy, cx + strip_h, sy + strip_h - 1], fill=255)   # its left end is hidden: straight, or it leaves a dent in the reel's edge
ImageDraw.Draw(behind).ellipse([cx - r + 4, cy - r + 4, cx + r - 5, cy + r - 5], fill=0)
glyph.paste(Image.new('RGBA', (S, S), deep + (255,)), (0, 0), behind)
glyph.alpha_composite(Image.composite(reel, Image.new('RGBA', reel.size, (0, 0, 0, 0)), m), (cx - r, cy - r))
# The play triangle in the middle, in the dark tone.
g = ImageDraw.Draw(glyph)
t = r * 0.26
g.polygon([(cx - t * 0.7, cy - t), (cx - t * 0.7, cy + t), (cx + t, cy)], fill=dark)
tile.alpha_composite(glyph)
mask = Image.new('L', (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle([0, 0, S - 1, S - 1], radius=58 * 4, fill=255)
tile.putalpha(mask)
tile.resize((256, 256), Image.LANCZOS).save(out)
