# Record 123, part 1: `rec123.py CACHE OUT` checks the 32-byte head and the embedded record of every one, and writes the payloads for ptcend.c:
# per payload 8 u32 (file, page, embedded type, cxSrc, cySrc, cbBits, cxDest/cyDest signs, length) + bytes. Prints counts only.
import sys, os, struct, zlib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pages
from collections import Counter
C = Counter(); P = {}; out = open(sys.argv[2], 'wb')
def k(*a): C[a] += 1; P.setdefault(a, set()).add((fi, pi))
for fi, pi, t, h, z in pages.load(sys.argv[1]):
    e = zlib.decompress(z); p = 0
    while p < len(e):
        ty, sz = struct.unpack_from('<II', e, p); r = e[p:p + sz]; p += sz
        if ty != 123: continue
        et, two, oh, ch, op, lp = struct.unpack_from('<6I', r, 8)
        k('head: two, record offset, record length, payload offset', et, two, oh, ch, op)
        k('size == payload offset + payload length', sz == op + lp)
        m = r[oh:oh + ch]; f = struct.unpack_from('<2I4i', m); pl = r[op:]
        if et == 81:    # STRETCHDIBITS: bounds, xDest yDest xSrc ySrc cxSrc cySrc, offBmi cbBmi offBits cbBits usage rop cxDest cyDest
            xd, yd, xs, ys, cx, cy, ob, cb, oi, ci, us, rop, dw, dh = struct.unpack_from('<6i6I2i', m, 24); extra = None
        else:           # STRETCHBLT
            xd, yd, dw, dh, rop, xs, ys = struct.unpack_from('<4iI2i', m, 24)
            xf = struct.unpack_from('<6f', m, 52); bk, us, ob, cb, oi, ci, cx, cy = struct.unpack_from('<6I2i', m, 76); extra = (xf, '0x%06x' % bk)
        k(et, 'embedded type == head type', f[0] == et); k(et, 'embedded size == fixed part + 40 + cbBits, offBmi = fixed part, cbBmi 40, offBits after it', f[1] == ch + 40 + ci and (ob, cb, oi) == (ch, 40, ch + 40))
        k(et, 'rop 0x%08x usage %d' % (rop, us), extra)
        k(et, 'src origin 0,0', (xs, ys) == (0, 0)); k(et, 'cxSrc>0 cySrc>0 cxDest>0 cyDest>0', cx > 0, cy > 0, dw > 0, dh > 0)
        W, H = struct.unpack_from('<I', pl, 64)[0], struct.unpack_from('<I', pl, 60)[0]; comps = struct.unpack_from('<H', pl, 80)[0]
        same = (W, H) == (cx, cy); whole = 'source == picture' if same else 'cx %s, cy %s picture' % tuple('<=>'[(a > b) - (a < b) + 1] for a, b in ((cx, W), (cy, H)))
        k(et, 'source rectangle against the picture:', whole, 'src', (xs, ys) if not same and (xs or ys) and False else '')
        bpp = [q for q in (1, 4, 8, 16, 24, 32) if ((W * q + 31) // 32 * 4) * H == ci]
        k(et, 'cbBits == stride(W, bpp) * H for bpp', tuple(bpp), 'components', comps)
        k(et, 'payload starts PTC+MSHM', pl[:8] == b'PTC+MSHM')
        if not bpp: k(et, 'no bpp: stride(W,24)*H - cbBits', ((W * 24 + 31) // 32 * 4) * H - ci > 0)
        out.write(struct.pack('<8I', fi, pi, et, cx & 0xffffffff, cy & 0xffffffff, ci, (dw > 0) * 2 + (dh > 0), len(pl)) + pl)
for a, n in sorted(C.items(), key=str): print(n, 'records', len(P[a]), 'pages', len({x[0] for x in P[a]}), 'files |', *a)
