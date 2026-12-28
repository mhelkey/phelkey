"""Draws the benchmark pictures. Needs Pillow. Run it only to add or change one.

They are our own drawings, because this repository is public: don't add real logos or
stock art here. Put those in `private/`, which stays on this computer.
"""

import math
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).parent / "pictures"
SIZE = 2400  # drawn large, then shrunk, so edges are soft like in real pictures
SHRINK = 3


def canvas(color):
    image = Image.new("RGBA", (SIZE, SIZE), color)
    return image, ImageDraw.Draw(image)


def save(image, name, **options):
    small = image.resize((SIZE // SHRINK, SIZE // SHRINK), Image.LANCZOS)
    if name.endswith(".jpg"):
        small = small.convert("RGB")
    small.save(HERE / name, **options)


def curve(points, steps=60):
    """A smooth line through the points (Catmull-Rom)."""
    padded = [points[0], *points, points[-1]]
    result = []
    for a, b, c, d in zip(padded, padded[1:], padded[2:], padded[3:]):
        for step in range(steps):
            t = step / steps
            result.append(tuple(
                0.5 * (2 * b[k] + (c[k] - a[k]) * t
                       + (2 * a[k] - 5 * b[k] + 4 * c[k] - d[k]) * t * t
                       + (3 * b[k] - a[k] - 3 * c[k] + d[k]) * t ** 3)
                for k in (0, 1)))
    return [*result, points[-1]]


def stroke(draw, points, color, width):
    """A line with round ends and no gaps in its bends."""
    r = width / 2
    for (x0, y0), (x1, y1) in zip(points, points[1:]):
        steps = max(1, math.ceil(math.hypot(x1 - x0, y1 - y0) / max(1, r / 4)))
        for step in range(steps + 1):
            x, y = x0 + (x1 - x0) * step / steps, y0 + (y1 - y0) * step / steps
            draw.ellipse((x - r, y - r, x + r, y + r), fill=color)


def flowers():
    """Thin black line art: closed petals, solid centers, double stems, tiny leaves."""
    image, draw = canvas("white")
    ink, thin = "#2c2c2c", 8

    def flower(x, y, radius, turn):
        for petal in range(5):
            angle = turn + petal * math.tau / 5
            at = lambda distance, spread: (  # noqa: E731
                x + radius * distance * math.cos(angle + spread),
                y + radius * distance * math.sin(angle + spread))
            stroke(draw, curve([at(0.2, 0), at(0.75, -0.5), at(1, -0.25), at(0.94, 0),
                                at(1, 0.25), at(0.75, 0.5), at(0.2, 0)]), ink, thin)
        for ray in range(18):
            angle = ray * math.tau / 18
            length = radius * (0.3 if ray % 2 else 0.22)
            stroke(draw, [(x, y), (x + length * math.cos(angle), y + length * math.sin(angle))],
                   ink, thin)
        middle = radius * 0.15
        draw.ellipse((x - middle, y - middle, x + middle, y + middle), fill=ink)

    def stem(points, gap):
        for side in (-gap, gap):
            stroke(draw, curve([(x + side, y) for x, y in points]), ink, thin)

    def leaf(x, y, angle, length):
        for part in range(5):
            along = length * part / 5
            base = (x + along * math.cos(angle), y + along * math.sin(angle))
            for side in (-0.7, 0.7):
                tip = angle + side
                reach = length * 0.4
                bulge = 0.18
                stroke(draw, curve([
                    base,
                    (base[0] + reach * 0.6 * math.cos(tip - bulge),
                     base[1] + reach * 0.6 * math.sin(tip - bulge)),
                    (base[0] + reach * math.cos(tip), base[1] + reach * math.sin(tip)),
                    (base[0] + reach * 0.6 * math.cos(tip + bulge),
                     base[1] + reach * 0.6 * math.sin(tip + bulge)),
                    base], 20), ink, 7)
        stroke(draw, [(x, y), (x + length * math.cos(angle), y + length * math.sin(angle))],
               ink, thin)

    stem([(760, 980), (980, 1500), (1180, 2200)], 13)
    stem([(1640, 860), (1400, 1500), (1240, 2220)], 13)
    stem([(1180, 640), (1230, 1300), (1210, 2240)], 13)
    leaf(960, 1480, math.radians(165), 420)
    leaf(1430, 1420, math.radians(20), 420)
    leaf(1330, 1800, math.radians(-10), 360)
    flower(640, 800, 340, 0.2)
    flower(1180, 430, 340, 0.9)
    flower(1760, 700, 360, 0.5)
    save(image, "flowers.png")


def team_logo():
    """Like a sports logo with its background cut out: an outlined swoosh with thin
    highlights, behind a tilted band with bold letters."""
    image, draw = canvas((0, 0, 0, 0))
    teal, blue, cream = "#0f4a50", "#7c9fb0", "#d3cbbb"
    swoosh = curve([(1950, 560), (1500, 260), (800, 330), (480, 800), (900, 1150),
                    (1600, 1300), (1900, 1650), (1500, 2100), (850, 2130), (460, 1840)])
    stroke(draw, swoosh, teal, 430)
    stroke(draw, swoosh, blue, 320)
    for shift, start, end, color, width in [(-70, 20, 200, teal, 34), (-20, 40, 190, cream, 22),
                                            (60, 330, 500, teal, 34), (20, 340, 480, cream, 22),
                                            (90, 60, 140, cream, 14)]:
        stroke(draw, [(x + shift, y + shift) for x, y in swoosh[start:end]], color, width)

    band = [(180, 1080), (2180, 780), (2230, 1210), (230, 1510)]
    draw.polygon(band, fill=teal)
    letters = {
        "R": [[(0, 1), (0, 0), (0.7, 0), (0.8, 0.25), (0.7, 0.5), (0, 0.5)], [(0.35, 0.5), (0.8, 1)]],
        "I": [[(0.2, 0), (0.2, 1)]],
        "V": [[(0, 0), (0.4, 1), (0.8, 0)]],
        "E": [[(0.75, 0), (0, 0), (0, 1), (0.75, 1)], [(0, 0.5), (0.65, 0.5)]],
        "N": [[(0, 1), (0, 0), (0.75, 1), (0.75, 0)]],
        "S": [[(0.75, 0.05), (0.1, 0), (0, 0.25), (0.75, 0.7), (0.65, 1), (0, 0.95)]],
    }
    for place, letter in enumerate("RIVERS"):
        for line in letters[letter]:
            points = []
            for x, y in line:
                across = 320 + place * 310 + x * 200 - y * 30
                points.append((across, 1220 - (across - 320) * 0.15 + (y - 0.5) * 210 + 60))
            stroke(draw, points, cream, 76)
    save(image, "team-logo.png")


def cartoon():
    """Flat colors with black outlines of medium width."""
    image, draw = canvas("white")
    draw.ellipse((400, 400, 2000, 2000), fill="#f7c531", outline="black", width=24)
    for x in (850, 1400):
        draw.ellipse((x, 850, x + 180, 1150), fill="white", outline="black", width=14)
    draw.arc((800, 1000, 1600, 1700), 20, 160, fill="black", width=16)
    draw.polygon([(700, 450), (1200, 60), (1700, 450)], fill="#2a62c4", outline="black", width=20)
    save(image, "cartoon.png")


def two_inks():
    """Thin crossing lines in two colors."""
    image, draw = canvas("white")
    for ring in range(5):
        at = 300 + ring * 120
        draw.ellipse((at, at, at + 1200, at + 1200),
                     outline=("#c8102e", "#1b5fbf")[ring % 2], width=9)
    save(image, "two-inks.png")


def pencil():
    """Pale gray lines on cream paper, with JPEG noise."""
    image, draw = canvas("#f7f1e3")
    for spoke in range(12):
        angle = spoke * math.pi / 6
        draw.line((1200, 1200, 1200 + 900 * math.cos(angle), 1200 + 900 * math.sin(angle)),
                  fill="#8b8b8b", width=10)
    draw.ellipse((800, 800, 1600, 1600), outline="#777777", width=10)
    save(image, "pencil.jpg", quality=60)


def dark_badge():
    """White lines on a dark background."""
    image, draw = canvas("#1d2440")
    draw.rounded_rectangle((400, 400, 2000, 2000), 200, outline="white", width=10)
    draw.line((400, 1200, 2000, 1200), fill="white", width=8)
    draw.ellipse((900, 900, 1500, 1500), fill="#e0483e")
    save(image, "dark-badge.png")


def clear_lines():
    """Lines on a see-through background."""
    image, draw = canvas((0, 0, 0, 0))
    draw.ellipse((400, 400, 2000, 2000), outline="#3a1a6a", width=10)
    draw.line((700, 700, 1700, 1700), fill="#3a1a6a", width=10)
    save(image, "clear-lines.png")


def fading_lines():
    """One-line faces: strokes that go from heavy to hairline, and from black to pale gray."""
    image, draw = canvas("white")

    def brush(points, widths, grays):
        """A stroke that changes evenly along its length."""
        line = curve(points)
        for i, (start, end) in enumerate(zip(line, line[1:])):
            t = i / len(line)
            gray = round(grays[0] + (grays[1] - grays[0]) * t)
            stroke(draw, [start, end], (gray, gray, gray), widths[0] + (widths[1] - widths[0]) * t)

    # a face looking right, and one looking left
    brush([(820, 260), (980, 520), (960, 760), (1130, 1010), (1040, 1090), (1090, 1190), (1010, 1280),
           (1060, 1420), (960, 1560), (640, 1540), (420, 1300)], (19, 19), (20, 20))
    brush([(820, 260), (640, 640), (360, 980), (250, 1200), (420, 1300)], (19, 14), (20, 20))
    brush([(1720, 330), (1500, 620), (1420, 900), (1220, 1080), (1300, 1180), (1230, 1290),
           (1330, 1400), (1280, 1560), (1500, 1680), (1900, 1500)], (8, 19), (110, 20))
    brush([(1720, 330), (1760, 700), (1900, 1050), (2060, 1300)], (8, 6), (110, 200))
    # eyes
    brush([(560, 860), (700, 780), (850, 850), (700, 900), (560, 860)], (16, 12), (20, 40))
    brush([(1560, 860), (1680, 780), (1800, 850)], (10, 14), (60, 30))
    # shoulders, trailing off
    brush([(420, 1540), (220, 1700), (420, 1980), (900, 2040), (1250, 1960)], (12, 6), (50, 200))
    brush([(1900, 1500), (1980, 1750), (1700, 2050), (1450, 2250)], (17, 8), (20, 90))
    save(image, "fading-lines.png")


def soft_photo():
    """Smooth color changes, like a photo. There are no lines to find here."""
    side = SIZE // SHRINK
    image = Image.new("RGB", (side, side))
    for y in range(side):
        for x in range(side):
            far = min(math.hypot(x - 400, y - 380) / 400, 1)
            image.putpixel((x, y), (int(230 - 150 * far),
                                    int(150 - 60 * math.sin(x / 90) * far), int(90 + 100 * far)))
    image.save(HERE / "soft-photo.jpg", quality=70)


if __name__ == "__main__":
    HERE.mkdir(exist_ok=True)
    for draw_picture in (flowers, team_logo, cartoon, two_inks, pencil, dark_badge,
                         clear_lines, fading_lines, soft_photo):
        draw_picture()
