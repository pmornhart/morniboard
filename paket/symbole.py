"""Erzeugt alle Symbole aus einer Zeichnung: eine Gummitaste mit Schallbalken."""
from PIL import Image, ImageDraw
import os
W = os.path.join(os.path.dirname(__file__), "..")
SD = f"{W}/streamdeck/com.morni.morniboard.sdPlugin/bilder"

def taste(n, f="#E2401F"):
    g = n * 4
    b = Image.new("RGBA", (g, g)); d = ImageDraw.Draw(b)
    r, m = g * .2, g * .04
    d.rounded_rectangle((m, m, g - m, g - m), r, "#8F2410" if f == "#E2401F" else f)
    d.rounded_rectangle((m, m, g - m, g * .88), r, f)
    for x, h in ((.27, .2), (.42, .46), (.57, .32), (.72, .14)):
        d.rounded_rectangle((g * (x - .045), g * (.46 - h / 2), g * (x + .045), g * (.46 + h / 2)), g * .045, "#FFFFFF")
    return b.resize((n, n), Image.LANCZOS)

def linie(n, art, hg=None):
    g = n * 4; b = Image.new("RGBA", (g, g), hg or (0, 0, 0, 0)); d = ImageDraw.Draw(b)
    w, k = "#FFFFFF", g / 20
    p = lambda *a: tuple(x * k for x in a)
    s = int(1.6 * k)
    if art == "platz":
        for i in range(3):
            for j in range(3): d.rounded_rectangle(p(3 + i * 5, 3 + j * 5, 7 + i * 5, 7 + j * 5), k * .8, w)
    if art == "sound":
        for x, h in ((4, 5), (8, 12), (12, 8), (16, 4)): d.rounded_rectangle(p(x - 1, 10 - h / 2, x + 1, 10 + h / 2), k, w)
    if art == "seite": d.line(p(8, 4, 14, 10, 8, 16), w, int(2.2 * k), "curve")
    if art == "stopp": d.rounded_rectangle(p(5, 5, 15, 15), k, w)
    if art == "mikro":
        d.rounded_rectangle(p(7.5, 2, 12.5, 11), 2.5 * k, w); d.arc(p(4.5, 5, 15.5, 14.5), 0, 180, w, s); d.line(p(10, 14, 10, 18), w, s)
    return b.resize((n, n), Image.LANCZOS)

os.makedirs(SD, exist_ok=True)
gross = taste(256)
gross.save(f"{W}/app/assets/symbol.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (256, 256)])
gross.save(f"{W}/docs/logo.png")
open(f"{W}/app/assets/symbol32.rgba", "wb").write(taste(32).tobytes())
for n in (48, 128): taste(n).save(f"{W}/erweiterung/symbol{n}.png")
for n, x in ((1, ""), (2, "@2x")):
    taste(256 * n).save(f"{SD}/plugin{x}.png")
    linie(28 * n, "sound").save(f"{SD}/kategorie{x}.png")
    for a in ("platz", "sound", "seite", "stopp", "mikro"):
        linie(20 * n, a).save(f"{SD}/a-{a}{x}.png")
        linie(72 * n, a, "#2C3135").save(f"{SD}/t-{a}{x}.png")
