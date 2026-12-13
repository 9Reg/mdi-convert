# survey.py CACHE : the fonts and codes of every text record; private-use records by font charset, face class, size. Counts only.
from txt import *
from collections import Counter
C = {}
def K(*a):
    s = C.setdefault(a, [0, set(), set()]); s[0] += 1; s[1].add((fi, pi)); s[2].add(fi)
for fi, pi, t, h, z in load(sys.argv[1]):
    e = zlib.decompress(z)
    for ty, c, dx, opt, f, gm, x, y, al, p, col in text(e):
        gi = bool(opt & 16); u = [pua(k) for k in c]; kind = 'none' if not c else 'glyph' if gi else 'all pua' if all(u) else 'mixed' if any(u) else 'plain'
        fc = 'stock' if f is None else known(f['face']) or ('sym-other' if f['cs'] == 2 else 'other')
        K('rec', ty, kind, 'charset', None if f is None else f['cs'])
        if kind in ('all pua', 'mixed', 'glyph') : K('pua/glyph', kind, 'face', fc, 'cs', f and f['cs'])
        else: K('plain face', fc)
        if kind == 'all pua':
            if f['cs'] == 1:
                for k in ('h','w','esc','ori','wt','it','ul','so','op','cp','q','pf'): K('cs1 pua LOGFONT', k, f[k] if k != 'h' else ('neg' if f[k] < 0 else 'pos'))
                K('cs1 face length', len(f['face'])); K('cs1 face empty', f['face'] == '')
                K('cs1 dx present', dx is not None and len(dx) == len(c)); K('cs1 options', hex(opt)); K('cs1 gm', gm[0]); K('cs1 align', al)
                K('cs1 record length 1' if len(c) == 1 else 'cs1 record length >1')
                K('cs1 elf size', len(f['full']))
for a in sorted(C, key=str): print(C[a][0], len(C[a][1]), len(C[a][2]), '|', *a)
