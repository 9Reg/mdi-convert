# match.py CACHE LIST : does every charset-1 private-use text record find its embedded font, its glyph and its advance? Counts only.
from txt import *
from fonts import stream, entries, sfnt, eot
from fontTools.ttLib import TTFont
from collections import Counter, defaultdict
import io
L = open(sys.argv[2]).read().split('\n'); C = {}
def K(*a):
    s = C.setdefault(a, [0, set(), set()]); s[0] += 1; s[1].add((fi, pi)); s[2].add(fi)
FT = {}; pi = None
def load_fonts(fi):
    if fi in FT: return FT[fi]
    r = stream(open(L[fi], 'rb').read()); R = []
    if r:
        for p, e, em, f in entries(r[2]):
            t = TTFont(io.BytesIO(sfnt(f))); cm = next(x.cmap for x in t['cmap'].tables if x.platformID == 3); g = t['glyf']; hm = t['hmtx'].metrics
            R.append(dict(lf=em[12:104], face=em[40:104].decode('utf-16le').split('\0')[0], h=struct.unpack_from('<5i', em, 12), cm=cm, adv={c: hm[n][0] for c, n in cm.items()}, blank={c for c, n in cm.items() if g[n].numberOfContours == 0}, asc=t['hhea'].ascent, wasc=t['OS/2'].usWinAscent, post=t['post'].formatType, n=len(t.getGlyphOrder()), sz=len(f)))
    FT[fi] = R; return R
for fi, pi, t, h, z in load(sys.argv[1]):
    for x in text(zlib.decompress(z)):
        f = x[4]
        if not (f and x[1] and x[0] == 84 and f['cs'] == 1 and all(map(pua, x[1]))):
            if f and x[1] and any(y['face'] == f['face'] for y in load_fonts(fi)): K('other text in an embedded face', x[0], 'charset', f['cs'], 'glyph' if x[3] & 16 else 'codes')
            continue
        R = [y for y in load_fonts(fi) if y['face'] == f['face']]
        cov = [y for y in R if all(c in y['cm'] for c in x[1])]
        K('entries with the face', min(len(R), 4)); K('record covered by', 'every one' if len(cov) == len(R) and R else 'some' if cov else 'none')
        # LOGFONT equal in full
        K('an entry has the same LOGFONT (height too)', any(y['lf'][:28] == f['full'][:28] for y in R), 'weight, italic', f['wt'], f['it'])
        if not cov: continue
        y = cov[0]; hgt = -f['h']
        if len(cov) > 1: K('covering entries agree on advances', all(v['adv'][c] == y['adv'][c] for v in cov for c in x[1]))
        K('ink: record all blank' if all(c in y['blank'] for c in x[1]) else 'ink: has outlines')
        if not f['w']:
            for c, d in zip(x[1], x[2]): K('advance: |dx - round(adv*h/1000)|', min(9, abs(d - round(y['adv'][c] * hgt / 1000))))
        else: K('LOGFONT width not 0')
for a in sorted(C, key=str): print(C[a][0], len(C[a][1]), len(C[a][2]), '|', *a)
al = [y for R in FT.values() for y in R]; print('fonts', len(al), 'glyphs', sum(y['n'] for y in al), 'post formats', Counter(y['post'] for y in al), 'blank mapped codes', sum(len(y['blank']) for y in al), 'of', sum(len(y['cm']) for y in al), 'ascents differ', sum(y['asc'] != y['wasc'] for y in al))
