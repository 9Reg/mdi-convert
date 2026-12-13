"""Coder track 4: strict end test on every 34720 substream of every page (Y, C1, C2; full and edge tiles). Layout: m DCs
(Y: TW / 16 on full tiles, ceil(w / 16) rounded up to even on edge tiles; chroma: half of Y's m), 16 m DC+LP symbols, then
the HP as a fresh byte-aligned stream. Pass: the decode ends inside the data, less than 8 bits before its end, every bit
after it is 0, and (count > m) the last nonzero is at count - 1; DC-only (count <= m): the count symbols end the same
way and the last DC (their sum: they are DPCM) is nonzero, i.e. count = last nonzero DC + 1 (the DCs after it are 0).
Streams are cached by content. Env CARGS: coder.P overrides as a dict expression.
Env PERPAGE=1 prints a row per page. usage: allend.py <mdi> ...   (plain python3)"""
import sys, os, struct, hashlib
from collections import Counter
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import coder
from mdiwalk import pages
from tiles import bands, tiles
from simple import subs
from edgefit import mbcount
Q0 = dict(coder.P); Q0.update(eval(os.environ.get('CARGS', '{}')))
CACHE = {}
def why(data, c, m):
    key = (c, m, data)
    if len(data) < 64 and key in CACHE: return CACHE[key]
    q = dict(Q0); q['SEGS'] = (16 * m,); q['SEGALIGN'] = 1
    r = 'ok'
    try: v, last = coder.decode(data, c, q); e = coder.LASTP
    except ValueError as ex: r = 'err ' + str(ex)
    else:
        nz = [i for i, x in enumerate(v) if x]
        if c > m and (not nz or nz[-1] != c - 1): r = 'last'
        elif c <= m and not sum(v): r = 'dc0'      # DC-only: the last coded DC (sum of the DPCM symbols) must be nonzero
        elif not 0 <= len(data) * 8 - e < 8: r = 'len'
        elif any((data[i >> 3] >> (7 - (i & 7))) & 1 for i in range(e, len(data) * 8)): r = 'tail'
    if len(data) < 64: CACHE[key] = r
    return r
if __name__ == '__main__':
    TOT = Counter()
    for path in sys.argv[1:]:
        nm = os.path.basename(path); R = Counter()
        for pg in pages(path):
            if pg['tags'].get(259, [0])[0] != 34720 or not pg['strips']: continue
            o, l = pg['strips'][0]; d = pg['data'][o:o + l]
            if len(d) < 86 or d[:8] != b'PTC+MSHM': R['nomagic'] += 1; continue
            h = struct.unpack_from('<I', d, 48)[0]
            H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
            for b in bands(d):
                tl = tiles(b); nt = len(tl)
                for ti, t in enumerate(tl):
                    w = W - TW * (nt - 1) if ti == nt - 1 else TW
                    if isinstance(t, tuple): R['badtile'] += 1; continue
                    s = subs(t)
                    if not s: R['badsubs'] += 1; continue
                    m = mbcount(w, TW) if ti == nt - 1 else TW // 16
                    for ci, (c, x) in enumerate(s):
                        mm = m // 2 if ci else m
                        if c == 0: kind = 'empty'; r = 'ok' if not len(x) else 'len'
                        else:
                            kind = 'dc' if c <= mm else 'lp' if c <= 16 * mm else 'hp'; r = why(x, c, mm)
                        R[(hex(h), TW, 'YUV'[ci], 'edge' if ti == nt - 1 else 'full', kind, r)] += 1
        for k in R: TOT[k] += R[k]
        keys = sorted({k[:5] for k in R if isinstance(k, tuple)})
        for k in keys:
            n = {x[5]: R[x] for x in R if isinstance(x, tuple) and x[:5] == k}
            print(nm, *k, '%d/%d' % (n.get('ok', 0), sum(n.values())), {a: b for a, b in n.items() if a != 'ok'} or '')
        print(nm, {k: v for k, v in R.items() if isinstance(k, str)} or '', flush=True)
