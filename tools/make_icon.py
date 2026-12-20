# Draws the Indoor Ride app icon: a workout profile in zone colours on a dark tile.
# Run: python3 tools/make_icon.py assets/icon.png /tmp/icon-32px-preview.png (needs Pillow).
import sys
from PIL import Image, ImageDraw
S = 1024
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
m = 100  # macOS icon grid margin
d.rounded_rectangle([m, m, S - m, S - m], radius=185, fill=(28, 30, 38, 255))
# Steps: (width share, height share, colour) - warm-up, intervals, cool-down.
steps = [
    (1.2, 0.30, (45, 107, 214)),
    (1.0, 0.48, (39, 163, 94)),
    (0.8, 0.82, (229, 126, 16)),
    (0.6, 0.40, (39, 163, 94)),
    (0.8, 0.82, (229, 126, 16)),
    (1.2, 0.30, (45, 107, 214)),
]
left, right, base, top = m + 110, S - m - 110, S - m - 150, m + 150
gap = 18
total = sum(w for w, _, _ in steps)
usable = right - left - gap * (len(steps) - 1)
x = left
for w, h, c in steps:
    width = usable * w / total
    y = base - (base - top) * h
    d.rounded_rectangle([x, y, x + width, base], radius=22, fill=c + (255,))
    x += width + gap
# Baseline.
d.rounded_rectangle([left, base + 34, right, base + 58], radius=12, fill=(232, 232, 236, 255))
img.resize((512, 512), Image.LANCZOS).save(sys.argv[1])
img.resize((32, 32), Image.LANCZOS).resize((256, 256), Image.NEAREST).save(sys.argv[2])
