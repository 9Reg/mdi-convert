# Coder track 3: the DC+LP length test (lpend.py's) on both pickles at once: 0x4cd36 (sample-mdi-34720-1 p0, split
# small-step / large-step by coder.P's DC decode, |d| >= 12) and 0xd567 Y (reference-34720-1 p0).
# Each variant argument: a python expression giving a dict of coder.P overrides ('' = coder.P).
# usage: lp3.py <probe dir> <s1b pkl> <ref pkl> <expr> ...      (as a module: run(q) -> (small, nsmall, large, nlarge, ref, nref))
import sys, pickle; sys.path.insert(0, sys.argv[1])
import coder
def load(p): return [(c, d, m, bs[0]) for c, d, m, bs in pickle.load(open(p, 'rb')) if len(bs) == 1]
A = load(sys.argv[2]); R = load(sys.argv[3])
def big(d, m):
    try: v, _ = coder.decode(d, m)
    except ValueError: return True
    return max(map(abs, v[1:]), default=0) >= 12
GA = [(big(d, m), d, m, b) for c, d, m, b in A]
def ok(d, m, b, q):
    try: coder.decode(d[:b], 16 * m, q); e = coder.LASTP
    except (ValueError, IndexError, ZeroDivisionError, OverflowError): return False
    return 8 * (b - 1) < e <= 8 * b and not any((d[i >> 3] >> (7 - (i & 7))) & 1 for i in range(e, 8 * b))
def run(q, ref=True):
    s = [0, 0, 0, 0]
    for g, d, m, b in GA: s[2 * g + 1] += 1; s[2 * g] += ok(d, m, b, q)
    r = sum(ok(d, m, b, q) for c, d, m, b in R) if ref else -1
    return s[0], s[1], s[2], s[3], r, len(R)
if __name__ == '__main__':
    for e in sys.argv[4:]:
        q = dict(coder.P); q.update(eval(e) if e else {})
        print('small %d/%d large %d/%d ref %d/%d | %s' % (run(q) + (e or '(coder.P)',)), flush=True)
