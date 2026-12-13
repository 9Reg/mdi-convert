# widths.py CACHE OUT : advance of each private-use code over the font height, against standard fonts' widths of the letter the mirror rule gives
# (and, as controls, of the same letters shuffled, and of three other rules). Per face; faces are numbered, never named.
from txt import *
from collections import Counter, defaultdict
from fontTools.ttLib import TTFont
import numpy as np, random
S = '/System/Library/Fonts/Supplemental/'; FN = {}
for b, l in (('Arial', 4), ('Times New Roman', 4), ('Courier New', 4), ('Verdana', 4), ('Tahoma', 2), ('Georgia', 4), ('Trebuchet MS', 4), ('Arial Narrow', 4), ('Arial Black', 1)):
    for s in ('', ' Bold', ' Italic', ' Bold Italic')[:l]:
        p = S + b + s + '.ttf'
        if os.path.exists(p):
            f = TTFont(p); cm = f.getBestCmap(); u = f['head'].unitsPerEm; m = f['hmtx']; FN[b + s] = {k: m[v][0] / u for k, v in cm.items() if k < 0x2200 or 0xfb00 <= k <= 0xfb02}
for p, b in (('/System/Library/Fonts/Helvetica.ttc', 'Helvetica'),):
    pass
mir = lambda c: 32 if c & 255 == 32 else 0x120 - (c & 255)
def uni(b, enc):
    try: return ord(bytes([b]).decode(enc))
    except UnicodeDecodeError: return None
def wcorr(w):  # correlation weighted by the number of uses (a code used once may carry a tracking or kerning gap)
    x, y, n = w.T; mx = (x * n).sum() / n.sum(); my = (y * n).sum() / n.sum(); vx = (n * (x - mx) ** 2).sum(); vy = (n * (y - my) ** 2).sum()
    return (n * (x - mx) * (y - my)).sum() / (vx * vy) ** .5 if vx > 1e-9 * n.sum() and vy > 1e-9 * n.sum() else 0
def fit(W, cnt, f, enc='cp1252', perm=None):
    q = [(W[c], f.get(uni((perm or mir)(c), enc)), cnt[c]) for c in W]
    q = [x for x in q if x[1]]
    if len(q) < 6: return None
    w = np.array(q); s = (w[:, 0] * w[:, 1] * w[:, 2]).sum() / (w[:, 1] ** 2 * w[:, 2]).sum()
    r = np.abs(w[:, 0] - s * w[:, 1]); return (r * w[:, 2]).sum() / w[:, 2].sum(), s, len(q), wcorr(w)
G = defaultdict(lambda: defaultdict(Counter)); PG = defaultdict(set); HT = Counter()
if __name__ == '__main__':
    for fi, pi, t, h, z in load(sys.argv[1]):
        for x in text(zlib.decompress(z)):
            f = x[4]
            if x[0] == 84 and f and f['cs'] == 1 and x[1] and all(map(pua, x[1])):
                PG[fi, f['face']].add((fi, pi)); HT[-f['h'] >= 40] += 1
                if f['w']: continue
                # the last advance of a record is not kept: it is measured against nothing
                for c, d in list(zip(x[1], x[2]))[:-1]: G[fi, f['face']][c & 255][round(d / -f['h'], 3)] += 1
    out = open(sys.argv[2], 'w'); R = []; random.seed(1)
    med = lambda C: float(np.median(np.repeat(list(C), list(C.values()))))
    for i, (k, g) in enumerate(sorted(G.items(), key=lambda q: -sum(sum(v.values()) for v in q[1].values()))):
        W = {c: med(v) for c, v in g.items() if c != 32}; cnt = {c: min(200, sum(g[c].values())) for c in W}
        if len(W) < 8: out.write('face %d file %d too few codes %d\n' % (i, k[0], len(W))); continue
        best = min(((fit(W, cnt, f), n) for n, f in FN.items() if fit(W, cnt, f)), key=lambda q: -q[0][3])
        vw = np.repeat(list(W.values()), [cnt[c] for c in W]); mono = np.quantile(vw, .9) - np.quantile(vw, .1) < .02; cs = list(W); sh = cs[:]; random.shuffle(sh); pm = dict(zip(cs, sh)); ctl = max(fit(W, cnt, f, perm=lambda c: mir(pm[c]))[3] for f in FN.values() if fit(W, cnt, f, perm=lambda c: mir(pm[c])))
        alt = []
        for rl in (lambda c: c & 255, lambda c: (c & 255) ^ 0xde, lambda c: 255 - (c & 255)):
            q = [fit(W, cnt, f, perm=rl) for f in FN.values()]; q = [x[3] for x in q if x]; alt.append(round(max(q), 2) if q else None)
        tot = sum(sum(v.values()) for v in g.values()); R.append((k, best, ctl, tot, len(W), mono))
        out.write('face %d file %d pages %d codes %d distinct %d best %s corr %.3f resid/em %.4f scale %.3f n %d | shuffled corr %.2f | ascii, xor, neg corr %s | mono %s | high codes cp1252 80-9f %d, macroman %d\n' % (i, k[0], len(PG[k]), tot, len(W), best[1], best[0][3], best[0][0], best[0][1], best[0][2], ctl, [x and round(float(x), 2) for x in alt], mono, sum(n for c, n in cnt.items() if 0x80 <= mir(c) < 0xa0), sum(n for c, n in cnt.items() if mir(c) >= 0xa0)))
    c = np.array([r[1][0][3] for r in R]); n = np.array([r[3] for r in R])
    print('faces', len(G), 'tested', len(R), 'codes', n.sum(), 'height>=40', dict(HT))
    print('best-font correlation: min, 10%, median', np.round(np.quantile(c, (0, .1, .5)), 3), 'faces with >=0.98', (c >= .98).sum(), '0.9-0.98', ((c >= .9) & (c < .98)).sum(), '<0.9', (c < .9).sum(), 'codes in <0.9', n[c < .9].sum())
    print('monospaced (advance the same, correlation says nothing)', sum(r[5] for r in R), 'codes', sum(r[3] for r in R if r[5]), 'not mono and < 0.9', sum(r[1][0][3] < .9 and not r[5] for r in R), 'codes', sum(r[3] for r in R if r[1][0][3] < .9 and not r[5]))
    print('shuffled control correlation: median, max', np.round(np.quantile([r[2] for r in R], (.5, 1)), 2))
    print('best font', Counter(r[1][1] for r in R if r[1][0][3] >= .98).most_common())
