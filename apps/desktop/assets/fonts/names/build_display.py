"""Display-name fonts with character: a Latin face and an Arabic face of the same mood in one file.

python build_display.py <folder with the @fontsource packages> <out>   (fontTools, brotli)
Writes name-<id>.ttf (desktop app) and name-<id>.woff2 (web app)."""
import os, sys
from fontTools import subset
from fontTools.merge import Merger
from fontTools.ttLib import TTFont
from fontTools.ttLib.scaleUpem import scale_upem

SRC, OUT = sys.argv[1:3]
UPM = 1000
# id: (Latin package, weight, size, Cyrillic?), (Arabic package, weight, size)
FONTS = {
    "bubble": (("cherry-bomb-one", 400, 1.0), ("baloo-bhaijaan-2", 800, 1.0)),
    "hero": (("bangers", 400, 1.08), ("lalezar", 400, 1.1)),
    "pixel": (("pixelify-sans", 700, 1.0), ("handjet", 800, 1.18)),
    "castle": (("pirata-one", 400, 1.14), ("blaka", 400, 1.24)),
    "rocker": (("new-rocker", 400, 1.02), ("rakkas", 400, 1.12)),
    "spooky": (("creepster", 400, 1.1), ("jomhuria", 400, 1.55)),
    "orbit": (("orbitron", 800, 0.9), ("changa", 700, 0.98)),
    "journal": (("kalam", 700, 1.04), ("playpen-sans-arabic", 600, 0.96)),
    "block": (("bungee", 400, 0.9), ("reem-kufi", 700, 1.2)),
    "royal": (("cinzel-decorative", 700, 0.94), ("aref-ruqaa", 700, 1.2)),
    "script": (("pacifico", 400, 0.96), ("lemonada", 600, 0.86)),
    "jolly": (("lilita-one", 400, 1.04), ("marhey", 700, 0.96)),
}
ARABIC = [*range(0x600, 0x700), *range(0x750, 0x780), *range(0x8A0, 0x900), *range(0xFB50, 0xFE00), *range(0xFE70, 0xFEFD)]


def part(pkg, script, weight, size, keep):
    path = os.path.join(SRC, pkg, "files", f"{pkg}-{script}-{weight}-normal.woff2")
    if not os.path.exists(path):
        return None
    font = TTFont(path)
    font.flavor = None
    opts = subset.Options()
    opts.hinting = False
    opts.layout_features = ["*"]
    opts.name_IDs = ["*"]
    opts.notdef_outline = True
    opts.drop_tables += ["DSIG", "STAT", "MVAR", "HVAR", "gasp", "vhea", "vmtx", "VORG", "BASE", "JSTF", "meta", "LTSH", "VDMX", "hdmx", "COLR", "CPAL", "SVG "]
    codes = [c for c in font.getBestCmap() if keep(c)]
    if not codes:
        return None
    cut = subset.Subsetter(opts)
    cut.populate(unicodes=codes)
    cut.subset(font)
    # drawn `size` times as large in the same em
    scale_upem(font, round(UPM * size))
    font["head"].unitsPerEm = UPM
    os2 = font["OS/2"]
    os2.version = 4
    for field in ("ulCodePageRange1", "ulCodePageRange2", "sxHeight", "sCapHeight", "usDefaultChar", "usBreakChar", "usMaxContext"):
        if not hasattr(os2, field):
            setattr(os2, field, 0)
    return font


os.makedirs(OUT, exist_ok=True)
for fid, ((latin, lw, ls), (arabic, aw, az)) in FONTS.items():
    is_arabic = set(ARABIC).__contains__
    seen: set[int] = set()
    parts = []
    for pkg, script, weight, size, want in [
        (latin, "latin", lw, ls, False), (latin, "latin-ext", lw, ls, False), (latin, "cyrillic", lw, ls, False),
        (arabic, "arabic", aw, az, True),
    ]:
        font = part(pkg, script, weight, size, lambda c: c not in seen and is_arabic(c) == want)
        if font is None:
            continue
        seen |= set(font.getBestCmap())
        tmp = os.path.join(OUT, f"_{fid}_{script}.ttf")
        font.save(tmp)
        parts.append(tmp)
    font = Merger().merge(parts)
    for tmp in parts:
        os.remove(tmp)
    # the line of Zrzur Sans: every name stands on one baseline with the text beside it
    for table, up, down, gap in (("hhea", "ascent", "descent", "lineGap"), ("OS/2", "sTypoAscender", "sTypoDescender", "sTypoLineGap")):
        setattr(font[table], up, 1025)
        setattr(font[table], down, -275)
        setattr(font[table], gap, 0)
    font["OS/2"].usWinAscent, font["OS/2"].usWinDescent = 1025, 275
    font["OS/2"].fsSelection |= 1 << 7
    font["OS/2"].usWeightClass = 700
    # no Reserved Font Name is kept
    family = f"Zrzur Name {fid.capitalize()}"
    flat = family.replace(" ", "")
    for rec in list(font["name"].names):
        new = {1: family, 2: "Bold", 3: f"Zrzur;{flat}-Bold", 4: family + " Bold", 6: flat + "-Bold", 16: family, 17: "Bold"}.get(rec.nameID)
        if new:
            font["name"].setName(new, rec.nameID, rec.platformID, rec.platEncID, rec.langID)
    font["OS/2"].fsSelection = (font["OS/2"].fsSelection | 1 << 5) & ~(1 << 6)
    font["head"].macStyle |= 1
    out = os.path.join(OUT, f"name-{fid}.ttf")
    font.save(out)
    font.flavor = "woff2"
    font.save(out[:-3] + "woff2")
    print(fid, latin, arabic, len(font.getBestCmap()), os.path.getsize(out), os.path.getsize(out[:-3] + "woff2"))
