# encoding.py CACHE LIST : the high bytes (mirror >= 0x7F) of each face. Rule tried: a font is Mac Roman if it draws a byte of {C9, D0-D5, DE, DF} and none of 80-9F; else Windows-1252.
# Also: pages whose 37679 is private-use, and the glyph-index page of an embedded font. Counts only.
from txt import *
from fonts import stream, entries, sfnt
from collections import Counter, defaultdict
from fontTools.ttLib import TTFont
import io
L = open(sys.argv[2]).read().split('\n'); B = defaultdict(Counter); P = defaultdict(lambda: defaultdict(set)); G = Counter(); ng = 0
MAC = {0xc9, 0xde, 0xdf, *range(0xd0, 0xd6)}
for fi, pi, t, h, z in load(sys.argv[1]):
    F = None
    for x in text(zlib.decompress(z)):
        f = x[4]
        if not f or x[0] != 84 or not x[1]: continue
        if f['cs'] == 1 and all(map(pua, x[1])) and not x[3] & 16:
            for c in x[1]:
                b = 0x120 - (c & 255)
                if 0x7f <= b < 0x100: B[fi, f['face']][b] += 1; P[fi, f['face']][b].add((fi, pi))
        elif x[3] & 16 and known(f['face']) is None:
            if F is None: r = stream(open(L[fi], 'rb').read()); F = {em[40:104].decode('utf-16le').split('\0')[0]: TTFont(io.BytesIO(sfnt(q))) for _, _, em, q in entries(r[2])}
            t2 = F[f['face']]; o = t2.getGlyphOrder(); rv = {n: c for c, n in next(y.cmap for y in t2['cmap'].tables if y.platformID == 3).items()}
            for g in x[1]: k = rv[o[g]] & 255; G[k if k == 32 else 0x120 - k] += 1
K = Counter()
for k, u in B.items():
    lo = any(0x80 <= b < 0xa0 for b in u); mc = any(b in MAC for b in u); ot = {b for b in u if b >= 0xa0 and b not in MAC}
    r = 'mac' if mc and not lo else 'cp1252'; K['face', r, 'bytes 80-9f', lo, 'mac-set', mc, 'other a0-ff', bool(ot), 'codes', 'few' if sum(u.values()) < 5 else 'many'] += 1; K['codes', r] += sum(u.values())
    for b, n in u.items():
        a = bytes([b]).decode('cp1252', 'replace'), bytes([b]).decode('mac_roman')
        K['codes by byte class', r, '80-9f' if b < 0xa0 else 'mac-set' if b in MAC else 'other', 'both encodings agree' if a[0] == a[1] else 'differ'] += n
        if lo and mc: K['mixed face byte', hex(b)] += n
for k in sorted(K, key=str): print(K[k], k)
n = sum(G.values()); print('glyph-index, embedded: codes', n, 'letters and digits', sum(v for k, v in G.items() if chr(k).isalnum() and k < 127), 'spaces', G[32], 'five commonest letters', [chr(k) for k, v in Counter({k: v for k, v in G.items() if chr(k).isalpha()}).most_common(5)], 'controls < 0x20', sum(v for k, v in G.items() if k < 32))
