"""Step 12: is there room for a hidden per-tile field? For every Y stream of a page that passes the exact end test
(lastnz.py) under the ydecode.py pickle given: the bits after the last nonzero's codeword to the end of the data
(must be the coder's zero padding if nothing else is stored there) and, for HP tiles, the pad bits between the LP's end
and the HP's byte boundary. usage: tailbits.py <mdi> <page> <ydecode pickle, SEGS=(256,) SEGALIGN=1>   (plain python3)"""
import sys, os, pickle
from collections import Counter
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import coder
from tiles import strip34720, bands, tiles
from simple import subs
d = strip34720(sys.argv[1], int(sys.argv[2])); B = bands(d); dec = pickle.load(open(sys.argv[3], 'rb'))
st = Counter(); tl_bits = Counter(); tail_nz = []; pad_nz = 0; npad_h = Counter()
for b, band in enumerate(B):
    if b >= len(dec): break
    for t, tile in enumerate(tiles(band)):
        if isinstance(tile, tuple) or t >= len(dec[b]) or dec[b][t] is None: continue
        s = subs(tile)
        if not s: continue
        c, data = s[0]; r = dec[b][t][0]; v, last = r[1], r[2]
        if v is None or last is None or c < 1: st['no decode'] += 1; continue
        nz = [i for i, x in enumerate(v) if x]
        if not nz or nz[-1] != c - 1 or last > 8 * len(data): st['fails end test'] += 1; continue
        st['pass'] += 1; nb = 8 * len(data) - last; tl_bits[nb] += 1
        bits = coder.Bits(data); bits.p = last; val = bits.read(nb) if nb else 0
        if val: tail_nz.append((b, t, nb, val))
        if c > 256:
            q = dict(coder.P); q['SEGS'] = (256,); q['SEGALIGN'] = 0; tr = []
            try: coder.decode(data + b'\0' * 4, 257, q, tr)
            except ValueError: continue
            p = tr[-1][1]; npad = -(-p // 8) * 8 - p; pb = coder.Bits(data); pb.p = p
            npad_h[npad] += 1; pad_nz += bool(npad and pb.read(npad))
print('Y streams', dict(st))
print('tail bits after the last codeword (count of streams by number of bits):', dict(sorted(tl_bits.items())))
print('streams with a nonzero tail:', len(tail_nz), 'of them with a tail <= 7 bits:', sum(1 for x in tail_nz if x[2] <= 7), 'shortest nonzero tail', min((x[2] for x in tail_nz), default=None))
print('HP tiles: LP->HP pad bits histogram', dict(sorted(npad_h.items())), 'with a nonzero pad', pad_nz)
