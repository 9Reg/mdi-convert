"""Proof that census.c's 34720 decode equals probes/ptc-34720/coder.py (the reference): on every nonempty substream of every
34720 page of the given files, the C program (census 34720 dump) and coder.decode (its defaults, SEGS = (16 m,), SEGALIGN 1) give
the same values (FNV-1a 64 over the values as signed 64-bit) and the same end bit, or both refuse (overrun / unary).
usage: equal.py <census binary> <mdi> ...    (python3 -I; several files at once in a process pool, J=6 or env J)"""
import sys, os, struct, subprocess
from multiprocessing import Pool
HERE = os.path.dirname(os.path.abspath(__file__)); PTC = os.path.join(HERE, '..', 'ptc-34720')
def fnv(v):
    h = 1469598103934665603
    for x in v:
        x &= (1 << 64) - 1
        for j in range(8): h = ((h ^ ((x >> (8 * j)) & 255)) * 1099511628211) & ((1 << 64) - 1)
    return h
def one(arg):
    binary, path = arg
    sys.path.insert(0, PTC)
    import coder
    from mdiwalk import pages
    from tiles import bands, tiles
    from simple import subs
    n = same = bad = 0; ex = []
    for pg in pages(path):
        if pg['tags'].get(259, [0])[0] != 34720 or not pg['strips']: continue
        o, l = pg['strips'][0]; d = pg['data'][o:o + l]
        if len(d) < 86 or d[:8] != b'PTC+MSHM': continue
        H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
        want = []
        for b, bd in enumerate(bands(d)):
            tl = tiles(bd)
            for ti, t in enumerate(tl):
                s = None if isinstance(t, tuple) else subs(t)
                if not s: continue
                edge = ti == len(tl) - 1; w = W - TW * (len(tl) - 1)
                m = min(TW // 16, (-(-w // 16) + 1) // 2 * 2) if edge else TW // 16
                for ci, (c, x) in enumerate(s):
                    if c: want.append((b, ti, ci, c, m // 2 if ci else m, x))
        out = subprocess.run([binary, '34720', 'dump'], input=d, capture_output=True).stdout.decode().splitlines()
        got = [l.split() for l in out if l.startswith('S ')]
        if len(got) != len(want): bad += 1; ex.append('count of streams differs %d vs %d' % (len(got), len(want))); continue
        cache = {}
        for g, (b, ti, ci, c, m, x) in zip(got, want):
            n += 1; key = (c, m, x)
            if key not in cache:
                q = dict(coder.P); q['SEGS'] = (16 * m,); q['SEGALIGN'] = 1
                try: v, _ = coder.decode(x, c, q); cache[key] = ('ok', coder.LASTP, fnv(v))
                except ValueError: cache[key] = ('err', -1, 0)
            st, e, h = cache[key]
            gs = (g[7], int(g[6]), int(g[8], 16) if g[7] == 'ok' else 0)
            if gs[0] == 'err' and st == 'err' or gs == (st, e, h) and tuple(map(int, g[1:6])) == (b, ti, ci, c, m): same += 1
            else: bad += 1; ex.append('band %d tile %d comp %d count %d m %d: C %s, coder.py %s' % (b, ti, ci, c, m, gs, (st, e, h)))
    return n, same, bad, ex[:3]
if __name__ == '__main__':
    binary = sys.argv[1]; files = sys.argv[2:]
    with Pool(int(os.environ.get('J', '6'))) as p:
        tot = [0, 0, 0]
        for f, (n, same, bad, ex) in zip(files, p.imap(one, [(binary, f) for f in files])):
            tot[0] += n; tot[1] += same; tot[2] += bad
            print('file %d: %d substreams, same %d, different %d %s' % (files.index(f), n, same, bad, ex if bad else ''), flush=True)
    print('TOTAL: %d substreams, same %d, different %d' % tuple(tot))
