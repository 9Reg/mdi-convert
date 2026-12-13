# What drawing records use before any record set it, the text's font fields, mapping and box, pens, pictures (spec 0001 section 3a, MDI-FORMAT 3.1 to 3.5), over share/NNN.mdi.
# `state.py SHAREDIR [OUT.pkl]`. Counts only; face names only of the standard Windows fonts MDI-FORMAT names.
import os, sys, struct
from collections import Counter, defaultdict
H = os.path.dirname(os.path.abspath(__file__)); sys.path[:0] = [os.path.join(H, '../vector-decode'), os.path.join(H, '../vector-text')]
sys.dont_write_bytecode = True
import pages, fonts
SPEC = {k.lower(): k for k in ('Arial', 'Times New Roman', 'Courier New', 'Wingdings', 'Symbol', 'Tahoma', 'Monotype Sorts', 'Arial Unicode MS')}
N = Counter(); PG = defaultdict(set); FI = defaultdict(set); W = None; V = defaultdict(list); FACES = defaultdict(set)
def add(k, n=1): N[k] += n; PG[k].add(W); FI[k].add(W[0])
DRAW = (43, 42, 54, 62, 64, 76, 77, 81, 84, 85, 86, 87, 88, 89, 91, 92, 108, 114, 123)
def mul(l, r): return (l[0]*r[0]+l[1]*r[2], l[0]*r[1]+l[1]*r[3], l[2]*r[0]+l[3]*r[2], l[2]*r[1]+l[3]*r[3], l[4]*r[0]+l[5]*r[2]+r[4], l[4]*r[1]+l[5]*r[3]+r[5])
def face(r): return r[40:104].decode('utf-16le', 'replace').split('\0')[0]
for fi in range(448):
    F = None
    for pi, t, h, e, un in pages.pages('%s/%03d.mdi' % (sys.argv[1], fi)):
        W = (fi, pi); add('pages')
        if F is None:
            r = fonts.stream(open('%s/%03d.mdi' % (sys.argv[1], fi), 'rb').read()); F = {face(em) for _, _, em, _ in fonts.entries(r[2])} if r and r[1][3] == 24 else set()
        s = dict(fill=None, align=None, bk=None, bkcol=None, txtcol=None, rop=None, str=None, miter=None, pen=None, brush=None, font=None, pos=None, mm=1, we=None, ve=None, wo=None, vo=None, m=(1, 0, 0, 1, 0, 0), borg=None)
        st = []; ob = {}; pos = 0; inp = 0; last = None
        def use(k, what):
            if s[k] is None: add('used before set: %s, %s' % (k, what))
        while pos + 8 <= len(e):
            ty, sz = struct.unpack_from('<2I', e, pos); r = e[pos:pos + sz]; pos += sz; u = lambda o: struct.unpack_from('<I', r, o)[0]
            if ty in (19, 22, 18, 25, 24, 20, 21, 58): s[{19: 'fill', 22: 'align', 18: 'bk', 25: 'bkcol', 24: 'txtcol', 20: 'rop', 21: 'str', 58: 'miter'}[ty]] = u(8)
            elif ty == 13: s['borg'] = struct.unpack_from('<2i', r, 8)
            elif ty in (9, 10, 11, 12): s[{9: 'we', 10: 'wo', 11: 've', 12: 'vo'}[ty]] = struct.unpack_from('<2i', r, 8)
            elif ty == 17: s['mm'] = u(8)
            elif ty == 35: s['m'] = struct.unpack_from('<6f', r, 8)
            elif ty == 36:
                a = struct.unpack_from('<6f', r, 8); m = u(32); add('MODIFYWORLDTRANSFORM mode %d' % m); s['m'] = (1, 0, 0, 1, 0, 0) if m == 1 else a if m == 4 else mul(a, s['m']) if m == 2 else mul(s['m'], a)
            elif ty == 33: st.append(dict(s))
            elif ty == 34: s = st.pop()
            elif ty == 82: ob[u(8)] = ('font', r[12:104], face(r))
            elif ty == 38: ob[u(8)] = ('pen', u(12), struct.unpack_from('<i', r, 16)[0], 'old')
            elif ty == 95: ob[u(8)] = ('pen', u(28), struct.unpack_from('<i', r, 32)[0], 'ext', u(48) if sz >= 52 else 0)
            elif ty in (39, 93): ob[u(8)] = ('brush', u(12))
            elif ty == 40: ob.pop(u(8), None)
            elif ty == 37:
                h_ = u(8)
                if h_ & 0x80000000:
                    k = h_ & 255; add('stock object %d selected' % k); kind = 'brush' if k < 6 or k == 18 else 'pen' if k < 9 or k == 19 else 'font' if 10 <= k <= 17 else 'pal'; s[kind] = ('stock', k)
                elif h_ in ob: s[ob[h_][0]] = ob[h_]
                else: add('selected a free handle')
            elif ty == 27: s['pos'] = 1
            elif ty == 59: inp = 1
            elif ty == 60: inp = 0
            sx = s['m'][0] * ((s['ve'][0] / s['we'][0]) if s['mm'] == 8 and s['ve'] and s['we'] else 1); sy = s['m'][3] * ((s['ve'][1] / s['we'][1]) if s['mm'] == 8 and s['ve'] and s['we'] else 1)
            if ty in DRAW and not (inp and ty not in (62, 64)):
                use('rop', 'any'); 
                if s['mm'] == 8: use('we', 'map mode 8'); use('ve', 'map mode 8'); use('wo', 'map mode 8'); use('vo', 'map mode 8')
            if ty in (86, 91, 62, 67): use('fill', {86: 'POLYGON16', 91: 'POLYPOLYGON16', 62: 'FILLPATH', 67: 'SELECTCLIPPATH'}[ty])
            if ty in (43, 42, 62, 86, 91): use('brush', 'fill')
            if ty in (43, 42, 64, 54, 85, 86, 87, 88, 89, 91, 92) and not (inp and ty != 64): use('pen', 'line')
            if ty == 64: use('miter', 'STROKEPATH'); 
            if ty in (54, 88, 89, 92): use('pos', 'line from the current point')
            if ty in (54, 64, 43, 86, 87, 91, 88, 85) and not (inp and ty != 64) and s['pen'] and s['pen'][0] == 'pen':
                p = s['pen']; st_ = p[1] & 15
                if st_ != 5:
                    add('pen style %d %s drawn with' % (st_, 'geometric' if p[3] == 'ext' and p[1] & 0x10000 else 'cosmetic or CREATEPEN'))
                    if st_ == 6: add('style 6: record %d width %d scale %.3f' % (ty, p[2], sx))
                    if p[2] > 0 and (abs(sx - 1) > 1e-6 or abs(sy - 1) > 1e-6): add('pen with width under a scale'); V['pen device width'].append(round(p[2] * abs(sx), 3)); add('pen: |sx| %s |sy|' % ('=' if abs(abs(sx) - abs(sy)) < 1e-3 else '!='))
                    if p[2] < 0: add('negative pen width')
            if ty in (77, 81, 123): use('str', 'picture')
            if ty in (84, 108):
                if ty == 84: x, y, n, os_, opt = struct.unpack_from('<2i3I', r, 36)
                else: x, y, n, opt = struct.unpack_from('<2i2I', r, 8)
                nm = 'EXT' if ty == 84 else 'SMALL'
                if n == 0: add(nm + ' without characters'); add('%s without characters options %x' % (nm, opt)); continue
                f = s['font']; add(nm + ' drawn'); use('align', nm); use('bk', nm); use('txtcol', nm); use('font', nm)
                if (s['align'] or 0) & 1: use('pos', 'text')
                if s['bk'] in (None, 2): add(nm + ' opaque background'); use('bkcol', nm + ' opaque')
                if opt & 2: add(nm + ' ETO_OPAQUE with characters')
                if f is None or f[0] != 'font': add('text in a stock or no font'); continue
                lf = f[1]; hh, w, esc, ori, wt = struct.unpack_from('<5i', lf); it, ul, so, cs, op, cp, q, pf = lf[20:28]; emb = f[2] in F
                nm2 = 'embedded' if emb else 'named'; add('text ' + nm2)
                V['lfHeight sign ' + nm2].append((hh > 0) - (hh < 0))
                if wt >= 600: add(nm2 + ' weight >= 600')
                add('%s weight %d' % (nm2, wt)) if not emb else 0
                if it: add(nm2 + ' italic')
                if ul: add('underline')
                if so: add('strikeout')
                if w and not emb: add('named with width')
                if hh >= 0: add('%s height %s, %s align %d mm %d bk %s' % (nm2, '0' if hh == 0 else '> 0', nm, s['align'] or 0, s['mm'], s['bk']))
                if s['mm'] == 8: add(nm + ' map mode 8')
                if abs(s['m'][0] - 1) > 1e-6: add(nm + ' world scale')
                add('named: pitch %d family %d' % (pf & 3, pf >> 4)) if not emb else 0
                if not emb:
                    g = 'charset %d' % cs; add('named ' + g); sn = SPEC.get(f[2].lower()); FACES[(pf & 3, pf >> 4)].add(f[2].lower())
                    if sn: add('face %s pitch %d family %d' % (sn, pf & 3, pf >> 4))
                    if f[2].startswith('@'): add('vertical face')
                    V['lfname'].append(f[2].lower())
                if ty == 84:
                    odx = u(72); k = 2 if opt & 0x2000 else 1; dx = struct.unpack_from('<%di' % (n * k), r, odx)[::k]
                    l, tp, rr, b = struct.unpack_from('<4i', r, 8); ext = (u(28), struct.unpack_from('<2f', r, 28)); gm = u(24)
                    if abs(sx - 1) > 1e-3 or abs(sy - 1) > 1e-3:
                        add('EXT under a scale')
                        if sum(dx) > 0 and not esc and n > 3: V['scaled: bounds width / sum Dx / sx'].append((rr - l) / sum(dx) / sx); V['scaled: bounds height / |lfHeight| / sy'].append((b - tp) / abs(hh) / sy if hh else 0); V['scale'].append((round(sx, 3), round(sy, 3)))
                    elif sum(dx) > 0 and not esc and n > 3 and hh: V['unscaled: bounds width / sum Dx'].append((rr - l) / sum(dx)); V['unscaled: bounds height / |lfHeight|'].append((b - tp) / abs(hh))
            if ty in (76, 77, 81, 114, 123):
                if ty == 123: r2 = r[32:]; t2 = u(8)
                else: r2 = r; t2 = ty
                if t2 == 81: dx_, dy_, xs, ys, cxs, cys = struct.unpack_from('<6i', r2, 24); cx, cy = struct.unpack_from('<2i', r2, 72); rop = struct.unpack_from('<I', r2, 68)[0]; o = 48
                else: dx_, dy_, cx, cy, rop = struct.unpack_from('<4iI', r2, 24); xs, ys = struct.unpack_from('<2i', r2, 44); o = 84; cxs, cys = struct.unpack_from('<2i', r2, 100) if t2 in (77, 114) else (cx, cy)
                bt = {81: 'STRETCHDIBITS', 77: 'STRETCHBLT', 76: 'BITBLT', 114: 'ALPHABLEND'}[t2]; nm = bt + (' (123)' if ty == 123 else '')
                if cx < 0 or cy < 0: add(nm + ' negative destination size')
                if cx == 0 or cy == 0: add(nm + ' zero destination size')
                if cxs < 0 or cys < 0: add(nm + ' negative source size')
                if xs < 0 or ys < 0: add(nm + ' negative source origin')
                if ys > 0: add(nm + ' ySrc > 0')
                if ty != 123:
                    ob_, cb = struct.unpack_from('<2I', r, o)
                    if cb:
                        iw, ih = struct.unpack_from('<2i', r, ob_ + 4); bc = struct.unpack_from('<H', r, ob_ + 14)[0]; comp = struct.unpack_from('<I', r, ob_ + 16)[0]
                        add('%s rop %08x %d bpp' % (nm, rop, bc))
                        if ih < 0: add(nm + ' top-down DIB')
                        if comp: add('%s compression %d cbBmi %d masks %s' % (nm, comp, cb, ' '.join('%08x' % v for v in struct.unpack_from('<%dI' % ((cb - 40) // 4), r, ob_ + 40))))
                        if t2 == 81 and (xs + cxs > iw or ys + cys > abs(ih)): add(nm + ' source past the DIB'); add('%s past: xs %d ys %d cys-ih %s cxs-iw %s' % (nm, xs, ys, cys - abs(ih), cxs - iw))
                    elif rop in (0xf00021,): pass
                    else: add('%s rop %08x no bitmap' % (nm, rop))
for k in sorted(N): print('%-70s %8d records %5d pages %4d files' % (k, N[k], len(PG[k]), len(FI[k])))
for k, v in sorted(V.items()):
    if k == 'lfname': print('named faces', len(set(v)), 'ones of MDI-FORMAT', len(set(v) & set(SPEC))); continue
    if isinstance(v[0], tuple) or len(set(v)) < 25: print(k, Counter(v).most_common(25)); continue
    v = sorted(v); print('%-50s n %d min %.3f 1%% %.3f median %.3f 99%% %.3f max %.3f' % (k, len(v), v[0], v[len(v) // 100], v[len(v) // 2], v[-1 - len(v) // 100], v[-1]))
print('faces by pitch and family', {k: len(v) for k, v in sorted(FACES.items())})
