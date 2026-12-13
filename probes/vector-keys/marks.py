# `marks.py ALL.pkl LIST TEST-MEDIA PIX.bin`: marks on vector pages, placed by MDI-FORMAT 13 (ink points x dpi / 2540, boxes x dpi / 1000, page = tags 256, 257) over the played page, scored against the key.
# PYTHONPATH needs ink.py and isf.py of probes/marks. Pens are not drawn: pixels within 2 px of their outline are set aside. Env DX, DY shift every mark (control). Counts only.
import sys, os, re, zlib, base64, struct, numpy as np
from score import pages, key, Pix, NEW
from play import play, fill_mask, stroke_polys, full
import ink, isf
DX, DY = (float(os.environ.get(k, 0)) for k in ('DX', 'DY'))
BITS = [[0,1,2,4,6,8,12,16,24,32],[0,1,1,2,4,8,12,16,24,32],[0,1,1,1,2,4,8,14,22,32],[0,2,2,3,5,8,12,16,24,32],[0,3,4,5,8,12,16,24,32],[0,4,6,8,12,16,24,32],[0,6,8,12,16,24,32],[0,7,8,12,16,24,32]]
def arr(b, i, n):
    t = BITS[b[i] & 7]; base = [0, 1]
    for q in range(1, len(t) - 1): base.append(base[q] + (1 << (t[q] - 1)))
    v = int.from_bytes(b[i + 1:], 'big'); L = 8 * (len(b) - i - 1); p = 0; o = []; x = d = 0
    def bit():
        nonlocal p
        p += 1; return v >> (L - p) & 1
    for _ in range(n):
        q = 0
        while bit(): q += 1
        c = 0
        if q:
            m = 0
            for _ in range(t[q]): m = m << 1 | bit()
            c = (m >> 1) + base[q]; c = -c if m & 1 else c
        d += c; x += d; o.append(x)
    return o, i + 1 + (p + 7) // 8
def hull(p):
    p = sorted(map(tuple, p)); o = []
    for s in (p, p[::-1]):
        h = []
        for q in s:
            while len(h) > 1 and (h[-1][0] - h[-2][0]) * (q[1] - h[-2][1]) - (h[-1][1] - h[-2][1]) * (q[0] - h[-2][0]) <= 0: h.pop()
            h.append(q)
        o += h[:-1]
    return o
files = open(sys.argv[2]).read().split('\n'); P = Pix(sys.argv[4]); T = np.zeros(10, int); rnd = lambda v: int(np.floor(v + .5)); r255 = lambda a: (2 * a + 255) // 510
for fi, pi, t, h, z in pages.load(sys.argv[1]):
    if 37686 not in t: continue
    W, H = t[256][0], t[257][0]; dpi = t[282][0] / t[282][1]; o, n = t[37686]; raw = open(files[fi], 'rb').read()[o:o + n]
    xml = ink.nodes(ink.blob(raw)[2]['InkStream'])[1]; e = zlib.decompress(z)
    seg = [int(re.search(rb'Segment%s="(\d+)"|<Segment%s>(\d+)' % (k, k), xml).group(1) or re.search(rb'Segment%s>(\d+)' % k, xml).group(1)) for k in (b'Width', b'Height')]
    emu = re.search(rb'EmusPerHostUnit[=>"]+([\d.]+)', xml).group(1).decode()
    head = 'page %d %d field5 %d dpi %g segment - tags x 1000 / dpi: %.2f %.2f emus %s device = tags %s' % (fi, pi, h[4], dpi, seg[0] - W * 1000 / dpi, seg[1] - H * 1000 / dpi, emu, struct.unpack_from('<2I', e, 72) == (W, H))
    if fi not in NEW: print(head, 'no key'); continue
    K = key(sys.argv[3], fi, pi).astype(int); it = P.page(fi, pi); cv, who, log = play(e, W, H, {'incl': 1}, lambda b: next(it)); cv = cv.copy(); base = cv.copy(); pen = np.zeros((H, W), bool); mk = np.zeros((H, W), bool); c = [0, 0, 0]
    for nd in re.findall(rb'<HostedNode>(.*?)</HostedNode>', xml, re.S):
        g = re.search(rb'<InkStroke>base64:([^<]*)', nd)
        if g:
            q = isf.parse(base64.b64decode(g.group(1))); a = q['attrs'][0]; m = q['tr'][0]; s = q['strokes'][0]; X, i = arr(s['raw'], 0, s['n']); Y, i = arr(s['raw'], i, s['n'])
            pt = np.stack([np.array(X) * m[0] + m[4], np.array(Y) * m[3] + m[5]], 1) * dpi / 2540 + [DX, DY]
            if a.get('tip') == 1:
                c[0] += 1; w2, h2 = (max(1, a[k] * dpi / 2540) / 2 for k in ('width', 'height')); R = [(np.floor(x - w2 + .5), np.floor(y - h2 + .5064), np.floor(x + w2 + .5), np.floor(y + h2 + .5064)) for x, y in pt]; u = np.zeros((H, W), bool)
                for p0, p1 in zip(R, R[1:] or R): x, y, f = fill_mask([hull([(v[k], v[l]) for v in (p0, p1) for k in (0, 2) for l in (1, 3)])], 2, W, H); u[y:y + f.shape[0], x:x + f.shape[1]] |= f
                col = a.get('colorref', 0); cv[u] &= np.array([col & 255, col >> 8 & 255, col >> 16 & 255], np.uint8); mk |= u
            else: c[1] += 1; d = a['width'] * dpi / 2540; pen |= full(fill_mask(stroke_polys([(pt + .5, False)], d + 4, 0, 0), 2, W, H), W, H)
            continue
        g = re.search(rb'<Text>base64:([^<]*)', nd)
        if g:
            c[2] += 1; _, f, op = struct.unpack_from('<3I', base64.b64decode(g.group(1))); x, y, w, hh = map(int, re.search(rb'<BoundingRect X="(-?\d+)" Y="(-?\d+)" Width="(\d+)" Height="(\d+)"', nd).groups()); k = dpi / 1000
            sl = (slice(max(0, rnd(y * k + DY)), max(0, rnd((y + hh) * k + DY))), slice(max(0, rnd(x * k + DX)), max(0, rnd((x + w) * k + DX)))); a = cv[sl].astype(int)
            cv[sl] = r255(np.array([f & 255, f >> 8 & 255, f >> 16 & 255]) * op) + r255(a * (255 - op)); mk[sl] |= op > 0
    ok = (who >= 0) & ~pen; d = np.abs(cv.astype(int) - K).max(2) > 0; b = (np.abs(base.astype(int) - K).max(2) > 0)
    v = [(mk & ok).sum(), (d & mk & ok).sum(), (b & ~mk & ok).sum(), (pen & (who >= 0)).sum(), (b & pen & (who >= 0)).sum(), (mk & ok & (base != cv).any(2)).sum()]; T[:6] += v
    print(head, 'highlighter %d pen %d note %d' % tuple(c), '| mark px %d wrong %d, px changed by a mark %d; outside every mark differ %d; pen zone %d differ %d' % (v[0], v[1], v[5], v[2], v[3], v[4]))
print('all: mark px %d wrong %d; differ outside every mark %d; pen zone %d, differ %d; px a highlighter or note changed %d' % tuple(T[:6]))
