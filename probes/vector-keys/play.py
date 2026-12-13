"""A small player of the drawing records of one EMF page (no text), for scoring against the converter's TIFF. numpy.
play(emf, W, H, opt) -> canvas, who, log. who[y, x] = index of the record that painted it last (0 nothing, -1 text box). opt holds the variants under test."""
import struct
import numpy as np

STOCK = {0: ('b', (255, 255, 255)), 1: ('b', (192, 192, 192)), 2: ('b', (128, 128, 128)), 3: ('b', (64, 64, 64)), 4: ('b', (0, 0, 0)), 5: ('b', None),
         6: ('p', 0, 0, (255, 255, 255)), 7: ('p', 0, 0, (0, 0, 0)), 8: ('p', 5, 0, (0, 0, 0))}
rgb = lambda c: (c & 255, c >> 8 & 255, c >> 16 & 255)

def flatten(p0, p1, p2, p3, n=48):
    t = np.linspace(0, 1, n + 1)[1:, None]
    return (1 - t) ** 3 * p0 + 3 * (1 - t) ** 2 * t * p1 + 3 * (1 - t) * t * t * p2 + t ** 3 * p3

def fill_mask(polys, mode, W, H, off=0.0):
    """scan conversion: pixel (x, y) is in when the point (x + off, y + off) is inside; left and top edges in, right and bottom out. mode 1 alternate, 2 winding"""
    e = []
    for p in polys:
        p = np.asarray(p, float)
        if len(p) < 2: continue
        q = np.roll(p, -1, 0); e.append(np.hstack([p, q]))
    none = (0, 0, np.zeros((0, 0), bool))
    if not e: return none
    e = np.vstack(e); X0 = max(0, int(np.floor(e[:, [0, 2]].min())) - 1); X1 = min(W, int(np.ceil(e[:, [0, 2]].max())) + 1); e = e[e[:, 1] != e[:, 3]]
    if not len(e) or X1 <= X0: return none
    y0 = max(0, int(np.floor(e[:, [1, 3]].min())) - 1); y1 = min(H, int(np.ceil(e[:, [1, 3]].max())) + 1)
    lo = np.minimum(e[:, 1], e[:, 3]); hi = np.maximum(e[:, 1], e[:, 3]); d = np.where(e[:, 3] > e[:, 1], 1, -1)
    if y1 <= y0: return none
    m = np.zeros((y1 - y0, X1 - X0), bool)
    for y in range(y0, y1):
        s = y + off; k = (lo <= s) & (s < hi)
        if not k.any(): continue
        a = e[k]; x = a[:, 0] + (s - a[:, 1]) * (a[:, 2] - a[:, 0]) / (a[:, 3] - a[:, 1]); o = np.argsort(x, kind='stable'); x = x[o]; w = np.cumsum(d[k][o])
        for i in range(len(x) - 1):
            if (w[i] if mode == 2 else (i + 1) & 1):
                l = max(0, int(np.ceil(x[i] - off - 1e-9))); r = min(W, int(np.ceil(x[i + 1] - off - 1e-9)))
                if r > l: m[y - y0, l - X0:max(0, r - X0)] = True
    return X0, y0, m

def stroke_polys(subs, w, cap, join, miter=10.0):
    """outline of each subpath: one quad per segment plus join and cap pieces, to be filled with the winding rule"""
    out = []; h = w / 2
    def disc(c):
        a = np.linspace(0, 2 * np.pi, 33)[:-1]; return np.stack([c[0] + h * np.cos(a), c[1] + h * np.sin(a)], 1)
    def ccw(q):
        q = np.asarray(q, float); n = np.roll(q, -1, 0); return q if (q[:, 0] * n[:, 1] - n[:, 0] * q[:, 1]).sum() > 0 else q[::-1]
    for pts, closed in subs:
        p = [np.asarray(pts[0], float)]
        for q in pts[1:]:
            if np.hypot(*(q - p[-1])) > 1e-9: p.append(np.asarray(q, float))
        if closed and len(p) > 1 and np.hypot(*(p[0] - p[-1])) < 1e-9: p.pop()
        n = len(p); 
        if n == 1:
            if cap == 0: out.append(disc(p[0]))
            elif cap == 1: out.append(ccw([p[0] + [-h, -h], p[0] + [h, -h], p[0] + [h, h], p[0] + [-h, h]]))
            continue
        segs = [(p[i], p[(i + 1) % n]) for i in range(n if closed else n - 1)]
        dirs = [(b - a) / np.hypot(*(b - a)) for a, b in segs]
        for i, ((a, b), u) in enumerate(zip(segs, dirs)):
            v = np.array([-u[1], u[0]]) * h; a2, b2 = a, b
            if not closed and cap == 1:
                if i == 0: a2 = a - u * h
                if i == len(segs) - 1: b2 = b + u * h
            out.append(ccw([a2 + v, b2 + v, b2 - v, a2 - v]))
        if not closed and cap == 0: out += [disc(p[0]), disc(p[-1])]
        for i in range(len(segs) if closed else len(segs) - 1):
            u1, u2 = dirs[i], dirs[(i + 1) % len(dirs)]; c = segs[i][1]; cr = u1[0] * u2[1] - u1[1] * u2[0]; dt = u1 @ u2
            if abs(cr) < 1e-9 and dt > 0: continue
            if join == 0: out.append(disc(c)); continue
            s = -1 if cr > 0 else 1; n1 = np.array([-u1[1], u1[0]]) * h * s; n2 = np.array([-u2[1], u2[0]]) * h * s; q = [c, c + n1, c + n2]
            if join == 2 and abs(cr) > 1e-9 and 1 / max(1e-9, ((1 + dt) / 2) ** .5) <= miter:
                mid = n1 + n2; mid = mid / (mid @ mid) * 2 * h * h; q = [c, c + n1, c + mid, c + n2]
            out.append(ccw(q))
    return out

def dashes(subs, arr, phase=0.0):
    """user-style pen: the array (device lengths, dash first) starts afresh at the start of every figure; a closed figure's dash may not join its end to its start"""
    out = []; n = len(arr); tot = sum(arr)
    if tot <= 0: return subs
    for pts, closed in subs:
        p = [np.asarray(q, float) for q in pts] + ([np.asarray(pts[0], float)] if closed else []); i = 0; left = arr[0]; cur = [p[0]]; on = True; ph = phase
        while ph > 0:
            if ph < left: left -= ph; break
            ph -= left; i += 1; on = not on; left = arr[i % n]
        for a, b in zip(p, p[1:]):
            L = np.hypot(*(b - a)); o = 0.0
            if L < 1e-9: continue
            while L - o > left + 1e-9:
                o += left; q = a + (b - a) * (o / L)
                if on: cur.append(q); out.append((np.array(cur), False))
                cur = [q]; on = not on; i += 1; left = arr[i % n]
                if len(out) > 200000: return out
                while left <= 0:
                    if on: out.append((np.array([q]), False))
                    on = not on; i += 1; left = arr[i % n]
            left -= L - o; cur.append(b)
        if on and len(cur) > 1: out.append((np.array(cur), False))
    return out

def full(t, W, H):
    m = np.zeros((H, W), bool); x, y, a = t; m[y:y + a.shape[0], x:x + a.shape[1]] = a; return m

def line_mask(subs, W, H):
    """one-pixel lines, last point of an open figure left out (GDI); DDA on the major axis"""
    m = np.zeros((H, W), bool)
    for pts, closed in subs:
        p = list(pts) + ([pts[0]] if closed else [])
        for a, b in zip(p, p[1:]):
            d = np.asarray(b, float) - a; n = int(round(max(abs(d))))
            if not n: continue
            t = np.arange(n) / n; x = np.ceil(a[0] + d[0] * t - .5).astype(int); y = np.ceil(a[1] + d[1] * t - .5).astype(int); k = (x >= 0) & (y >= 0) & (x < W) & (y < H); m[y[k], x[k]] = True
    ys = np.nonzero(m.any(1))[0]; xs = np.nonzero(m.any(0))[0]
    if not len(ys): return 0, 0, m[:0]
    return xs[0], ys[0], m[ys[0]:ys[-1] + 1, xs[0]:xs[-1] + 1]

def dib(r, ob, oi):
    w, h = struct.unpack_from('<2i', r, ob + 4); bc = struct.unpack_from('<H', r, ob + 14)[0]; hs = struct.unpack_from('<I', r, ob)[0]; cu = struct.unpack_from('<I', r, ob + 32)[0]
    st = (w * bc + 31) // 32 * 4; a = np.frombuffer(r, np.uint8, st * abs(h), oi).reshape(abs(h), st)
    if bc <= 8:
        n = cu or 1 << bc; pal = np.frombuffer(r, np.uint8, 4 * n, ob + hs).reshape(n, 4)[:, 2::-1]
        if bc == 8: ix = a[:, :w]
        else:
            b = np.unpackbits(a, axis=1)
            ix = b[:, :w] if bc == 1 else (b.reshape(abs(h), -1, 4) @ np.array([8, 4, 2, 1]))[:, :w]
        im = pal[np.minimum(ix, n - 1)]
    else: im = a[:, :w * (bc // 8)].reshape(abs(h), w, bc // 8)[:, :, 2::-1]
    return (im[::-1] if h > 0 else im), (w, h, bc)

def bilinear(im, nw, nh, v):
    '''x = i (c - 1) / n: the first dest pixel is the first source pixel, the last source pixel is never quite reached. 'fix': step 16.16, weights 8 bits, across then down, each rounded'''
    if v == 'fix':
        a = im.astype(np.int64)
        for ax, n in ((1, nw), (0, nh)):
            c = a.shape[ax]; q = np.arange(n) * (((c - 1) << 16) // n); f = q >> 16; w = ((q & 65535) >> 8).reshape([n if k == ax else 1 for k in range(a.ndim)]); a = (np.take(a, f, ax) * (256 - w) + np.take(a, np.minimum(f + 1, c - 1), ax) * w + 128) >> 8
        return a.astype(np.uint8)
    a = im.astype(float)
    for ax, n in ((0, nh), (1, nw)):
        c = a.shape[ax]; i = np.arange(n); x = {'m1': i * (c - 1) / n, 'half': (i + .5) * c / n - .5, 'zero': i * c / n, 'corner': i * (c - 1) / max(1, n - 1)}[v]
        f = np.floor(x); t = (x - f).reshape([n if k == ax else 1 for k in range(a.ndim)]); a = np.take(a, np.clip(f, 0, c - 1).astype(int), ax) * (1 - t) + np.take(a, np.clip(f + 1, 0, c - 1).astype(int), ax) * t
    return np.clip(np.floor(a + .5), 0, 255).astype(np.uint8)

class Pat:
    def __init__(s, bits): s.bits = bits

KEEP = (' AND', ' OR', ' XOR', 'PSDPxax')      # these show what lies below: text boxes stay set aside

def play(e, W, H, opt=None, payload=None):
    opt = opt or {}; cv = np.full((H, W, 3), 255, np.uint8); who = np.zeros((H, W), np.int32); log = []
    S = dict(clip=None, brush=STOCK[0], pen=STOCK[7], pos=np.zeros(2), fm=1, wo=(0, 0), vo=(0, 0), we=(1, 1), ve=(1, 1), mm=1, xf=(1, 0, 0, 1, 0, 0), sm=1, tc=(0, 0, 0), bk=(255, 255, 255), miter=10.0, meta=None, bo=(0, 0), rop2=13)
    obj = {}; stack = []; path = None; inpath = False; ri = 0; p = 0; foff = opt.get('off', 0.0)
    def dev(x, y):
        m = S['xf']; x, y = m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]
        if S['mm'] == 1: return np.array([x - S['wo'][0] + S['vo'][0], y - S['wo'][1] + S['vo'][1]], float)
        return np.array([(x - S['wo'][0]) * S['ve'][0] / S['we'][0] + S['vo'][0], (y - S['wo'][1]) * S['ve'][1] / S['we'][1] + S['vo'][1]], float)
    rnd = lambda q: np.floor(np.floor(q * 16 + .5) / 16 + .5)     # GDI's 28.4 device coordinates, then nearest
    def scale(): 
        k = abs(S['xf'][0]); return k if S['mm'] == 1 else k * abs(S['ve'][0] / S['we'][0])
    def paint(t, col, what):
        x, y, m = t
        if isinstance(col, Pat):
            b = np.roll(col.bits, (int(S['bo'][1]) + opt.get('py', 0), int(S['bo'][0]) + opt.get('px', 0)), (0, 1)); yy, xx = np.arange(y, y + m.shape[0]) % 8, np.arange(x, x + m.shape[1]) % 8; b = b[yy][:, xx] ^ opt.get('pol', 0)
            col = np.where(b[:, :, None], np.array(S['bk'], np.uint8), np.array(S['tc'], np.uint8)); what += ' PATTERN'
        w = (slice(y, y + m.shape[0]), slice(x, x + m.shape[1]))
        if S['clip'] is not None: m = m & S['clip'][w]
        if S['meta'] is not None: m = m & S['meta'][w]
        ys, xs = np.nonzero(m); n = len(ys)
        if n:
            cv[w][m] = col[m] if isinstance(col, np.ndarray) and col.ndim == 3 else col; who[w][m & (who[w] >= 0) if what.endswith(KEEP) else m] = ri
            log.append((ri, what, n, (x + xs.min(), y + ys.min(), x + xs.max() + 1, y + ys.max() + 1)))
    def rectm(x0, y0, x1, y1):
        x0, y0 = min(W, max(0, int(x0))), min(H, max(0, int(y0))); return x0, y0, np.ones((max(0, min(H, int(y1)) - y0), max(0, min(W, int(x1)) - x0)), bool)
    def fill(polys, mode, what):
        if S['brush'][1] is None: return
        polys = [rnd(np.asarray(q)) if opt.get('round', 1) else q for q in polys]
        paint(fill_mask(polys, mode, W, H, foff), S['brush'][1], what)
        if opt.get('incl', 1) and (what == 'POLYGON16' or opt.get('inclall') and what == 'POLYPOLYGON16') and S['pen'][1] == 5 and (opt.get('inclall') or not isinstance(S['brush'][1], Pat)): paint(line_mask([(q, True) for q in polys], W, H), S['brush'][1], what + ('' if not opt.get('inclall') else ' OUT fm%d n%d %s tail%d rop%d' % (mode, len(polys[0]), 'pat' if isinstance(S['brush'][1], Pat) else 'solid' if len(S['brush']) == 2 else '', bool((polys[0][0] == polys[0][-1]).all()), S['rop2'])))     # a null-pen polygon's outline in its brush
    def stroke(subs, what):
        st, w, col = S['pen'][1:4]
        if st & 15 == 5: return
        if st & 15: what += ' style%d' % (st & 15)
        subs = [(rnd(np.asarray(s)) if opt.get('round', 1) else np.asarray(s), c) for s, c in subs]
        geo = st & 0x10000; dw = w * scale() if geo or S['pen'][4:5] != ('ext',) else 1
        what += ' pen %s w%d dw%.2f' % ('geo' if geo else 'cos', w, dw)
        if opt.get('wround'): dw = np.floor(dw + .5)
        if st & 15 == 7 and opt.get('dash', 1):
            k = scale() * (opt.get('dthin', 3) if dw <= opt.get('thin', 1.0) else 1) * (w if opt.get('dw') else 1); subs = dashes(subs, [x * k for x in S['pen'][5]], opt.get('dphase', 0))
            if opt.get('dround'): subs = [(np.floor(np.asarray(q) + .5), c) for q, c in subs]
        if dw <= opt.get('thin', 1.0): paint(line_mask(subs, W, H), col, what)
        else: paint(fill_mask(stroke_polys(subs, dw, {0: 0, 0x100: 1, 0x200: 2}[st & 0xf00], {0: 0, 0x1000: 1, 0x2000: 2}[st & 0xf000], S['miter']), 2, W, H, opt.get('soff', foff)), col, what)
    def image(im, sx, sy, cx, cy, xd, yd, dw, dh, rop, what, mono=False):
        a = rnd(dev(xd, yd)); b = rnd(dev(xd + dw, yd + dh)); x0, y0 = a; nw, nh = int(b[0] - a[0]), int(b[1] - a[1])
        if nw <= 0 or nh <= 0: return
        what += ' %s sm%d %dx%d->%dx%d' % ('=' if (nw, nh) == (cx, cy) else '+' if nw >= cx and nh >= cy else '-', S['sm'], cx, cy, nw, nh)
        ih, iw = im.shape[:2]
        f = opt.get('near', 0)     # 0: floor(i * s / d); 1: centre; 2: GDI's odd one
        mx = lambda n, c, o, l: np.clip(o + (np.floor(np.arange(n) * c / n) if f == 0 else np.floor((np.arange(n) + .5) * c / n) if f == 1 else np.ceil(np.arange(n) * c / n)).astype(int), 0, l - 1)
        src = im[max(0, sy):max(0, sy) + cy, max(0, sx):max(0, sx) + cx]
        if (nw, nh) == (cx, cy): r = src
        elif opt.get('scale') == 'near' or 1 in (cx, cy) and not opt.get('onesmooth'): r = im[mx(nh, cy, sy, ih)][:, mx(nw, cx, sx, iw)]
        elif mono and opt.get('mono', 'mid') != 'smooth':      # 1 bpp is never interpolated: the source pixel under the centre of the output pixel
            v = opt.get('mono', 'mid'); g = {'near': lambda n, c: np.arange(n) * c // n, 'm1': lambda n, c: np.arange(n) * (c - 1) // n, 'round': lambda n, c: (np.arange(n) * 2 * (c - 1) + n) // (2 * n), 'mid': lambda n, c: (2 * np.arange(n) + 1) * c // (2 * n), 'ceil': lambda n, c: np.minimum(c - 1, -(-np.arange(n) * c // n))}[v]
            r = src[g(nh, len(src))][:, g(nw, src.shape[1])]
        elif opt.get('turned'): r = bilinear(src[::-1, ::-1], nw, nh, opt.get('scale', 'fix'))[::-1, ::-1]     # resampled after the page was turned 180
        else: r = bilinear(src, nw, nh, opt.get('scale', 'fix'))
        X0, Y0 = int(max(0, x0)), int(max(0, y0)); X1, Y1 = int(min(W, x0 + nw)), int(min(H, y0 + nh))
        if X1 <= X0 or Y1 <= Y0: return
        rr = r[Y0 - int(y0):Y1 - int(y0), X0 - int(x0):X1 - int(x0)]; d = cv[Y0:Y1, X0:X1]
        if rop == 0x8800C6: rr = rr & d; what += ' AND'
        elif rop == 0xEE0086: rr = rr | d; what += ' OR'
        elif rop == 0x660046: rr = rr ^ d; what += ' XOR'
        elif rop == 0xB8074A: rr = np.where(rr, d, np.array(S['brush'][1], np.uint8)); what += ' PSDPxax'
        paint((X0, Y0, np.ones(rr.shape[:2], bool)), rr, what)
    while p < len(e):
        ty, sz = struct.unpack_from('<II', e, p); r = e[p:p + sz]; p += sz; ri += 1; u = struct.unpack_from('<%dI' % min(sz // 4, 64), r); s = struct.unpack_from('<%di' % min(sz // 4, 64), r)
        if opt.get('skip') and ri in opt['skip']: continue
        if ty == 9: S['we'] = s[2:4]
        elif ty == 10: S['wo'] = s[2:4]
        elif ty == 11: S['ve'] = s[2:4]
        elif ty == 12: S['vo'] = s[2:4]
        elif ty == 13: S['bo'] = s[2:4]
        elif ty == 17: S['mm'] = u[2]
        elif ty == 19: S['fm'] = u[2]
        elif ty == 20: S['rop2'] = u[2]
        elif ty == 21: S['sm'] = u[2]
        elif ty == 24: S['tc'] = rgb(u[2])
        elif ty == 25: S['bk'] = rgb(u[2])
        elif ty == 58: S['miter'] = float(s[2])
        elif ty == 35: S['xf'] = struct.unpack_from('<6f', r, 8)
        elif ty == 36:
            x = struct.unpack_from('<6f', r, 8); m = u[8]
            if m == 1: S['xf'] = (1, 0, 0, 1, 0, 0)
            elif m == 4: S['xf'] = x
            else:
                a, b = (x, S['xf']) if m == 2 else (S['xf'], x)
                S['xf'] = (a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3], a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3], a[4] * b[0] + a[5] * b[2] + b[4], a[4] * b[1] + a[5] * b[3] + b[5])
        elif ty == 33: stack.append(dict(S))
        elif ty == 34:
            for _ in range(-s[2]): S = stack.pop()
        elif ty == 37:
            o = STOCK.get(u[2] & 0xff) if u[2] >> 31 else obj.get(u[2])
            if o: S['brush' if o[0] == 'b' else 'pen'] = o
        elif ty == 38: obj[u[2]] = ('p', u[3], s[4], rgb(u[6]))
        elif ty == 95: obj[u[2]] = ('p', u[7], u[8], rgb(u[10]), 'ext', struct.unpack_from('<%dI' % min(16, u[12]), r, 52))
        elif ty == 39: obj[u[2]] = ('b', rgb(u[4]) if u[3] == 0 else None)
        elif ty == 93:
            im = np.unpackbits(np.frombuffer(r, np.uint8, 32, u[6]).reshape(8, 4)[:, :1], axis=1); obj[u[2]] = ('b', Pat(im[::-1] if s[(u[4] + 8) // 4] > 0 and opt.get('pflip', 0) == 0 else im))
        elif ty in (82, 94, 48): obj[u[2]] = None
        elif ty == 40: obj.pop(u[2], None)
        elif ty == 27: S['pos'] = np.array(s[2:4], float); (path is not None and inpath) and path.append([[dev(*S['pos'])], False])
        elif ty == 59: path = []; inpath = True
        elif ty == 60: inpath = False
        elif ty == 61: path and path[-1].__setitem__(1, True)
        elif ty in (62, 63, 64, 67):
            if ty in (62, 63): fill([np.array(q) for q, _ in path if len(q) > 2], S['fm'], 'FILLPATH')
            if ty in (63, 64): stroke([(np.array(q), c) for q, c in path], 'STROKEPATH')
            if ty == 67:
                m = full(fill_mask([rnd(np.array(q)) for q, _ in path], S['fm'], W, H, opt.get('coff', foff)), W, H); S['clip'] = m if u[2] == 5 or S['clip'] is None else S['clip'] & m
            path = None
        elif ty in (75,):
            if u[2] == 0: S['clip'] = None
            else:
                n = u[6]; q = np.frombuffer(r, '<i4', 4 * n, 48).reshape(n, 4); m = np.zeros((H, W), bool)
                for x0, y0, x1, y1 in q: m |= full(rectm(x0, y0, x1, y1), W, H)
                S['clip'] = m if u[3] == 5 or S['clip'] is None else S['clip'] & m
        elif ty in (29, 30):
            a = rnd(dev(s[2], s[3])); b = rnd(dev(s[4], s[5])); m = full(rectm(*a, *b), W, H)
            if ty == 29: m = ~m
            S['clip'] = m if S['clip'] is None else S['clip'] & m
        elif ty == 28: S['meta'] = S['clip'] if S['meta'] is None else S['meta'] & S['clip'] if S['clip'] is not None else S['meta']; S['clip'] = None
        elif ty in (43, 42):
            a = rnd(dev(s[2], s[3])); b = rnd(dev(s[4], s[5])) + opt.get('rectinc', 0); hp = S['pen'][1] & 15 != 5
            if inpath: path.append([[a, np.array([b[0], a[1]]), b, np.array([a[0], b[1]])], True]); continue
            if ty == 43:
                if S['brush'][1] is not None: paint(rectm(*a, *(b - (0 if hp else opt.get('nopen', 1)))), S['brush'][1], 'RECTANGLE pen' if hp else 'RECTANGLE nopen')
                if hp: stroke([(np.array([a, [b[0] - 1, a[1]], b - 1, [a[0], b[1] - 1]]), True)], 'RECTANGLE pen')
        elif ty == 54:
            q = np.array(s[2:4], float)
            if inpath:
                if not path: path.append([[dev(*S['pos'])], False])
                path[-1][0].append(dev(*q))
            else: stroke([(np.array([dev(*S['pos']), dev(*q)]), False)], 'LINETO')
            S['pos'] = q
        elif ty in (85, 86, 87, 88, 89):
            n = u[6]; l = np.frombuffer(r, '<i2', 2 * n, 28).reshape(n, 2).astype(float); q = np.array([dev(*x) for x in l])
            if ty in (88, 89):
                st = dev(*S['pos'])
                if inpath and path: st = path[-1][0][-1]
            def bez(a): return np.vstack([a[:1]] + [flatten(a[i], a[i + 1], a[i + 2], a[i + 3]) for i in range(0, len(a) - 3, 3)])
            pts = bez(q) if ty == 85 else bez(np.vstack([st, q])) if ty == 88 else np.vstack([st, q]) if ty == 89 else q
            if inpath:
                if ty in (88, 89) and path: path[-1][0] += list(pts[1:])
                else: path.append([list(pts), ty == 86])
                if ty in (88, 89): S['pos'] = l[-1]
            else:
                if ty == 86: fill([pts], S['fm'], 'POLYGON16' + ('' if S['pen'][1] == 5 else ' under pen'))
                stroke([(pts, ty == 86)], {85: 'POLYBEZIER16', 86: 'POLYGON16', 87: 'POLYLINE16', 88: 'POLYBEZIERTO16', 89: 'POLYLINETO16'}[ty])
                if ty in (88, 89): S['pos'] = l[-1]
        elif ty in (90, 91):
            np_, tot = u[6], u[7]; cn = struct.unpack_from('<%dI' % np_, r, 32); l = np.frombuffer(r, '<i2', 2 * tot, 32 + 4 * np_).reshape(tot, 2); q = [dev(*x) for x in l.astype(float)]; o = 0; subs = []
            for c in cn: subs.append((np.array(q[o:o + c]), ty == 91)); o += c
            if inpath: path += [[list(a), c] for a, c in subs]
            else:
                if ty == 91: fill([a for a, _ in subs], S['fm'], 'POLYPOLYGON16')
                stroke(subs, {90: 'POLYPOLYLINE16', 91: 'POLYPOLYGON16'}[ty])
        elif ty == 76:
            xd, yd, dw, dh, rop = struct.unpack_from('<4iI', r, 24); a = rnd(dev(xd, yd)); b = rnd(dev(xd + dw, yd + dh))
            if u[21] and opt.get('blt', 1): im, (w, h, bc) = dib(r, u[21], u[23]); image(im, s[11], s[12], dw, dh, xd, yd, dw, dh, rop, 'BITBLT %06x of %d' % (rop, bc))
            elif S['brush'][1] is not None: paint(rectm(*a, *b), S['brush'][1], 'BITBLT %06x' % rop)
        elif ty == 81:
            xd, yd, xs, ys, cx, cy, ob, cb, oi, ci, us, rop, dw, dh = struct.unpack_from('<6i6I2i', r, 24); im, (w, h, bc) = dib(r, ob, oi)
            if h > 0 and opt.get('ysrc', 1): ys = h - ys - cy
            image(im, xs, max(0, ys), cx, cy, xd, yd, dw, dh, rop, 'STRETCHDIBITS %d%s' % (bc, 'td' if h < 0 else ''), bc == 1)
        elif ty == 77:
            xd, yd, dw, dh, rop, xs, ys = struct.unpack_from('<4iI2i', r, 24); ob, cb, oi, ci, cx, cy = struct.unpack_from('<4I2i', r, 84); im, (w, h, bc) = dib(r, ob, oi)
            image(im, xs, ys, cx, cy, xd, yd, dw, dh, rop, 'STRETCHBLT %d' % bc, bc == 1)
        elif ty == 114:      # per-pixel alpha, premultiplied, constant 255, not scaled (the 4 records)
            xd, yd, dw, dh, bf, xs, ys = struct.unpack_from('<4iI2i', r, 24); ob, cb, oi, ci, cx, cy = struct.unpack_from('<4I2i', r, 84); w, h = struct.unpack_from('<2i', r, ob + 4)
            q = np.frombuffer(r, np.uint8, 4 * w * abs(h), oi).reshape(abs(h), w, 4).astype(int); q = q[::-1] if h > 0 and opt.get('ab') != 'topdown' else q; a = rnd(dev(xd, yd)).astype(int)
            if (dw, dh, cx, cy) != (w, abs(h)) * 2 or opt.get('ab') == 'off': continue
            x0, y0 = max(0, a[0]), max(0, a[1]); x1, y1 = min(W, a[0] + w), min(H, a[1] + abs(h)); q = q[y0 - a[1]:y1 - a[1], x0 - a[0]:x1 - a[0]]; d = cv[y0:y1, x0:x1].astype(int); al = q[:, :, 3:]; c = q[:, :, 2::-1]
            if opt.get('ab') == 'straight': c = (c * al + 127) // 255
            if opt.get('ab') == 'opaque': al = al * 0 + 255
            t = d * (255 - al); v = {'floor': t // 255, 'shift': t + 128 + (t + 128 >> 8) >> 8}[opt.get('abr', 'shift')]
            paint((x0, y0, (al[:, :, 0] > 0) | (c > 0).any(2)), np.clip(c + v, 0, 255).astype(np.uint8), 'ALPHABLEND')
        elif ty == 123:
            et, _, oh, ch, op, lp = struct.unpack_from('<6I', r, 8); m = r[oh:oh + ch]; im = payload(r[op:]) if payload else None
            if im is None: continue
            if et == 81: xd, yd, xs, ys, cx, cy, ob, cb, oi, ci, us, rop, dw, dh = struct.unpack_from('<6i6I2i', m, 24)
            else: xd, yd, dw, dh, rop, xs, ys = struct.unpack_from('<4iI2i', m, 24); cx, cy = struct.unpack_from('<2i', m, 100)
            part = (cx, cy) != (im.shape[1], im.shape[0])
            if opt.get('r123', 'bottom') == 'bottom': ys = max(0, im.shape[0] - ys - cy)
            image(im, xs, ys, cx, cy, xd, yd, dw, dh, rop, 'R123 of %d%s' % (et, ' PART ysrc%s cy%s' % ('>0' if struct.unpack_from('<i', m, 36)[0] else '0', '=H' if cy == im.shape[0] else '<H') if part else ''))
        elif ty in (84, 108, 83, 96, 97):
            if ty == 84:
                b = s[2:6]
                if u[13] & 2: a = rnd(dev(s[14], s[15])); c = rnd(dev(s[16], s[17])); paint(rectm(*a, *c), S['bk'], 'TEXT OPAQUE')
            else: b = s[8:12] if not u[5] & 0x100 else None
            if b and b[2] >= b[0]: who[max(0, b[1] - 12):max(0, b[3] + 13), max(0, b[0] - 12):max(0, b[2] + 13)] = -1
            elif ty == 108:
                q = dev(s[2], s[3]).astype(int); who[max(0, q[1] - 60):q[1] + 60, max(0, q[0] - 60):q[0] + 60 * (u[4] + 1)] = -1
    return cv, who, log
