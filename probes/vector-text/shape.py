# shape.py CACHE LIST : the letter by shape. Every code drawn, its embedded outline against the outlines of 14 standard fonts (letters, digits, marks, cp1252 and Mac Roman);
# does the nearest one carry the letter the mirror rule gives? Per face; which of the two encodings its high bytes need. Counts and code points only.
from txt import *
from fonts import stream, entries, sfnt
from collections import Counter, defaultdict
from PIL import Image, ImageFont
import io, warnings; import numpy as np
from fontTools.ttLib import TTFont
warnings.simplefilter('ignore'); L = open(sys.argv[2]).read().split('\n'); SD = '/System/Library/Fonts/Supplemental/'; PX = 64
def uni(b):
    t = TTFont(io.BytesIO(b)); c = next(x for x in t['cmap'].tables if x.platformID == 3); c.platEncID = 1; t['cmap'].tables = [c]; o = io.BytesIO(); t.save(o); return o.getvalue()
def vec(f, ch):  # 64 px glyph: 20 x 20 box coverage, plus size and height above the baseline
    m, off = f.getmask2(chr(ch), mode='L', anchor='ls'); w, h = m.size
    if not w or not h: return None
    a = np.array(m, dtype=np.uint8).reshape(h, w); q = np.array(Image.fromarray(a).resize((20, 20), Image.BOX), float) / 255
    return np.concatenate([q.ravel(), 4 * np.array([w / PX, h / PX, -off[1] / PX]) ** 1])
ST = []; LAB = []
hi = {ord(bytes([b]).decode(en, 'ignore') or '\0') for b in range(0x80, 0x100) for en in ('cp1252', 'mac_roman')} - {0}
for n in ('Arial', 'Arial Bold', 'Arial Italic', 'Times New Roman', 'Times New Roman Bold', 'Times New Roman Italic', 'Times New Roman Bold Italic', 'Courier New', 'Georgia', 'Verdana', 'Tahoma', 'Trebuchet MS', 'Arial Narrow', 'Arial Narrow Bold'):
    p = SD + n + '.ttf'; cm = TTFont(p).getBestCmap(); f = ImageFont.truetype(p, PX)
    for ch in list(range(33, 127)) + sorted(hi):
        if ch in cm:
            v = vec(f, ch)
            if v is not None: ST.append(v); LAB.append(ch)
ST = np.array(ST); LAB = np.array(LAB)
EQ = [set(map(ord, s)) for s in ('lI1|i', 'O0o', 'cC', 'sS', 'vV', 'wW', 'xX', 'zZ', '-_–—\xad\xaf', "'`‘’,\xb4\x22‚", '.\xb7•', '\x22“”', 'pP', 'kK', 'uU', 'yY', 'fj')]
same = lambda a, b: a == b or any(a in q and b in q for q in EQ)
def dec(b, en):
    try: return ord(bytes([b]).decode(en))
    except UnicodeDecodeError: return None
use = defaultdict(Counter); pg = defaultdict(set); D = {}
for fi, pi, t, h, z in load(sys.argv[1]):
    for x in text(zlib.decompress(z)):
        f = x[4]
        if f and x[0] == 84 and f['cs'] == 1 and x[1] and all(map(pua, x[1])): use[fi, f['face']].update(x[1]); pg[fi, f['face']].add((fi, pi))
for fi in sorted({k[0] for k in use}):
    for p, e, em, f in entries(stream(open(L[fi], 'rb').read())[2]): D.setdefault((fi, em[40:104].decode('utf-16le').split('\0')[0]), sfnt(f))
CL = Counter(); CC = Counter(); CP = defaultdict(set); EN = Counter(); HB = defaultdict(Counter); low = []; enc = {}; aN = aK = 0; misc = Counter()
for i, (k, u) in enumerate(sorted(use.items(), key=lambda q: -sum(q[1].values()))):
    f = ImageFont.truetype(io.BytesIO(uni(D[k])), PX); ok = n = okw = nw = 0; ce = Counter()
    for c, m in u.items():
        if c == 0xf020: continue
        b = 0x120 - (c & 255); v = vec(f, c)
        d = ((ST - v) ** 2).sum(1); o = np.argsort(d)[:5]; near = {int(LAB[j]) for j in o[:3]}
        if b < 0x7f: g = any(same(b, q) for q in near); ok += g; n += 1; okw += g * m; nw += m; aN += 1; aK += g
        else:
            w, mc = dec(b, 'cp1252'), dec(b, 'mac_roman'); gw, gm = any(w and same(w, q) for q in near), any(mc and same(mc, q) for q in near)
            r = 'both' if gw and gm else 'cp1252' if gw else 'mac' if gm else 'neither'; ce[r] += 1; HB[b][r] += 1
    cls = 'letters by shape >= 80%' if n and ok / n >= .8 else '50-80%' if n and ok / n >= .5 else 'under 50%' if n else 'no ascii code'
    CL[cls] += 1; CC[cls] += sum(u.values()); CP[cls] |= pg[k]; e = 'mixed' if ce['cp1252'] and ce['mac'] else 'cp1252' if ce['cp1252'] else 'mac' if ce['mac'] else 'high bytes but undecided' if ce else 'ascii only'; EN[e] += 1; EN[e + ' codes >= 7f'] += sum(m for c, m in u.items() if 0x120 - (c & 255) >= 0x7f and c != 0xf020)
    if cls not in ('letters by shape >= 80%',): low.append((i, k[0], len(pg[k]), 'codes', sum(u.values()), 'distinct', len(u), 'ascii ok', ok, n, dict(ce)))
for c in CL: print(c, 'faces', CL[c], 'codes', CC[c], 'pages', len(CP[c]))
print('distinct (face, ascii code) pairs', aN, 'nearest shape is the letter', aK)
print('encoding by high bytes', dict(EN))
for b in sorted(HB): print('%02x cp1252 %s mac %s' % (b, dec(b, 'cp1252') and hex(dec(b, 'cp1252')), hex(dec(b, 'mac_roman'))), dict(HB[b]))
for r in low: print(r)
