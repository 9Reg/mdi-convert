# Made-up test fonts from Debian's Liberation Sans (and two OTF families). argv: output directory
import sys, copy, struct
from fontTools.ttLib import TTFont, TTCollection, newTable
from fontTools.ttLib.tables._g_l_y_f import Glyph, GlyphComponent
from fontTools.fontBuilder import FontBuilder
from fontTools import subset
out = sys.argv[1]
L = "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf"
def sv(f, n, **k): f.save(f"{out}/{n}.ttf", **k)
def base(): return TTFont(L, recalcBBoxes=False, recalcTimestamp=False)
for n, v in [("fs0002", 2), ("fs0004", 4), ("fs0008", 8), ("fs0006", 6), ("fs0102", 0x102), ("fs0100", 0x100), ("fs0200", 0x200), ("fs0202", 0x202)]:
    f = base(); f["OS/2"].fsType = v; sv(f, n)
for t in ["cmap", "name", "post", "OS/2", "head", "hhea", "hmtx", "maxp", "glyf", "loca"]:
    f = base(); 
    if t == "glyf" : f["glyf"]; f["loca"]
    raw = open(L, "rb").read(); n = struct.unpack(">H", raw[4:6])[0]
    b = bytearray(raw)
    for i in range(n):
        if b[12 + 16*i:16 + 16*i] == t.ljust(4).encode(): b[12 + 16*i:16 + 16*i] = b"zzzz"
    open(f"{out}/no-{t.replace('/','')}.ttf", "wb").write(b)
def raw_table(f, tag, off, data, n):
    f.save(f"{out}/{n}.ttf"); b = bytearray(open(f"{out}/{n}.ttf", "rb").read())
    k = struct.unpack(">H", b[4:6])[0]
    for i in range(k):
        if b[12 + 16*i:16 + 16*i] == tag: o = struct.unpack(">I", b[12 + 16*i + 8:12 + 16*i + 12])[0]; b[o+off:o+off+len(data)] = data
    open(f"{out}/{n}.ttf", "wb").write(b)
for n, u in [("upem0", 0), ("upem1", 1), ("upem65535", 65535)]: raw_table(base(), b"head", 18, struct.pack(">H", u), n)
def comp(f, name, parts):
    g = Glyph(); g.numberOfContours = -1; g.components = []
    for p in parts:
        c = GlyphComponent(); c.glyphName = p; c.x = c.y = 0; c.flags = 0x1000; g.components.append(c)
    g.xMin = g.yMin = 0; g.xMax = g.yMax = 100; f["glyf"][name] = g
f = base(); comp(f, "H", ["H"]); sv(f, "loop-self")
f = base(); comp(f, "H", ["e"]); comp(f, "e", ["H"]); sv(f, "loop-two")
# doubling: 24 levels of two components each = 16 million copies of one outline
f = base(); order = [g for g in f.getGlyphOrder() if g not in ("H", "l")][300:324]
prev = "l"
for g in order: comp(f, g, [prev, prev]); prev = g
comp(f, "H", [prev, prev]); f["maxp"].maxComponentDepth = 30; sv(f, "comp-double24")
f = base(); order2 = order[:8]; prev = "l"
for g in order2: comp(f, g, [prev]*40); prev = g
comp(f, "H", [prev]*40); sv(f, "comp-40x9")
f = base(); comp(f, "H", ["l"]); f["glyf"]["H"].components[0].flags |= 0; sv(f, "comp-ok"); raw = None
def ps(n, s):
    f = base(); f["name"].names = [x for x in f["name"].names if x.nameID != 6]; f["name"].setName(s, 6, 3, 1, 0x409); sv(f, n)
ps("ps-long-ascii", "A" * 300); ps("ps-long-odd", "A" * 108 + "é中" * 60); ps("ps-long-cjk", "中" * 100); ps("ps-euro", "x" + "€" * 100); ps("ps-empty", ""); ps("ps-lastresort", "LastResort"); ps("ps-slash", "a/b (c)\n#%")
b = open(L, "rb").read(); open(f"{out}/cut-half.ttf", "wb").write(b[:len(b)//2]); open(f"{out}/empty.ttf", "wb").write(b""); open(f"{out}/text.ttf", "wb").write(b"not a font" * 50)
c = TTCollection(); c.fonts = [base(), TTFont(L.replace("Sans-Regular", "Serif-Regular"))]; c.save(f"{out}/two.ttc")
# variable TrueType
fb = FontBuilder(1000, isTTF=True); fb.setupGlyphOrder([".notdef", "H", "e"]); fb.setupCharacterMap({72: "H", 101: "e"})
from fontTools.pens.ttGlyphPen import TTGlyphPen
def sq(w):
    p = TTGlyphPen(None); p.moveTo((0, 0)); p.lineTo((0, 700)); p.lineTo((w, 700)); p.lineTo((w, 0)); p.closePath(); return p.glyph()
fb.setupGlyf({g: sq(400) for g in [".notdef", "H", "e"]}); fb.setupHorizontalMetrics({g: (500, 0) for g in [".notdef", "H", "e"]}); fb.setupHorizontalHeader(ascent=800, descent=-200)
fb.setupNameTable({"familyName": "Var", "styleName": "Regular", "psName": "Var"}); fb.setupOS2(); fb.setupPost(); fb.setupFvar([("wght", 100, 400, 900, "Weight")], [])
from fontTools.ttLib.tables.TupleVariation import TupleVariation
fb.setupGvar({"H": [TupleVariation({"wght": (0, 1, 1)}, [(0, 0), (0, 0), (100, 0), (100, 0)] + [(0, 0)]*4)]}); fb.save(f"{out}/variable.ttf")
# blank.ttf: 65 535 empty glyphs, no cmap entries; advance 500/1000
n = 65535
def T(d): return d + b"\0" * (-len(d) % 4)
head = struct.pack(">IIIIHHqqhhhhHHhhh", 0x10000, 0x10000, 0, 0x5F0F3CF5, 3, 1000, 0, 0, 0, -200, 500, 800, 0, 8, 2, 0, 0)
hhea = struct.pack(">IhhhHhhhhhhhhhhhH", 0x10000, 800, -200, 0, 500, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1)
maxp = struct.pack(">IH13H", 0x10000, n, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0)
hmtx = struct.pack(">Hh", 500, 0) + b"\0\0" * (n - 1)
loca = b"\0\0" * (n + 1); post = struct.pack(">IIhhIIIII", 0x30000, 0, -100, 50, 0, 0, 0, 0, 0)
nm = "MdiBlank".encode("utf-16-be"); name = struct.pack(">HHH6H", 0, 1, 18, 3, 1, 0x409, 6, len(nm), 0) + nm
cm = struct.pack(">HHHHI", 0, 1, 3, 1, 12) + struct.pack(">HHHHHHHHHHhH", 4, 24, 0, 2, 2, 0, 0, 0xFFFF, 0, 0xFFFF, 1, 0)
tabs = {"cmap": cm, "glyf": b"\0\0\0\0", "head": head, "hhea": hhea, "hmtx": hmtx, "loca": loca, "maxp": maxp, "name": name, "post": post}
d, body, o = b"", b"", 12 + 16 * len(tabs)
for t, v in sorted(tabs.items()): d += struct.pack(">4sIII", t.encode(), 0, o + len(body), len(v)); body += T(v)
open(f"{out}/blank.ttf", "wb").write(struct.pack(">IHHHH", 0x10000, len(tabs), 128, 3, 16) + d + body)
