"""Draws the app icon (original artwork): gradient squircle, white note, small snowflake."""
from PIL import Image, ImageDraw, ImageFilter
import math, sys

S = 4096  # draw big, downsample for anti-aliasing
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))

# Squircle mask (superellipse n=5) with margin like desktop icon grids.
m = int(S * 0.09)
mask = Image.new("L", (S, S), 0)
pts = []
cx = cy = S / 2
r = S / 2 - m
for i in range(720):
    t = 2 * math.pi * i / 720
    c, s = math.cos(t), math.sin(t)
    x = cx + r * math.copysign(abs(c) ** (2 / 5), c)
    y = cy + r * math.copysign(abs(s) ** (2 / 5), s)
    pts.append((x, y))
ImageDraw.Draw(mask).polygon(pts, fill=255)

# Diagonal gradient: warm coral top-left -> deep pink-red bottom-right.
top = (255, 138, 101)
mid = (244, 54, 98)
bot = (150, 44, 160)
grad = Image.new("RGB", (S, S))
gp = grad.load()
small = Image.new("RGB", (256, 256))
sp = small.load()
for y in range(256):
    for x in range(256):
        t = (x * 0.45 + y * 0.55) / 255
        if t < 0.5:
            a, b, k = top, mid, t / 0.5
        else:
            a, b, k = mid, bot, (t - 0.5) / 0.5
        sp[x, y] = tuple(int(a[j] + (b[j] - a[j]) * k) for j in range(3))
grad = small.resize((S, S), Image.BICUBIC)
img.paste(grad, (0, 0), mask)

# Soft top highlight.
hl = Image.new("L", (S, S), 0)
ImageDraw.Draw(hl).ellipse([S * 0.05, -S * 0.55, S * 0.95, S * 0.42], fill=46)
hl = hl.filter(ImageFilter.GaussianBlur(S * 0.04))
white = Image.new("RGBA", (S, S), (255, 255, 255, 255))
img = Image.composite(white, img, Image.composite(hl, Image.new("L", (S, S), 0), mask)) if False else img
over = Image.new("RGBA", (S, S), (255, 255, 255, 0))
over.putalpha(Image.composite(hl, Image.new("L", (S, S), 0), mask))
img = Image.alpha_composite(img, over)

d = ImageDraw.Draw(img)
W = (255, 255, 255, 255)
u = S / 1000
# Big six-armed snowflake; the lower-right arm ends in a note head with a flag,
# so it reads as "snow" (洛雪) first and music second.
cx, cy, R = 500 * u, 485 * u, 285 * u
lw = int(46 * u)
note_arm = -1  # no arm replaced; the note sits in the hub
for k in range(6):
    a = math.pi / 2 + math.pi / 3 * k
    ex, ey = cx + R * math.cos(a), cy - R * math.sin(a)
    if k == note_arm:
        # Shorter arm, ends in an oval note head.
        hx, hy = cx + R * 0.88 * math.cos(a), cy - R * 0.88 * math.sin(a)
        d.line([(cx, cy), (hx, hy)], fill=W, width=lw)
        layer = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        ImageDraw.Draw(layer).ellipse([hx - 92 * u, hy - 66 * u, hx + 92 * u, hy + 66 * u], fill=W)
        img = Image.alpha_composite(img, layer.rotate(28, center=(hx, hy), resample=Image.BICUBIC))
        d = ImageDraw.Draw(img)
        continue
    d.line([(cx, cy), (ex, ey)], fill=W, width=lw)
    d.ellipse([ex - lw / 2, ey - lw / 2, ex + lw / 2, ey + lw / 2], fill=W)
    for off, blen in ((0.5, 0.36), (0.78, 0.22)):
        bx, by = cx + R * off * math.cos(a), cy - R * off * math.sin(a)
        for side in (-1, 1):
            b = a + side * math.pi / 3.2
            tx, ty = bx + R * blen * math.cos(b), by - R * blen * math.sin(b)
            d.line([(bx, by), (tx, ty)], fill=W, width=int(lw * 0.8))
            d.ellipse([tx - lw * 0.4, ty - lw * 0.4, tx + lw * 0.4, ty + lw * 0.4], fill=W)
d.ellipse([cx - 118 * u, cy - 118 * u, cx + 118 * u, cy + 118 * u], fill=W)
# Note cut into the hub, in the background colour.
C = (232, 52, 104, 255)
layer = Image.new("RGBA", (S, S), (0, 0, 0, 0))
ImageDraw.Draw(layer).ellipse([cx - 52 * u, cy + 18 * u, cx + 8 * u, cy + 62 * u], fill=C)
img = Image.alpha_composite(img, layer.rotate(24, center=(cx - 22 * u, cy + 40 * u), resample=Image.BICUBIC))
d = ImageDraw.Draw(img)
d.rectangle([cx - 8 * u, cy - 72 * u, cx + 10 * u, cy + 40 * u], fill=C)
d.polygon([(cx + 10 * u, cy - 72 * u), (cx + 62 * u, cy - 38 * u), (cx + 54 * u, cy - 20 * u), (cx + 10 * u, cy - 44 * u)], fill=C)

out = img.resize((1024, 1024), Image.LANCZOS)
out.save(sys.argv[1])
