# glyphs.py CACHE LIST : for every private-use code drawn, the glyph in each covering font of its face: blank, glyph 0, the same outline in all or not; glyph-index records. Counts only.
from txt import *
from fonts import stream, entries, sfnt
from fontTools.ttLib import TTFont
from collections import Counter, defaultdict
import io, hashlib
L = open(sys.argv[2]).read().split('\n'); FT = {}; C = {}; pi = None
def K(*a, n=1):
    s = C.setdefault(a, [0, set(), set()]); s[0] += n; s[1].add((fi, pi)); s[2].add(fi)
def fonts_of(fi):
    if fi not in FT:
        r = stream(open(L[fi], 'rb').read()); FT[fi] = []
        for p, e, em, f in entries(r[2]) if r else ():
            t = TTFont(io.BytesIO(sfnt(f))); cm = next(x.cmap for x in t['cmap'].tables if x.platformID == 3); g = t['glyf']; o = t.getGlyphOrder()
            hs = {n: hashlib.md5(g[n].compile(g)).hexdigest() if g[n].numberOfContours else None for n in o}
            FT[fi].append(dict(face=em[40:104].decode('utf-16le').split('\0')[0], lf=em[12:40], cm=cm, hs=hs, o=o, adv={n: t['hmtx'].metrics[n] for n in o}, data=hashlib.md5(f).digest(), notdef=hs[o[0]], mac=next(x.cmap for x in t['cmap'].tables if x.platformID == 1)))
    return FT[fi]
for fi, pi, t, h, z in load(sys.argv[1]):
    R0 = fonts_of(fi)
    for x in text(zlib.decompress(z)):
        f = x[4]
        if not f or not x[1]: continue
        R = [y for y in R0 if y['face'] == f['face']]
        if x[3] & 16:
            K('glyph-index record', 'face embedded' if R else 'face not embedded, known face %s' % known(f['face']), 'charset', f['cs'])
            if R: K('glyph index in range and with an outline', all(all(c < len(y['o']) for c in x[1]) for y in R), sum(1 for c in x[1] if R[0]['hs'][R[0]['o'][c]]) >= len(x[1]) / 2, 'codes'), K('glyph dx = advance +-2', all(abs(d - R[0]['adv'][R[0]['o'][c]][0] * -f['h'] / 1000) < 2 for c, d in zip(x[1], x[2])))
            continue
        if not R or f['cs'] != 1: continue
        S = [y for y in R if y['lf'] == f['full'][:28]]; K('same-LOGFONT entries', min(3, len(S)))
        for c in x[1]:
            v = {y['hs'][y['cm'][c]] for y in R if c in y['cm']}
            K('code drawn', 'F020' if c == 0xf020 else 'other', 'outlines: all blank' if v == {None} else 'some blank' if None in v else 'same in all' if len(v) == 1 else 'differ')
            if c != 0xf020: K('code drawn, entries of the same LOGFONT', 'blank' if S and None in {y['hs'][y['cm'][c]] for y in S} else 'outline' if S else 'no such entry'); K('glyph is notdef outline', R[0]['hs'][R[0]['cm'][c]] == R[0]['notdef'])
            a = {y['adv'][y['cm'][c]] for y in R}; K('metrics agree between entries', len(a) == 1)
al = [(fi, y) for fi, R in FT.items() for y in R]; pi = None
for fi, R in FT.items():
    for f in {y['face'] for y in R}:
        q = [y for y in R if y['face'] == f]; K('entries of a face', len(q) if len(q) < 10 else '10+', 'distinct font data', min(10, len({y['data'] for y in q})), 'distinct LOGFONT heights', min(10, len({y['lf'][:4] for y in q})))
for fi, y in al: K('mac cmap = symbol cmap', all(y['mac'].get(c & 255) == n for c, n in y['cm'].items())); 
for a in sorted(C, key=str): print(C[a][0], len(C[a][1]), len(C[a][2]), '|', *a)
