# `imgcheck.py CACHE`: the facts behind the PDF mapping. Mask pairs, palette range, alpha, brush patterns, odd rectangles, shrinks; text codes by class. Counts only.
import sys, os, struct, zlib, re
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pages
from collections import defaultdict
C = defaultdict(int); P = defaultdict(set)
def K(*a): C[a] += 1; P[a].add((fi, pi))
def rows(r, ob, oi, w, h, bc):      # indexes, bottom row first
    st = (w * bc + 31) // 32 * 4
    for y in range(abs(h)):
        l = r[oi + y * st:oi + (y + 1) * st]
        yield [l[x >> 3] >> (7 - (x & 7)) & 1 for x in range(w)] if bc == 1 else [l[x >> 1] >> (4 if not x & 1 else 0) & 15 for x in range(w)] if bc == 4 else list(l[:w])
for fi, pi, t, h, z in pages.load(sys.argv[1]):
    e = zlib.decompress(z); p = 0; last = None; tc = 0; bk = 0xffffff; st = []; seqr = []; face = {}; cur = ''
    while p < len(e):
        ty, sz = struct.unpack_from('<II', e, p); r = e[p:p + sz]; p += sz; u = struct.unpack_from('<%dI' % (min(sz, 124) // 4), r)
        if ty == 24: tc = u[2] & 0xffffff
        elif ty == 25: bk = u[2] & 0xffffff
        elif ty == 93:
            pat = r[u[6]:u[6] + 32:4]; n = sum(bin(x).count('1') for x in r[u[6]:u[6] + 32:4]); K('monobrush: ones of 64', n, 'cbBits', u[7])
        elif ty == 82: face[u[2]] = (r[40:104].decode('utf-16le', 'replace').split('\0')[0], r[12 + 23])
        elif ty == 37 and u[2] in face: cur = face[u[2]]
        elif ty in (84, 108):
            nc, op = (u[11], u[13]) if ty == 84 else (u[4], u[5])
            if op & 0x10: K('glyph indices', ty)
            if ty == 84 and nc and not op & 0x10:
                cu = struct.unpack_from('<%dH' % nc, r, u[12]); pu = sum(0xe000 <= c < 0xf900 for c in cu)
                if pu: K('private use: all codes F000..F0FF' if all(0xf000 <= c < 0xf100 for c in cu) else 'private use: mixed', 'all F020..F0FF' if all(0xf020 <= c <= 0xf0ff or not 0xe000 <= c < 0xf900 for c in cu) else 'some below F020 or outside', 'charset', cur[1] if cur else None, 'face like ABCDEF+x' if cur and re.match(r'^[A-Z]{6}\+', cur[0]) else 'face has a common name in it' if cur and re.search('arial|times|helvet|courier|calibri|symbol|wingd', cur[0].lower()) else 'face of digits, hex or short' if cur and re.fullmatch(r'[0-9A-Fa-f_{}-]+|.{1,5}', cur[0]) else 'face other')
        elif ty == 114:
            w, hh = struct.unpack_from('<2i', r, u[21] + 4); b = r[u[23]:u[23] + u[24]]; a = b[3::4]
            K('alphablend: alpha', 'all 255' if set(a) == {255} else 'all 0' if set(a) == {0} else 'mixed', 'premultiplied ok', all(max(b[4 * i:4 * i + 3]) <= b[4 * i + 3] for i in range(len(a))))
        elif ty in (77, 81):
            if ty == 81:
                xd, yd, xs, ys, cx, cy, ob, cb, oi, ci, us, rop, dw, dh = struct.unpack_from('<6i6I2i', r, 24)
            else:
                xd, yd, dw, dh, rop, xs, ys = struct.unpack_from('<4iI2i', r, 24); ob, cb, oi, ci, cx, cy = struct.unpack_from('<4I2i', r, 84)
            w, hh = struct.unpack_from('<2i', r, ob + 4); bc = struct.unpack_from('<H', r, ob + 14)[0]; cu = struct.unpack_from('<I', r, ob + 32)[0]
            nm = {0xCC0020: 'SRCCOPY', 0x8800C6: 'SRCAND', 0xEE0086: 'SRCPAINT', 0x660046: 'SRCINVERT', 0xB8074A: 'PSDPxax'}[rop]
            K('scale', nm, 'bpp', bc, 'shrinks' if dw < cx or dh < cy else '1:1' if (dw, dh) == (cx, cy) else 'enlarges')
            if (xs, ys, cx, cy) != (0, 0, w, abs(hh)): K('odd source rectangle', 'src', xs, ys, cx, cy, 'DIB', w, hh, 'dst', dw, dh, 'bpp', bc, nm)
            if bc <= 8 and cu:
                mx = max(max(x) for x in rows(r, ob, oi, w, hh, bc)); K('palette short: pixel past the table', mx >= cu, 'bpp', bc)
            seqr.append((nm, bc, (xd, yd, dw, dh)))
            if nm == 'SRCAND' and last and last[0] == 'SRCPAINT':
                same = last[1:4] == ((xd, yd, dw, dh), w, hh); v = None
                if same and bc == 8:
                    pal = struct.unpack_from('<%dI' % (cu or 256), r, ob + 40); bad = blk = 0
                    for a, b in zip(last[4], rows(r, ob, oi, w, hh, 8)):
                        for m, i in zip(a, b):
                            if not m and pal[i] & 0xffffff != 0xffffff: bad += 1
                    v = 'picture white where the mask keeps' if not bad else 'picture not white where the mask keeps'
                K('SRCPAINT then SRCAND', 'same rectangle and size' if same else 'differ', 'bpp', bc, v)
            elif nm == 'SRCAND' and bc == 8: K('SRCAND 8 bpp not after SRCPAINT', ty, 'palette greys' , (cu or 256))
            last = (nm, (xd, yd, dw, dh), w, hh, list(rows(r, ob, oi, w, hh, 1)) if bc == 1 and nm == 'SRCPAINT' else None)
    if any(x[0] == 'SRCINVERT' for x in seqr): K('images of the SRCINVERT page', ' '.join('%s/%d%s' % (x[0], x[1], '=' if i and x[2] == seqr[i - 1][2] else '') for i, x in enumerate(seqr) if 'SRCINVERT' in [y[0] for y in seqr[max(0, i - 2):i + 3]]))
for a in sorted(C, key=str): print(C[a], len(P[a]), len({x[0] for x in P[a]}), '|', *a)
