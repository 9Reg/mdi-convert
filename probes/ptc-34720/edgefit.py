"""Coder track 1: the end test on each band's last (right-edge) tile, whose width w = W - TW x (tiles - 1) < TW.
MB count of the edge tile: env MBR = 'even' (ceil(w / 16) rounded up to even, default), 'ceil' (ceil(w / 16)), 'full'
(TW / 16), or an int. The DC+LP band is 16 m symbols, the HP a fresh byte-aligned stream from there (SEGS=(16 m,)
SEGALIGN=1, as on full tiles). Pass: count == m (DC-only: count is the DC count, the last nonzero may sit anywhere)
-> the m symbols decode and end inside the data; else the last nonzero is at count - 1 (lastnz.py). Each variant: one
argument of coder.P overrides (k=v). Env FULL=1 runs the same test on the full tiles instead (m = TW / 16). Env BIG=1 keeps only tiles whose
DC (decoded with coder.P) has a DPCM step |d| >= 12 after the first, BIG=-1 only the others. Coder track 2: env COMP
(0 Y default, 1 C1, 2 C2) picks the substream; env MBC sets the full-tile DC count (default TW / 16; MBR applies to Y only).
usage: edgefit.py <mdi> <pages|all> <variant> ...   (plain python3)"""
import sys, os, ast, struct
from collections import Counter
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import coder
from mdiwalk import pages
from tiles import bands, tiles
from simple import subs
MBR = os.environ.get('MBR', 'even'); FULL = int(os.environ.get('FULL', '0')); BIG = int(os.environ.get('BIG', '0'))
COMP = int(os.environ.get('COMP', '0')); MBC = int(os.environ.get('MBC', '0'))
def mbcount(w, tw):
    c = -(-w // 16)
    if MBR == 'even': return min(tw // 16, c + (c & 1))
    if MBR == 'ceil': return c
    if MBR == 'full': return tw // 16
    return int(MBR)
def edge_tiles(path, want):
    E = []
    for pg in pages(path):
        if want != 'all' and pg['index'] not in [int(x) for x in want.split(',')]: continue
        if pg['tags'].get(259, [0])[0] != 34720 or not pg['strips']: continue
        o, l = pg['strips'][0]; d = pg['data'][o:o + l]
        if len(d) < 86 or d[:8] != b'PTC+MSHM': continue
        H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
        if not 16 <= TW <= 4096 or TW % 16: continue
        for b in bands(d):
            tl = tiles(b); nt = len(tl)
            for ti, t in enumerate(tl):
                if isinstance(t, tuple) or (ti == nt - 1) == bool(FULL): continue
                w = W - TW * (nt - 1) if ti == nt - 1 else TW
                if not 0 < w <= TW: continue
                s = subs(t); s = [s[COMP]] if s and len(s) > COMP else None
                mf = MBC or TW // 16
                if s and BIG:
                    try: v, _ = coder.decode(s[0][1], min(s[0][0], mf))
                    except ValueError: continue
                    if (max(map(abs, v[1:]), default=0) >= 12) != (BIG > 0): continue
                if s: E.append((s[0][0], s[0][1], mbcount(w, TW) if ti == nt - 1 and not MBC else mf, pg['index']))
    return E
def passes(data, c, m, q):
    q = dict(q); q.setdefault('SEGS', (16 * m,)); q.setdefault('SEGALIGN', 1)
    try: v, last = coder.decode(data, c, q)
    except ValueError: return False
    if last > len(data) * 8: return False
    if c <= m: return True
    nz = [i for i, x in enumerate(v) if x]
    return bool(nz) and nz[-1] == c - 1
def parse(line):
    q = dict(coder.P)
    for a in line.split():
        k, v = a.split('=', 1); q[k] = v if k in ('KRMODE', 'SEGRST') else ast.literal_eval(v)
    return q
if __name__ == '__main__':
    E = edge_tiles(sys.argv[1], sys.argv[2])
    print('tiles', len(E), 'MB counts', dict(Counter(m for _, _, m, _ in E)), 'MBR', MBR, 'FULL', FULL, flush=True)
    for line in sys.argv[3:]:
        q = parse(line); ok = Counter(); n = Counter()
        for c, data, m, _ in E:
            bk = 'dc' if c <= m else 'lp' if c <= 16 * m else 'hp'; n[bk] += 1; ok[bk] += passes(data, c, m, q)
        print('%5d / %d | %s | %s' % (sum(ok.values()), len(E), ' '.join('%s %d/%d' % (b, ok[b], n[b]) for b in ('dc', 'lp', 'hp')), line or '(coder.P)'), flush=True)
