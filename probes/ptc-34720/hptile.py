"""Step 12: per-tile features of the Y stream that a per-tile HP quantiser could hide in or show through, for tiles
named on the command line (b<band>t<tile>, as dqfit.py PERTILE prints them). Per tile: Y count, HP count, LP end bit,
pad bits to the byte boundary and their value, HP start byte, data bytes after the HP's last nonzero bit, the HP's
first 4 bytes, number of HP nonzeros, share with |v| = 1, mean and max |v|, nonzeros per HP group, and the C1/C2
counts. usage: hptile.py <mdi> <page> <pickle from ydecode.py SEGS=(256,) SEGALIGN=1> b189t1,b7t1,...   (plain python3)"""
import sys, os, pickle
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import coder
from tiles import strip34720, bands, tiles
from simple import subs
GS = [(0, 3), (768, 4), (1792, 5), (3072, 3)]
d = strip34720(sys.argv[1], int(sys.argv[2])); B = bands(d); dec = pickle.load(open(sys.argv[3], 'rb'))
want = [tuple(int(x) for x in w[1:].split('t')) for w in sys.argv[4].split(',')]
for b, t in want:
    if not (0 <= b < len(B)) or not (0 <= b < len(dec)): print('b%d t%d: no band' % (b, t)); continue
    tl = tiles(B[b])
    if not (0 <= t < len(tl)) or isinstance(tl[t], tuple) or t >= len(dec[b]) or dec[b][t] is None: print('b%d t%d: no tile' % (b, t)); continue
    s = subs(tl[t]); r = dec[b][t]
    if not s or r[0][1] is None: print('b%d t%d: no decode' % (b, t)); continue
    c, data = s[0]; v = r[0][1]; last = r[0][2]
    q = dict(coder.P); q['SEGS'] = (256,); q['SEGALIGN'] = 0; tr = []
    try: coder.decode(data + b"\0" * 4, 257, q, tr); p = tr[-1][1] if tr else None
    except ValueError: p = None
    if c <= 256 or p is None or p > 8 * len(data): print('b%d t%d: count %d (no HP)' % (b, t, c)); continue
    base = -(-p // 8); npad = base * 8 - p; pb = coder.Bits(data); pb.p = p; pv = pb.read(npad) if npad else 0
    hv = list(v[256:]); nz = [x for x in hv if x]
    per = [sum(1 for k in range(st, min(len(hv), st + sz * 256)) if hv[k]) for st, sz in GS]
    print('b%d t%d count %d hp %d lp_end %d pad %d=%d hp_byte %d tail_bits %d head %s nz %d one %.2f mean %.2f max %d groups %s c1 %d c2 %d bytes %d' % (
        b, t, c, c - 256, p, npad, pv, base, 8 * len(data) - (last or 0), data[base:base + 4].hex(), len(nz),
        sum(1 for x in nz if abs(x) == 1) / max(1, len(nz)), sum(abs(x) for x in nz) / max(1, len(nz)), max((abs(x) for x in nz), default=0),
        per, s[1][0], s[2][0], len(data)), flush=True)
