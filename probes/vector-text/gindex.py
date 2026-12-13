# gindex.py CACHE VECTORLIST ALLLIST : the glyph-index records: advances against the font's (embedded, or the local Tahoma), letters through the cmap backwards, against 37679. Numbers only.
from ink import V, A, ix
from txt import *
from fonts import stream, entries, sfnt
from fontTools.ttLib import TTFont
from collections import Counter
import io
C = Counter()
for fi, pi, t, h, z in load(sys.argv[1]):
    T = [x for x in text(zlib.decompress(z)) if x[3] & 16 and x[1]]
    if not T: continue
    d = open(V[fi], 'rb').read(); r = stream(d); F = {em[40:104].decode('utf-16le').split('\0')[0]: TTFont(io.BytesIO(sfnt(f))) for _, _, em, f in entries(r[2])} if r else {}
    out = []
    for x in T:
        f = x[4]; em = f['face'] in F; tt = F[f['face']] if em else TTFont('/System/Library/Fonts/Supplemental/' + known(f['face']) + (' Bold' if f['wt'] >= 600 else '') + '.ttf')
        o = tt.getGlyphOrder(); up = tt['head'].unitsPerEm; cm = next(y.cmap for y in tt['cmap'].tables if y.platformID == 3); rv = {}
        for c, n in cm.items(): rv.setdefault(n, c)
        C[em, 'LOGFONT w 0', f['w'] == 0, 'h neg', f['h'] < 0, 'dx array', bool(x[2]), 'options', hex(x[3])] += 1
        for c, dx in zip(x[1], x[2]):
            C[em, 'in range', c < len(o)] += 1
            if c < len(o):
                C[em, 'mapped by the cmap', o[c] in rv] += 1; C[em, '|dx - advance| <= 1', abs(dx - tt['hmtx'].metrics[o[c]][0] * -f['h'] / up) <= 1.5] += 1; C[em, 'code range', rv.get(o[c], 0) >> 8] += 1
                if o[c] in rv: k = rv[o[c]]; out.append((0x120 - (k & 255) if k & 255 != 32 else 32) if em else k)
    if 37679 in t:
        a, l = t[37679]; s = d[a + 6:a + l].rstrip(b'\0').decode('utf-8'); w = Counter(ch for ch in s if ch > ' '); g = Counter(chr(c) for c in out if c > 32); rest = Counter()
        C['file', ix[V[fi]], 'letters', sum(g.values()), 'of them in 37679 (%)', int(100 * sum((g & w).values()) / max(1, sum(g.values())))] += 1
        C['file', ix[V[fi]], '37679 has pua', any(pua(ord(ch)) for ch in s)] += 1
for k in sorted(C, key=str): print(C[k], k)
