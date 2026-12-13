# usage: geometry.py pages.pkl . Counts only: boxes against the page, the lines and each other.
import sys, os, pickle, collections
sys.path.insert(0, os.path.dirname(os.path.abspath(sys.argv[0])))
import decode as D
N = lambda k: 'vector' if k == 34719 else 'raster'
def xf(m, b):
    """A box through the page matrix (dwords 11 to 16): x' = m11 x + m21 y + dx, y' = m12 x + m22 y + dy."""
    xs = []; ys = []
    for x, y in ((b[0], b[1]), (b[2], b[3])):
        xs.append(m[0] * x + m[2] * y + m[4]); ys.append(m[1] * x + m[3] * y + m[5])
    return (min(xs), min(ys), max(xs), max(ys))
if __name__ == '__main__':
    c = collections.Counter(); hy = collections.Counter(); asp = collections.Counter()
    for p in pickle.load(open(sys.argv[1], 'rb')):
        t = D.text(p['t679'])
        try: P = D.decode(p['x'], t)
        except D.Bad: continue
        if not P['W']: continue
        kd = N(p['kind']) ; m = P['matrix']; ident = m[:4] == (1, 0, 0, 1)
        B = [xf(m, b) for b in P['boxes']]
        ins = lambda b, e: b[0] >= -e and b[1] >= -e and b[2] <= p['w'] + e and b[3] <= p['h'] + e
        bad = sum(not ins(b, 1) for b in B)
        c[kd, 'id' if ident else 'matrix', 'pages with a word outside the page', bad > 0] += 1
        c[kd, 'words outside'] += bad; c[kd, 'words'] += len(B)
        if not ident: c[kd, 'words outside WITHOUT the matrix'] += sum(not ins(b, 1) for b in P['boxes']); c[kd, 'matrix words'] += len(B)
        c[kd, 'empty word boxes'] += sum(b[0] >= b[2] or b[1] >= b[3] for b in B)
        lay = D.layer(P, t); byline = collections.defaultdict(list)
        for (w, b, li), raw in zip(lay, P['boxes']): byline[li].append((w, b))
        c[kd, 'lines of the text with no word'] += P['L'] - len(byline)
        for li, ws in byline.items():
            L = P['lines'][li]; inside = all(b[0] >= L[0] and b[1] >= L[1] and b[2] <= L[2] and b[3] <= L[3] for _, b in ws)
            u = (min(b[0] for _, b in ws), min(b[1] for _, b in ws), max(b[2] for _, b in ws), max(b[3] for _, b in ws))
            c[kd, P['rot'], 'line box == union of its words', u == L] += 1
            c[kd, P['rot'], 'words inside line box', inside] += 1
            key = {0: lambda b: (b[0], b[2]), 180: lambda b: (-b[2], -b[0]), 90: lambda b: (b[1], b[3]), 270: lambda b: (-b[3], -b[1])}[P['rot']]
            for (w1, b1), (w2, b2) in zip(ws, ws[1:]):
                c[kd, P['rot'], 'next word starts after the previous ends', key(b2)[0] >= key(b1)[1] - 1] += 1
        for w, b in zip(P['words'], P['boxes']):
            if len(w) >= 6: asp[kd, P['rot'], 'wide' if b[2] - b[0] > b[3] - b[1] else 'tall'] += 1
        if P['tail']:
            cs = [0]
            for w in P['words']: cs.append(cs[-1] + len(w))
            for a in P['A']:
                i, j = a[0], a[1]
                if j >= P['W'] or i > j: hy['bad index'] += 1; continue
                u = [f(P['boxes'][k][q] for k in range(i, j + 1)) for q, f in enumerate((min, min, max, max))]
                hy['rect == union of words a..b', tuple(u) == a[2:6]] += 1
                hy['chars == a..b', (a[6] - cs[i], cs[j + 1] - 1 - a[7]) in ((0, 0), (0, 1), (0, -1)) ] += 1
                hy['words', min(j - i + 1, 4)] += 1
                hy['w16 col1 == index', all(P['w16'][k][1] == P['A'].index(a) for k in range(i, j + 1))] += 1
            w0 = [w[0] for w in P['w16']]
            fw = [P['cfont'][cs[k]] for k in range(P['W'])]
            hy['w16 col0 == font of first char', sum(a == b for a, b in zip(w0, fw)) == P['W']] += 1
    for d in (c, asp, hy):
        for a in sorted(d, key=str): print(a, d[a])
