import sys, os
from fontTools.ttLib import TTFont
from fontTools.merge import Merger
from fontTools import subset
SRC = sys.argv[1]; OUT = sys.argv[2]
FONTS = {  # id: (package, weight, subsets)
 "mono": ("jetbrains-mono", 700, ["latin","latin-ext","cyrillic"]),
 "rounded": ("nunito", 800, ["latin","latin-ext","cyrillic"]),
 "geo": ("outfit", 700, ["latin","latin-ext"]),
 "modern": ("poppins", 700, ["latin","latin-ext"]),
 "elegant": ("raleway", 700, ["latin","latin-ext","cyrillic"]),
 "strong": ("montserrat", 800, ["latin","latin-ext","cyrillic"]),
 "clear": ("lexend", 700, ["latin","latin-ext"]),
 "soft": ("rubik", 700, ["latin","latin-ext","cyrillic","arabic"]),
 "slab": ("bitter", 700, ["latin","latin-ext","cyrillic"]),
 "classic": ("ibm-plex-serif", 700, ["latin","latin-ext","cyrillic"]),
 "comic": ("comic-neue", 700, ["latin"]),
 "typewriter": ("space-mono", 700, ["latin","latin-ext"]),
 "code": ("fira-code", 700, ["latin","latin-ext","cyrillic"]),
 "kufi": ("noto-sans-arabic", 700, ["arabic","latin"]),
}
os.makedirs(OUT, exist_ok=True)
total = 0
for fid, (pkg, w, subs) in FONTS.items():
    parts = []
    for s in subs:
        p = os.path.join(SRC, pkg, "files", f"{pkg}-{s}-{w}-normal.woff")
        f = TTFont(p); f.flavor = None
        tmp = os.path.join(OUT, f"_{fid}_{s}.ttf"); f.save(tmp); parts.append(tmp)
    if len(parts) > 1:
        font = Merger().merge(parts)
    else:
        font = TTFont(parts[0])
    for t in parts: os.remove(t)
    # drop hinting and unused tables to keep it small
    opts = subset.Options(); opts.hinting = False; opts.layout_features = ["*"]; opts.name_IDs = ["*"]; opts.notdef_outline = True
    sub = subset.Subsetter(opts); sub.populate(unicodes=font.getBestCmap().keys()); sub.subset(font)
    family = f"Zrzur Name {fid.capitalize()}"
    name = font["name"]
    for rec in list(name.names):
        # (2026-12-19) no Reserved Font Name (e.g. IBM's "Plex") left in the unique id
        if rec.nameID == 3:
            name.setName("Zrzur;" + family.replace(" ", "") + "-Bold", 3, rec.platformID, rec.platEncID, rec.langID)
        if rec.nameID in (1, 4, 16, 6):
            v = family if rec.nameID in (1, 16) else (family.replace(" ", "") + "-Bold" if rec.nameID == 6 else family + " Bold")
            name.setName(v, rec.nameID, rec.platformID, rec.platEncID, rec.langID)
    out = os.path.join(OUT, f"name-{fid}.ttf"); font.save(out)
    size = os.path.getsize(out); total += size
    print(fid, pkg, w, subs, size)
print("total", total)
