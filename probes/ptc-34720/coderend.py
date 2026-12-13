"""Self-consistency of coder.P on every substream of every 34720 page: decode `count` symbols; a substream
passes when the decode raises nothing, the last nonzero symbol ends inside the data and the data's last 1 bit
lies inside that symbol (so every later bit is 0), and fewer than 16 bits follow it. Counted by page and by
count bucket; no names, no pixel data. Runs anywhere the MDI files are (default dir /m).
usage: coderend.py [dir] [file filter substring] [P overrides k=v ...]   e.g. SEGS=(256,) SEGDC=0 SEGRST=k COMP=0"""
import sys, os, glob, struct, ast
from collections import Counter
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mdiwalk import pages
from tiles import bands, tiles
from simple import subs
import coder
D = sys.argv[1] if len(sys.argv) > 1 else '/m'; F = sys.argv[2] if len(sys.argv) > 2 else ''
q = dict(coder.P); COMP = None   # COMP=0: Y substreams only; 1 or 2: one chroma component
for a in sys.argv[3:]:
    k, v = a.split('=', 1)
    if k == 'COMP': COMP = int(v); continue
    q[k] = v if k in ('KRMODE', 'SEGRST') else ast.literal_eval(v)   # ints and tuples (SEGS=(256,))
def check(data, c):
    try: v, last = coder.decode(data, c, q)
    except ValueError: return 'error'
    n = len(data) * 8
    if not any(v): return 'ok' if not any(data) else 'junk'
    if last > n: return 'overrun'
    tail = int.from_bytes(data, 'big') & ((1 << (n - last)) - 1) if n > last else 0
    if tail: return 'junk'
    return 'ok' if n - last < 16 else 'slack'
tot = Counter(); byc = Counter(); badc = Counter()
for p in sorted(glob.glob(os.path.join(D, '*.mdi'))):
    if F not in os.path.basename(p): continue
    for pg in pages(p):
        for o, l in pg['strips'][:1]:
            d = pg['data'][o:o + l]
            if d[:8] != b'PTC+MSHM': continue
            q48 = struct.unpack_from('<I', d, 48)[0]; res = Counter()
            for b in bands(d):
                for t in tiles(b):
                    if isinstance(t, tuple): continue
                    s = subs(t)
                    if s is None: res['parse'] += 1; continue
                    for ci, (c, data) in enumerate(s):
                        if c == 0 or (COMP is not None and ci != COMP): continue
                        r = check(data, c); res[r] += 1; tot[r] += 1
                        bk = min(c.bit_length(), 14); byc[bk] += 1
                        if r != 'ok': badc[bk] += 1
            print('%s p%d q48 %#x' % (os.path.basename(p), pg['index'], q48), dict(res), flush=True)
print('total', dict(tot))
print('fail rate by count bucket (count < 2^b):', ' '.join('b%d %d/%d' % (b, badc[b], byc[b]) for b in sorted(byc)))
