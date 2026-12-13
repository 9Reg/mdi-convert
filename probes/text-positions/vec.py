# usage: vec.py <list> <pages.pkl>. Vector pages: is there an EXTTEXTOUTW reference point (through origins and world transform; extents ignored)
# on the left edge of a word box (within 3 pixels across, and inside the box or 2 pixels from it down)? Control: the boxes moved 37 pixels. Counts only.
import sys, os, pickle, struct, zlib, collections, bisect
sys.path.insert(0, os.path.dirname(os.path.abspath(sys.argv[0])))
import decode as D, pages
LST = open(sys.argv[1], encoding='utf-8').read().splitlines()
def emf(strip):
    for o in range(0, 64):
        if strip[o] == 0x78 and strip[o + 1] in (1, 0x5e, 0x9c, 0xda):
            try: e = zlib.decompressobj().decompress(strip[o:])
            except zlib.error: continue
            if len(e) > 88 and e[40:44] == b' EMF': return e
def mul(p, q): return (p[0]*q[0]+p[1]*q[2], p[0]*q[1]+p[1]*q[3], p[2]*q[0]+p[3]*q[2], p[2]*q[1]+p[3]*q[3], p[4]*q[0]+p[5]*q[2]+q[4], p[4]*q[1]+p[5]*q[3]+q[5])
def points(e):
    o = 0; I = (1, 0, 0, 1, 0, 0); s = [I, (0, 0), (0, 0)]; st = []; out = []; n = 0
    while o + 8 <= len(e):
        t, z = struct.unpack_from('<II', e, o)
        if z < 8 or o + z > len(e): break
        if t == 36 and z >= 36:
            m = struct.unpack_from('<6f', e, o + 8); md, = struct.unpack_from('<I', e, o + 32)
            s[0] = I if md == 1 else mul(m, s[0]) if md == 2 else mul(s[0], m) if md == 3 else m
        elif t == 35: s[0] = struct.unpack_from('<6f', e, o + 8)
        elif t == 10: s[1] = struct.unpack_from('<ii', e, o + 8)
        elif t == 12: s[2] = struct.unpack_from('<ii', e, o + 8)
        elif t == 33: st.append(list(s))
        elif t == 34 and st:
            k = struct.unpack_from('<i', e, o + 8)[0]
            if k < 0:
                for _ in range(min(-k, len(st))): s = st.pop()
        elif t == 84 and z >= 76:
            x, y = struct.unpack_from('<ii', e, o + 36); m = s[0]
            out.append((m[0]*x + m[2]*y + m[4] - s[1][0] + s[2][0], m[1]*x + m[3]*y + m[5] - s[1][1] + s[2][1]))
        o += z
    return sorted(out)
c = collections.Counter(); frac = []; cache = {}; cur = None
for p in pickle.load(open(sys.argv[2], 'rb')):
    if p['kind'] != 34719: continue
    try: P = D.decode(p['x'], D.text(p['t679']))
    except D.Bad: continue
    if cur != p['f']: cur = p['f']; strips = [s for _, s in pages.pages_of(LST[cur])]
    e = emf(strips[p['p']])
    if not e: c['no EMF'] += 1; continue
    T = points(e); xs = [q[0] for q in T]; c['pages'] += 1; c['records'] += len(T)
    def hit(b, d):
        i = bisect.bisect_left(xs, b[0] + d - 3)
        while i < len(xs) and xs[i] <= b[0] + d + 3:
            if b[1] - 2 <= T[i][1] - 0 <= b[3] + 2: return True
            i += 1
        return False
    if not T: c['pages without EXTTEXTOUTW'] += 1; continue
    # of the records, how many start inside or at the edge of some word box
    B = P['boxes']; n = sum(hit(b, 0) for b in B); k = sum(hit(b, 37) for b in B); c['words'] += len(B); c['words on a record'] += n; c['control'] += k
    r = sum(any(b[0] - 3 <= x <= b[2] + 3 and b[1] - 2 <= y <= b[3] + 2 for b in B) for x, y in T[:400]); c['records asked'] += len(T[:400]); c['records at a word box'] += r
    r = sum(any(b[0] - 3 <= x + 37 <= b[2] + 3 and b[1] - 2 <= y + 137 <= b[3] + 2 for b in B) for x, y in T[:400]); c['records at a word box, control (37, 137 off)'] += r
    frac.append(n / max(1, min(len(T), len(B))))
frac.sort(); print(dict(c)); print('per page words on a record / min(words, records): quartiles', [round(frac[len(frac) * i // 4], 2) for i in (1, 2, 3)])
