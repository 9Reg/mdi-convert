"""Step 9: fit the HP coder rule on HP tiles whose LP is surely right. For each Y substream with count > 256: decode
DC+LP (256 symbols, coder.P) alone; the pad bits from the LP's last bit to the next byte boundary must be all 0 and
at least MINPAD (env, default 3), else the tile is skipped. HP = the bytes from that boundary, decoded as a fresh
stream of count - 256 symbols with coder.P + the variant's overrides; pass = the exact end test (lastnz.py).
Variant overrides apply to the HP decode only; env WHOLE=1 decodes the whole stream instead (give SEGS=(256,) SEGALIGN=1). Env NOEDGE=1 skips each band's last tile (step 10). usage: hpfit.py <mdi> <pages|all> <variant> ...   (plain python3)"""
import sys, os, ast
from collections import Counter
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import coder
from mdiwalk import pages
from tiles import bands, tiles
from simple import subs
MINPAD = int(os.environ.get('MINPAD', '3'))
LZMIN = int(os.environ.get('LZMIN', '0'))    # keep only HP streams with at least this many leading 0 bits
WHOLE = int(os.environ.get('WHOLE', '0'))      # 1: keep the whole stream and decode all count symbols (variant must give SEGS)
NOEDGE = int(os.environ.get('NOEDGE', '0'))    # step 10: 1 = skip each band's last tile (the right page edge: fewer MBs)
def _pos(data):
    q = dict(coder.P); q['SEGS'] = (256,); q['SEGALIGN'] = 0; tr = []
    try: coder.decode(data + b'\0' * 4, 257, q, tr)
    except ValueError: return None
    return tr[-1][1]                         # symbol 256 is the first of the second segment: starts at the LP end
def hp_tiles(path, want):
    H = []; skipped = Counter()
    for pg in pages(path):
        if want != 'all' and pg['index'] not in [int(x) for x in want.split(',')]: continue
        for o, l in pg['strips'][:1]:
            d = pg['data'][o:o + l]
            if d[:8] != b'PTC+MSHM': continue
            for b in bands(d):
                tl = tiles(b)
                for ti, t in enumerate(tl):
                    if isinstance(t, tuple) or (NOEDGE and ti == len(tl) - 1): continue
                    s = subs(t)
                    if not s or s[0][0] <= 256: continue
                    c, data = s[0]
                    p = _pos(data)
                    if p is None or p > len(data) * 8: skipped['lp error'] += 1; continue
                    base = -(-p // 8); npad = base * 8 - p
                    pad = coder.Bits(data); pad.p = p; pv = pad.read(npad)
                    if npad < MINPAD or pv: skipped['pad'] += 1; continue
                    hb = ''.join('{:08b}'.format(x) for x in data[base:base + 4])
                    if len(hb) - len(hb.lstrip('0')) < LZMIN: skipped['lead'] += 1; continue
                    H.append((c, data if WHOLE else data[base:], pg['index']))
    return H, skipped
def passes(data, c, q):
    try: v, last = coder.decode(data, c, q)
    except ValueError: return False
    nz = [i for i, x in enumerate(v) if x]
    return bool(nz) and nz[-1] == c - 1 and last <= len(data) * 8
def parse(line):
    q = dict(coder.P)
    for a in line.split():
        k, v = a.split('=', 1); q[k] = v if k in ('KRMODE', 'SEGRST') else ast.literal_eval(v)
    return q
if __name__ == '__main__':
    H, sk = hp_tiles(sys.argv[1], sys.argv[2])
    print('HP tiles kept', len(H), 'skipped', dict(sk), 'MINPAD', MINPAD, flush=True)
    for line in sys.argv[3:]:
        q = parse(line); ok = Counter(); n = Counter()
        for c, data, _ in H:
            cc = c if WHOLE else c - 256
            bk = (c - 256).bit_length(); n[bk] += 1; ok[bk] += passes(data, cc, q)
        print('%5d / %d | %s | %s' % (sum(ok.values()), len(H), ' '.join('b%d %d/%d' % (b, ok[b], n[b]) for b in sorted(n)), line or '(coder.P)'), flush=True)
