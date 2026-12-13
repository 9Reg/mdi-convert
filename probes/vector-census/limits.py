# Largest of everything a vector page can ask for (spec 0001 section 8), over share/NNN.mdi (local copies). `limits.py SHAREDIR`. Counts only.
import os, sys, struct, zlib
H = os.path.dirname(os.path.abspath(__file__)); sys.path[:0] = [os.path.join(H, '../vector-decode'), os.path.join(H, '../vector-text')]
import pages
M = {}; FM = {}
def up(d, k, v, where):
    if v > d.get(k, (-1,))[0]: d[k] = (v, where)
def mul(l, r): return (l[0]*r[0]+l[1]*r[2], l[0]*r[1]+l[1]*r[3], l[2]*r[0]+l[3]*r[2], l[2]*r[1]+l[3]*r[3], l[4]*r[0]+l[5]*r[2]+r[4], l[4]*r[1]+l[5]*r[3]+r[5])
def isbox(figs):  # one figure of straight lines that goes once round an axis-aligned box
    figs = [g for g in figs if len(g) > 1]
    if len(figs) != 1: return False
    g = [p for i, p in enumerate(figs[0]) if i == 0 or p != figs[0][i - 1]]
    if len(g) > 1 and g[0] == g[-1]: g.pop()
    if any(p is None for p in g): return False
    return len(g) == 4 and all((g[i][0] == g[i - 1][0]) != (g[i][1] == g[i - 1][1]) for i in range(4)) and len(set(g)) == 4 or (len(set(p[0] for p in g)) == 1 or len(set(p[1] for p in g)) == 1)
def render(e, W, H):
    """What `render` is charged for a page (0001 section 8), in pixels: boxes of fills, strokes, glyphs (size x size), images with their source, dash pieces,
    clip masks each time one is built. A clip path of one axis-aligned box is a rectangle; a mask is built at the first draw under a changed set of mask pieces."""
    c = dict(shapes=0, strokes=0, glyphs=0, images=0, dashes=0, masks=0, points=0, content=0, mask_all_paths=0)
    def bb(P, g=0):
        P = [p for p in P if p]
        if not P: return 0
        c['points'] += len(P); c['content'] += 40 * len(P) + 100
        x0, y0, x1, y1 = min(p[0] for p in P) - g, min(p[1] for p in P) - g, max(p[0] for p in P) + g, max(p[1] for p in P) + g
        x0, y0, x1, y1 = max(x0, 0), max(y0, 0), min(x1, W), min(y1, H)
        return int(max(0, x1 - x0) + .999) * int(max(0, y1 - y0) + .999)
    s = dict(m=(1, 0, 0, 1, 0, 0), mm=1, wo=(0, 0), vo=(0, 0), we=(1, 1), ve=(1, 1), ch=(), pen=None, font=0, brush=1, at=(0, 0)); st = []; ob = {}; figs = []; inp = 0; built = builta = (); pos = 0
    def dev(x, y):
        a = s['m']; x, y = a[0] * x + a[2] * y + a[4], a[1] * x + a[3] * y + a[5]
        kx, ky = (1, 1) if s['mm'] == 1 else (s['ve'][0] / s['we'][0], s['ve'][1] / s['we'][1])
        return (x - s['wo'][0]) * kx + s['vo'][0], (y - s['wo'][1]) * ky + s['vo'][1]
    def pen(F):
        p = s['pen']
        if not p: return
        c['strokes'] += bb([q for f in F for q in f], p[0] / 2 + 1)
        if p[1]:
            per = sum(p[1]) * (3 if p[0] <= 1 else 1)
            for f in F:
                f = [q for q in f if q]
                for a, b in zip(f, f[1:]): c['dashes'] += int(((a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2) ** .5 / max(per, .25) * len(p[1])) + 1
    def draw():
        nonlocal built, builta
        k = tuple(x for x in s['ch'] if not x[2]); ka = tuple(x for x in s['ch'] if x[3])
        if k != built: c['masks'] += sum(x[1] for x in k); c['points'] += sum(x[4] for x in k); built = k
        c['content'] += (180 if len(k) < len(s['ch']) else 0) + sum(40 * x[4] + 100 for x in k)
        if ka != builta: c['mask_all_paths'] += sum(x[1] for x in ka); builta = ka
    while pos + 8 <= len(e):
        ty, sz = struct.unpack_from('<2I', e, pos); r = e[pos:pos + sz]; here = pos; pos += sz
        if ty == 17: s['mm'] = struct.unpack_from('<I', r, 8)[0]
        elif ty in (9, 10, 11, 12): s[{9: 'we', 10: 'wo', 11: 've', 12: 'vo'}[ty]] = struct.unpack_from('<2i', r, 8)
        elif ty == 35: s['m'] = struct.unpack_from('<6f', r, 8)
        elif ty == 36:
            a = struct.unpack_from('<6f', r, 8); m = struct.unpack_from('<I', r, 32)[0]; s['m'] = (1, 0, 0, 1, 0, 0) if m == 1 else a if m == 4 else mul(a, s['m']) if m == 2 else mul(s['m'], a)
        elif ty == 33: st.append(dict(s))
        elif ty == 34: s = st.pop()
        elif ty == 38: p = struct.unpack_from('<Ii', r, 12); ob[struct.unpack_from('<I', r, 8)[0]] = ('pen', None if p[0] & 15 == 5 else (max(1, p[1]), ()))
        elif ty == 95:
            p = struct.unpack_from('<2I', r, 28); n = struct.unpack_from('<I', r, 48)[0]; ob[struct.unpack_from('<I', r, 8)[0]] = ('pen', None if p[0] & 15 == 5 else (max(1, p[1]), struct.unpack_from('<%dI' % n, r, 52) if p[0] & 15 == 7 else ()))
        elif ty == 82: ob[struct.unpack_from('<I', r, 8)[0]] = ('font', abs(struct.unpack_from('<i', r, 12)[0]))
        elif ty in (39, 93): ob[struct.unpack_from('<I', r, 8)[0]] = ('brush', 1)
        elif ty == 37:
            h = struct.unpack_from('<I', r, 8)[0]
            if h & 0x80000000:
                k = h & 255
                if k < 6: s['brush'] = k != 5
                elif k < 9: s['pen'] = None if k == 8 else (1, ())
            elif h in ob: s[ob[h][0]] = ob[h][1]
        elif ty == 27: s['at'] = dev(*struct.unpack_from('<2i', r, 8)); figs.append([s['at']]) if inp else 0
        elif ty == 59: inp = 1; figs = []
        elif ty == 60: inp = 0
        elif ty == 67:
            P = [q for f in figs for q in f]; x = (here, bb(P), isbox(figs), True, len(P)); m = struct.unpack_from('<I', r, 8)[0]; s['ch'] = (x,) if m == 5 else s['ch'] + (x,)
        elif ty == 75:
            m = struct.unpack_from('<I', r, 12)[0]; n = (sz - 48) // 16 if sz > 48 else 0; q = [struct.unpack_from('<4i', r, 48 + 16 * i) for i in range(n)]
            x = (here, sum(bb([b[:2], b[2:]]) for b in q), n <= 1, False, 4 * n); s['ch'] = ((x,) if sz > 48 else ()) if m == 5 else s['ch'] + (x,)
        elif ty == 29: s['ch'] += ((here, W * H, False, False, 4),)
        elif ty in (54, 85, 86, 87, 88, 89, 91, 92, 42, 43):
            def ad(q, curve=0): return [dev(*q[i:i + 2]) for i in range(0, len(q), 2)] + ([None] if curve else [])
            if ty == 54: F = [[s['at'], dev(*struct.unpack_from('<2i', r, 8))]]
            elif ty in (42, 43): l, t, rr, b = struct.unpack_from('<4i', r, 8); F = [ad((l, t, rr, t, rr, b, l, b, l, t), ty == 42)]
            elif ty == 91:
                nf, np_ = struct.unpack_from('<2I', r, 24); cn = struct.unpack_from('<%dI' % nf, r, 32); q = ad(struct.unpack_from('<%dh' % (2 * np_), r, 32 + 4 * nf)); F = []; i = 0
                for k in cn: F.append(q[i:i + k] + q[i:i + 1]); i += k
            else:
                k = struct.unpack_from('<I', r, 24)[0]; q = ad(struct.unpack_from('<%dh' % (2 * k), r, 28), ty in (85, 88, 92)); F = [([s['at']] if ty in (88, 89, 92) else []) + q + (q[:1] if ty == 86 else [])]
            if ty in (54, 88, 89, 92): s['at'] = [p for p in F[-1] if p][-1]
            if inp:
                if ty in (54, 88, 89, 92) and figs: figs[-1] += F[0][1:]
                else: figs += F
            else:
                draw(); P = [p for f in F for p in f]
                if ty in (42, 43, 86, 91) and s['brush']: c['shapes'] += bb(P)
                pen(F)
        elif ty in (62, 64):
            draw()
            if ty == 62: c['shapes'] += bb([q for f in figs for q in f])
            else: pen(figs)
        elif ty in (76, 77, 81, 114, 123):
            draw(); r2 = r[32:] if ty == 123 else r; t2 = struct.unpack_from('<I', r2)[0]
            x, y = struct.unpack_from('<2i', r2, 24); w, h = struct.unpack_from('<2i', r2, 72 if t2 == 81 else 32); c['images'] += bb([dev(x, y), dev(x + w, y + h)])
            if ty == 123: po = struct.unpack_from('<I', r, 24)[0]; ih, iw = struct.unpack_from('<2I', r, po + 60); c['images'] += iw * ih
            else:
                o, n = struct.unpack_from('<2I', r, 48 if ty == 81 else 84)
                if n >= 40: iw, ih = struct.unpack_from('<2i', r, o + 4); c['images'] += iw * abs(ih)
        elif ty in (84, 108):
            draw(); n = struct.unpack_from('<I', r, 44 if ty == 84 else 16)[0]; a, b = dev(0, 0), dev(1, 1); c['glyphs'] += int(n * abs((b[0] - a[0]) * (b[1] - a[1])) * s['font'] ** 2); c['points'] += 118 * n; c['content'] += 20 * n + 400  # 118: the most points a glyph of the share's embedded fonts has
    x = c.pop('mask_all_paths'); o = c.pop('points'); up(M, 'render: points', o, ()); up(M, 'content estimate', c.pop('content'), ()); c['points x16'] = 16 * o; up(M, 'control: masks if a box path were a mask, / page x1000', 1000 * x // (W * H), ()); return c
import fonts, zlib
def tags(fi):
    d = open('%s/%03d.mdi' % (sys.argv[1], fi), 'rb').read(); tot = 0
    for pi, t in enumerate(pages.ifds(d)):
        if 37681 in t:
            o, n = t[37681]; z = zlib.decompressobj().decompress(d[o + 20:o + n]); up(M, '37681 inflated', len(z), (fi, pi)); tot += len(z); up(M, '37679 + 37681 inflated', len(z) + t[37679][1], (fi, pi))
    up(FM, '37681 inflated', tot, fi)
    r = fonts.stream(d)
    if r and r[1][3] == 24:
        up(FM, 'font stream inflated', len(r[2]), fi); en = list(fonts.entries(r[2])); up(FM, 'font entries', len(en), fi)
        for q, (fs, fo, nx, lo, ls), em, f in en:
            up(M, 'one font bytes', fs, fi); x = fonts.sfnt(f); nt = struct.unpack_from('>H', x, 4)[0]; up(M, 'sfnt tables', nt, fi)
            for i in range(nt):
                tg, ck, off, ln = struct.unpack_from('>4s3I', x, 12 + 16 * i)
                if tg == b'maxp': up(M, 'glyphs of a font', struct.unpack_from('>H', x, off + 4)[0], fi)
nf = np = bad = 0
for fi in range(448):
    try: L = list(pages.pages('%s/%03d.mdi' % (sys.argv[1], fi)))
    except Exception: bad += 1; continue
    F = {}
    tags(fi)
    if L: nf += 1
    for pi, t, h, e, un in L:
        np += 1; w = (fi, pi); c = dict(records=0, points=0, units=0, text_records=0, clips=0, fonts=0, imgpx=0, imgrec=0, r123px=0, rgnrects=0)
        W, Ht = struct.unpack_from('<2i', e, 72); pos = depth = 0; P = 0; live = set(); clipb = 0; chain = 0; stk = []; pb = []; tb = [9e9, 9e9, -9e9, -9e9]
        while pos + 8 <= len(e):
            ty, sz = struct.unpack_from('<2I', e, pos); r = e[pos:pos + sz]; pos += sz; c['records'] += 1
            if ty == 33: depth += 1; stk.append(chain); up(M, 'save depth', depth, w)
            elif ty == 34: depth -= 1; chain = stk.pop()
            elif ty in (38, 39, 82, 93, 95): live.add(struct.unpack_from('<I', r, 8)[0]); c['fonts'] += ty == 82
            elif ty == 40: live.discard(struct.unpack_from('<I', r, 8)[0])
            up(M, 'live objects', len(live), w)
            if ty in (75, 67, 30, 29):
                c['clips'] += 1; chain += 1
                if ty == 75:
                    if struct.unpack_from('<I', r, 12)[0] == 5: chain = 1 if sz > 16 else 0
                    n = (sz - 48) // 16 if sz > 48 else 0; up(M, 'rects in a region', n, w); c['rgnrects'] += max(n, 0)
                elif ty == 67: c['clippath'] = c.get('clippath', 0) + 1
                up(M, 'clip pieces in force', chain, w)
            if ty in (62, 64, 76, 77, 81, 84, 85, 86, 87, 88, 89, 91, 92, 114) and sz >= 24:
                n = 0; 
                if ty in (85, 86, 87, 88, 89, 92): n = struct.unpack_from('<I', r, 24)[0]
                if ty == 91: n = struct.unpack_from('<I', r, 28)[0]
                c['points'] += n; up(M, 'points of a record', n, w)
                if ty == 84:
                    k = struct.unpack_from('<I', r, 44)[0]; c['units'] += k; c['text_records'] += 1; up(M, 'units of a text record', k, w)
            if ty == 108:
                k = struct.unpack_from('<I', r, 16)[0]; c['units'] += k; c['text_records'] += 1; up(M, 'units of a text record', k, w)
            if ty == 59: P = 1; c_pts = 0; pb = []; mn = [10**9, 10**9]; mx = [-10**9, -10**9]
            if ty == 60: P = 0
            if P and ty in (54, 85, 86, 87, 88, 89, 91, 92): 
                q = struct.unpack_from('<2i', r, 8) if ty == 54 else struct.unpack_from('<%dh' % (2 * n), r, 28 if ty != 91 else 32 + 4 * struct.unpack_from('<I', r, 24)[0])
                mn = [min(mn[0], *q[::2]), min(mn[1], *q[1::2])]; mx = [max(mx[0], *q[::2]), max(mx[1], *q[1::2])]; pb = [mn[0], mn[1], mx[0], mx[1]]
                c_pts += 1 if ty == 54 else n; up(M, 'points of a path', c_pts, w)
            if ty in (81, 77, 76, 114):
                o = {81: 48, 77: 84, 76: 84, 114: 84}[ty]
                ob, cb = struct.unpack_from('<2I', r, o)
                if ob and cb >= 40:
                    iw, ih = struct.unpack_from('<2i', r, ob + 4); px = iw * abs(ih); c['imgpx'] += px; c['imgrec'] += 1; up(M, 'one picture px', px, w); up(M, 'picture side', max(iw, abs(ih)), w)
            if ty == 123:
                po = struct.unpack_from('<I', r, 24)[0]; ih, iw = struct.unpack_from('<2I', r, po + 60); px = iw * ih; c['imgpx'] += px; c['r123px'] += px; c['imgrec'] += 1
                up(M, 'record 123 px', px, w)
        c['emf bytes'] = len(e); A = W * Ht; q = render(e, W, Ht)
        for k, v in q.items(): up(M, 'render: ' + k + ' px', v, w); up(M, 'render: ' + k + ' / page x1000', 1000 * v // A, w)
        up(M, 'render: all px', sum(q.values()), w); up(M, 'render: all / page x1000', 1000 * sum(q.values()) // A, w); c['strip bytes'] = t[279][0]
        c['page px'] = W * Ht
        for k, v in c.items(): up(M, k, v, w); F[k] = F.get(k, 0) + v
    for k, v in F.items(): up(FM, k, v, fi)
print('files', nf, 'pages', np, 'bad', bad)
for k in sorted(set(M) | set(FM)): print('%-22s page %-14s file %s' % (k, M.get(k, ('-',))[0], FM.get(k, ('-',))[0]))
