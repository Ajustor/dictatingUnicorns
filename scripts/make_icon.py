# Usage: python scripts/make_icon.py ../browsingUnicorns/assets/icon.png assets/icon.png assets/icon.ico preview.png
# Needs Pillow. Redraws browsingUnicorns' globe as a microphone.
"""dictatingUnicorns' icon: the suite's unicorn (browsingUnicorns' icon),
the globe replaced by a microphone in the same neon style."""
import sys
from PIL import Image, ImageDraw, ImageFilter

src, out_png, out_ico, preview = sys.argv[1:5]
im = Image.open(src).convert("RGBA")
W, H = im.size
px = im.load()
orig = im.copy()
opx = orig.load()

# 1. Background model by row, sampled right of the globe, extrapolated below.
rows = {}
for y in range(90, 215):
    rows[y] = opx[247, y][:3]
(y0, c0), (y1, c1) = (150, rows[150]), (214, rows[214])
def bg(y):
    if y in rows:
        return rows[y]
    t = (y - y0) / (y1 - y0)
    return tuple(max(0, round(a + (b - a) * t)) for a, b in zip(c0, c1))

# 2. Erase the globe and its glow (bluish/greenish pixels), not the hoof
#    (purple: g < r) nor the leg (light lavender).
cx, cy, R = 204, 206, 60
for y in range(161, H):
    for x in range(150, W):
        if (x - cx) ** 2 + (y - cy) ** 2 > R * R:
            continue
        r, g, b, a = opx[x, y]
        if a == 0:
            continue
        if 164 <= x <= 178 and 180 <= y <= 196 and b - r > 12 and r < 225 and not (g < r - 5):
            px[x, y] = (*bg(y), a)
            continue
        light = r > 170 and abs(g - r) < 18 and b - r < 45
        hoof = g < r - 5 and r > 70
        bb = bg(y)[2]
        if not light and not hoof and (g > r + 4 or b > bb + 8):
            px[x, y] = (*bg(y), a)

# 3. The microphone, drawn 4x then reduced for smooth edges.
S = 4
layer = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
d = ImageDraw.Draw(layer)
def s(*v):
    return [round(c * S) for c in v]
CYAN = (90, 225, 245, 255)
BODY = (38, 92, 170, 255)
BODY_HI = (74, 140, 215, 255)
DARK = (22, 40, 88, 255)
mx = 195                     # axis of the microphone
top, bottom = 160, 214       # capsule
half = 17
# glow
glow = Image.new("RGBA", layer.size, (0, 0, 0, 0))
gd = ImageDraw.Draw(glow)
gd.rounded_rectangle(s(mx - half - 4, top - 4, mx + half + 4, bottom + 4), radius=(half + 4) * S, fill=(60, 200, 240, 110))
gd.arc(s(mx - 30, 176, mx + 30, 232), 0, 180, fill=(60, 200, 240, 110), width=8 * S)
glow = glow.filter(ImageFilter.GaussianBlur(6 * S))
layer.alpha_composite(glow)
# U holder, stem and base
d.arc(s(mx - 27, 180, mx + 27, 228), 0, 180, fill=CYAN, width=4 * S)
d.rounded_rectangle(s(mx - 2.5, 226, mx + 2.5, 241), radius=2 * S, fill=CYAN)
d.rounded_rectangle(s(mx - 22, 239, mx + 22, 246), radius=3.5 * S, fill=CYAN)
d.rounded_rectangle(s(mx - 20, 240.5, mx + 20, 244.5), radius=2 * S, fill=BODY)
# capsule
d.rounded_rectangle(s(mx - half, top, mx + half, bottom), radius=half * S, fill=BODY, outline=CYAN, width=3 * S)
# highlight on the left of the capsule
d.rounded_rectangle(s(mx - half + 5, top + 8, mx - half + 10, bottom - 14), radius=3 * S, fill=BODY_HI)
# grille: horizontal lines on the upper part, a vertical one in the middle
for gy in (172, 180, 188):
    d.line(s(mx - half + 4, gy, mx + half - 4, gy), fill=CYAN, width=2 * S)
d.line(s(mx, top + 4, mx, 192), fill=CYAN, width=2 * S)
# band under the grille
d.rounded_rectangle(s(mx - half + 1.5, 195, mx + half - 1.5, 200), radius=1 * S, fill=DARK)
layer = layer.resize((W, H), Image.LANCZOS)
im.alpha_composite(layer)

# 4. The hoof stays in front of the microphone.
for y in range(160, 196):
    for x in range(148, 188):
        r, g, b, a = opx[x, y]
        if a and g < r - 5 and r > 70 and b > 90:
            px[x, y] = (r, g, b, a)

# Keep the rounded square's transparent corners.
for y in range(H):
    for x in range(W):
        if opx[x, y][3] == 0:
            px[x, y] = (0, 0, 0, 0)

im.save(out_png)
im.save(out_ico, sizes=[(16, 16), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
im.crop((96, 96, 256, 256)).resize((480, 480), Image.LANCZOS).save(preview)
