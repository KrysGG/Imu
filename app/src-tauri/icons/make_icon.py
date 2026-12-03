"""Rebuild the hooded-figure panel as a clean 1024px app icon.

Keeps the figure (largest dark shape) and its two eyes, drops the side text and paper grain,
smooths the outline at 8x and redraws the eyes as crisp rings.
Usage: python -I make_icon.py <source.png> <out.png> [<preview.png>]
"""
import sys
from collections import deque

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

SRC, OUT = sys.argv[1], sys.argv[2]
PREVIEW = sys.argv[3] if len(sys.argv) > 3 else None

SIZE = 1024
HI = 2048  # work resolution, downsampled at the end for anti-aliasing
INK = (17, 16, 20)
SCLERA = (247, 244, 236)
RINGS = [  # (radius fraction, colour) drawn outside-in
    (1.00, (232, 196, 120)),  # pale gold rim
    (0.80, (110, 58, 20)),    # brown ring
    (0.68, (226, 146, 46)),   # orange iris
    (0.30, (52, 24, 10)),     # pupil
]

rgb = np.asarray(Image.open(SRC).convert("RGB")).astype(np.float32)
H, W, _ = rgb.shape
lum = rgb @ np.array([0.299, 0.587, 0.114], dtype=np.float32)


def components(mask):
    """4-connected components: list of (index arrays ys, xs)."""
    seen = np.zeros_like(mask, dtype=bool)
    out = []
    for y0, x0 in zip(*np.nonzero(mask)):
        if seen[y0, x0]:
            continue
        seen[y0, x0] = True
        q, ys, xs = deque([(y0, x0)]), [], []
        while q:
            y, x = q.popleft()
            ys.append(y)
            xs.append(x)
            for ny, nx in ((y + 1, x), (y - 1, x), (y, x + 1), (y, x - 1)):
                if 0 <= ny < H and 0 <= nx < W and mask[ny, nx] and not seen[ny, nx]:
                    seen[ny, nx] = True
                    q.append((ny, nx))
        out.append((np.array(ys), np.array(xs)))
    return out


# The figure: the largest dark shape. Text and grain are separate, smaller shapes.
dark = lum < 100
fig = np.zeros_like(dark)
ys, xs = max(components(dark), key=lambda c: len(c[0]))
fig[ys, xs] = True

# Light areas enclosed by the figure: the eyes, which the dark ring splits into a few pieces
# each (white wedge, gold rim, orange centre), plus grain. Group pieces that sit close together.
pieces = []
for ys, xs in components(~fig):
    if ys.min() == 0 or xs.min() == 0 or ys.max() == H - 1 or xs.max() == W - 1:
        continue  # the background
    if len(ys) < 12:
        fig[ys, xs] = True  # grain
    else:
        pieces.append((ys, xs))

groups = []  # [ [piece, ...], ... ]
for p in pieces:
    c = np.array([p[0].mean(), p[1].mean()])
    for gr in groups:
        if any(np.hypot(*(c - [q[0].mean(), q[1].mean()])) < 22 for q in gr):
            gr.append(p)
            break
    else:
        groups.append([p])


def is_warm(ys, xs):
    px = rgb[ys, xs]
    return ((px[:, 0] - px[:, 2] > 60) & (px[:, 0] > 120)).sum()


eyes = []
for gr in groups:
    m = np.zeros_like(fig)
    for ys, xs in gr:
        m[ys, xs] = True
    if sum(is_warm(*p) for p in gr) < 8:
        fig |= m  # light speck with no iris: fill it in
        continue
    # Close the dark-ring gaps so the eye is one shape.
    im = Image.fromarray(m.astype(np.uint8) * 255)
    im = im.filter(ImageFilter.MaxFilter(5)).filter(ImageFilter.MinFilter(5))
    eyes.append(np.asarray(im) > 127)
assert len(eyes) == 2, f"expected 2 eyes, found {len(eyes)}: {[int(e.sum()) for e in eyes]}"

paper = tuple(int(v) for v in np.median(rgb[~fig & (lum > 170)], axis=0))

# Head-and-shoulders square from the top of the panel, centred a little right of the eyes (the
# hood's middle), so the eyes are big enough to read at taskbar sizes.
CROP_FRAC = 0.66  # of the panel height
eye_cx = np.mean([np.nonzero(e)[1].mean() for e in eyes])
side = int(H * CROP_FRAC)
x0 = int(round(min(max(eye_cx + side * 0.06 - side / 2, 0), W - side)))
crop = (slice(0, side), slice(x0, x0 + side))
scale = HI / side


def smooth(mask, blur_src_px):
    """Binary mask -> smooth hi-res mask (float 0..1)."""
    im = Image.fromarray((mask[crop] * 255).astype(np.uint8)).resize((HI, HI), Image.BILINEAR)
    im = im.filter(ImageFilter.GaussianBlur(blur_src_px * scale))
    return (np.asarray(im) > 127).astype(np.float32)


canvas = np.empty((HI, HI, 3), dtype=np.float32)
canvas[:] = paper
figure = smooth(fig | np.logical_or.reduce(eyes), 1.4)
canvas = canvas * (1 - figure[..., None]) + np.array(INK) * figure[..., None]

def hull(points):
    """Convex hull (monotone chain) of (x, y) points."""
    pts = sorted(set(points))

    def half(seq):
        out = []
        for p in seq:
            while len(out) >= 2 and (out[-1][0] - out[-2][0]) * (p[1] - out[-2][1]) - (out[-1][1] - out[-2][1]) * (p[0] - out[-2][0]) <= 0:
                out.pop()
            out.append(p)
        return out[:-1]

    return half(pts) + half(reversed(pts))


for eye in eyes:
    # The eye's white as a clean convex shape around its pixels, instead of their ragged outline.
    ys, xs = np.nonzero(eye)
    corners = [((x - x0 + dx) * scale, (y + dy) * scale) for y, x in zip(ys, xs) for dx in (0, 1) for dy in (0, 1)]
    outline = Image.new("L", (HI, HI), 0)
    ImageDraw.Draw(outline).polygon(hull(corners), fill=255)
    shape = np.asarray(outline.filter(ImageFilter.GaussianBlur(1.1 * scale)), dtype=np.float32) / 255
    shape = (shape > 0.5).astype(np.float32)
    layer = Image.new("RGB", (HI, HI), SCLERA)
    d = ImageDraw.Draw(layer)
    # Iris: centred on the eye's warm (orange) pixels.
    r, g, b = (rgb[..., i] for i in range(3))
    warm = eye & (r - b > 60) & (r > 120)
    wy, wx = np.nonzero(warm)
    cx = (wx.mean() - x0 + 0.5) * scale
    cy = (wy.mean() + 0.5) * scale
    radius = np.sqrt(len(wy) / np.pi) * 1.25 * scale
    for frac, colour in RINGS:
        rr = radius * frac
        d.ellipse((cx - rr, cy - rr, cx + rr, cy + rr), fill=colour)
    canvas = canvas * (1 - shape[..., None]) + np.asarray(layer, dtype=np.float32) * shape[..., None]

tile = Image.fromarray(canvas.clip(0, 255).astype(np.uint8)).resize((SIZE, SIZE), Image.LANCZOS)

# Rounded-square tile, transparent outside the corners.
alpha = Image.new("L", (HI, HI), 0)
ImageDraw.Draw(alpha).rounded_rectangle((0, 0, HI - 1, HI - 1), radius=int(HI * 0.2), fill=255)
tile.putalpha(alpha.resize((SIZE, SIZE), Image.LANCZOS))
tile.save(OUT)

if PREVIEW:  # the icon at real sizes on dark and light, plus full size
    sheet = Image.new("RGBA", (SIZE + 40 + 2 * 140, SIZE), (40, 40, 46, 255))
    sheet.paste(tile, (0, 0), tile)
    y = 0
    for s in (128, 64, 48, 32, 24, 16):
        small = tile.resize((s, s), Image.LANCZOS)
        sheet.paste(small, (SIZE + 40, y), small)
        light = Image.new("RGBA", (s, s), (243, 243, 243, 255))
        light.alpha_composite(small)
        sheet.paste(light, (SIZE + 40 + 140, y))
        y += s + 30
    sheet.save(PREVIEW)

print(f"crop x={x0} side={side} paper={paper} eyes={[int(e.sum()) for e in eyes]}")
