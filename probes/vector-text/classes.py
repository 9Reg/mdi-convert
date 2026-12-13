# classes.py CACHE VECTORLIST ALLLIST : the other text classes. Counts only.
from txt import *
from fonts import stream, entries
from collections import Counter, defaultdict
V = open(sys.argv[2]).read().split('\n'); A = open(sys.argv[3]).read().split('\n'); ix = {p: i for i, p in enumerate(A) if p}; C = {}; EF = {}
def K(*a, n=1):
    s = C.setdefault(a, [0, set(), set()]); s[0] += n; s[1].add((fi, pi)); s[2].add(fi)
for i, p in enumerate(A):
    if p:
        try: r = stream(open(p, 'rb').read())
        except Exception: r = None
        if r: EF[i] = {em[40:104].decode('utf-16le').split('\0')[0] for _, _, em, _ in entries(r[2])}
used = defaultdict(set)
for fi, pi, t, h, z in load(sys.argv[1]):
    n = ix[V[fi]]
    for x in text(zlib.decompress(z)):
        f = x[4]
        if not x[1]: continue
        fc = 'stock' if f is None else known(f['face']) or ('embedded' if f['face'] in EF.get(n, ()) else 'other')
        if f and f['face'] in EF.get(n, ()): used[n].add(f['face'])
        if f and f['cs'] == 2 and x[0] == 84: K('charset 2', fc, 'all pua' if all(map(pua, x[1])) else 'other', 'low bytes 21-7e', all(0x21 <= c & 255 < 0x7f or c & 255 == 32 for c in x[1])); [K('cs2 code', fc, hex(c & 255)) for c in x[1]]
        if x[3] & 16: K('glyph index', 'type', x[0], fc, 'charset', f and f['cs'], 'codes', len(x[1]), 'file', n)
        if x[0] == 108 and len(x[1]) > 1: K('small no advances', fc, 'align', x[8], 'charset', f and f['cs']); K('small no advances: file', n)
        if not x[3] & 16 and not any(map(pua, x[1])): K('plain', 'advances' if x[2] else 'one code' if len(x[1]) == 1 else 'no advances', 'align', x[8], fc if fc in ('other', 'stock', 'embedded') else 'known face')
print('files with fonts', sorted(EF)); print('fonts never used', {n: len(EF[n] - used[n]) for n in EF if EF[n] - used[n]})
for a in sorted(C, key=str): print(C[a][0], len(C[a][1]), len(C[a][2]), '|', *a)
