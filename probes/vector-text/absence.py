# absence.py CACHE LIST : are the fonts anywhere in the files with charset-1 private-use text? Every byte accounted; every stream and every unused EMF byte searched. Counts only.
from txt import *
from pages import SIZES
from collections import Counter, defaultdict
L = open(sys.argv[2]).read().split('\n'); Q = defaultdict(list)
for fi, pi, t, h, z in load(sys.argv[1]):
    e = zlib.decompress(z)
    if any(x[0] == 84 and x[1] and x[4] and x[4]['cs'] == 1 and all(map(pua, x[1])) for x in text(e)): Q[fi].append(pi)
T = Counter(); mxs = defaultdict(int)
def add(k, n=1): T[k] += n
TAGS = (b'glyf', b'loca', b'cmap', b'hmtx', b'maxp', b'head', b'hhea', b'fpgm', b'CFF ', b'prep', b'cvt ')
VAR = [('xor%02x' % k, bytes(i ^ k for i in range(256))) for k in range(1, 256)] + [('mirror', bytes((0x120 - i) & 255 for i in range(256)))]
VAR = [(n, [g.translate(m) for g in (b'glyf', b'loca', b'hmtx')]) for n, m in VAR]
def search(b, where):
    add(('searched bytes', where), len(b))
    if len(b) < 64: return
    if b'glyf' in b and b'loca' in b: add(('FOUND sfnt tags', where))
    if sum(g in b for g in TAGS) >= 4: add(('FOUND 4 sfnt table tags', where))
    if b'%!PS-Adobe' in b or b'%!FontType' in b: add(('FOUND Type 1', where))
    if b'OTTO\0' in b: add(('FOUND OTTO', where))
    p = -1
    while (p := b.find(b'\0\1\0\0\0', p + 1)) >= 0:  # an sfnt header: table count, search range, four-letter tags
        if p + 28 <= len(b):
            n, sr = struct.unpack_from('>HH', b, p + 4)
            if 4 <= n <= 40 and sr == 16 * (1 << (n.bit_length() - 1)) and all(32 <= c < 127 for c in b[p + 12:p + 16]): add(('FOUND sfnt header', where))
    for n, (g, l, m) in VAR:
        if g in b and l in b and m in b: add(('FOUND masked sfnt tags', n, where))
    p = -1; i = 0
    while (p := b.find(b'\x78', p + 1)) >= 0:
        if p + 2 < len(b) and (0x7800 + b[p + 1]) % 31 == 0 and not b[p + 1] & 32:
            try:
                d = zlib.decompressobj(); o = d.decompress(b[p:], 1 << 24)
                if len(o) > 256:
                    add(('zlib streams inside', where)); add(('zlib bytes inside', where), len(o))
                    if where[:5] != 'zlib:': search(o, 'zlib:' + where)
            except zlib.error: pass
def ole(c):
    u = lambda o: struct.unpack_from('<I', c, o)[0]; ss = 1 << struct.unpack_from('<H', c, 30)[0]; fat = []
    for s in struct.unpack_from('<109I', c, 76)[:u(44)]: fat += struct.unpack_from('<%dI' % (ss // 4), c, (s + 1) * ss)
    def ch(s, t):
        o = []
        while s < len(t) and len(o) <= len(t): o.append(s); s = t[s]
        return o
    sec = lambda l: b''.join(c[(x + 1) * ss:(x + 2) * ss] for x in l)
    D = sec(ch(u(48), fat)); mf = []
    for x in ch(u(60), fat): mf += struct.unpack_from('<%dI' % (ss // 4), c, (x + 1) * ss)
    M = sec(ch(struct.unpack_from('<I', D, 116)[0], fat))
    for j in range(128, len(D), 128):
        if D[j + 66] != 2: continue
        s, z = struct.unpack_from('<II', D, j + 116)
        yield (b''.join(M[x * 64:(x + 1) * 64] for x in ch(s, mf)) if z < u(56) else sec(ch(s, fat)))[:z]
for fi, ps in Q.items():
    d = open(L[fi], 'rb').read(); cov = [(0, 8, 'header')]; off = struct.unpack_from('<I', d, 4)[0]; pi = 0; pages = []
    add('files'); add('file bytes', len(d)); seen = set()
    while off:
        if off in seen: break
        seen.add(off); n = struct.unpack_from('<H', d, off)[0]; cov.append((off, off + 6 + 12 * n, 'ifd')); tg = {}
        for i in range(n):
            tag, ty, cnt, v = struct.unpack_from('<HHII', d, off + 2 + 12 * i); sz = SIZES[ty] * cnt
            add(('tag', tag, 'type', ty)); p = off + 10 + 12 * i
            if sz > 4: p = v; cov.append((v, v + sz, 'tag %d' % tag))
            if ty in (3, 4): tg[tag] = struct.unpack_from('<%d%s' % (cnt, 'HI'[ty - 3]), d, p)
            if tag == 37680:
                b = d[p:p + sz]; search(b, 'tag 37680 whole'); k = 0; S = []
                for s in ole(b): S.append(len(s)); search(s, '37680 streams')
                add(('37680 streams', len(S))); mxs['largest 37680 stream'] = max(mxs['largest 37680 stream'], max(S)); mxs['largest 37680'] = max(mxs['largest 37680'], sz)
            elif tag > 32768 and sz > 64: search(d[p:p + sz], 'tag %d' % tag)
        for o, l in zip(tg[273], tg[279]): cov.append((o, o + l, 'strip %d' % tg[259][0]))
        off = struct.unpack_from('<I', d, off + 2 + 12 * n)[0]; pi += 1
    at = 0; cov.sort()
    for a, b, k in cov:
        if a > at: add('gaps'); add('gap bytes', a - at); add('gap bytes not zero', sum(x != 0 for x in d[at:a])); mxs['largest gap'] = max(mxs['largest gap'], a - at); search(d[at:a], 'gaps')
        if a < at: add('overlaps')
        add(('covered', k), b - a); at = max(at, b)
    add('bytes after the last range', len(d) - at); search(d[at:], 'tail')
USED = {}
for fi, pi, t, h, z in load(sys.argv[1]):
    if fi not in Q: continue
    e = zlib.decompress(z); search(e, 'EMF'); un = []
    for p, ty, sz in recs(e):
        if ty == 70: un.append(('COMMENT data', e[p + 12:p + sz]))
        elif ty == 106: un.append(('EXTESCAPE data', e[p + 16:p + sz]))
        elif ty == 105: un.append(('DRAWESCAPE data', e[p + 16:p + sz]))
        elif ty == 110: un.append(('NAMEDESCAPE data', e[p + 20:p + sz]))
        elif ty in (109, 119): un.append(('FORCEUFIMAPPING' if ty == 109 else 'SETLINKEDUFIS', e[p + 8:p + sz])); add(('ufi', ty, 'bytes zero' if not any(e[p + 8:p + sz]) else 'nonzero', 'size', sz, 'count' , struct.unpack_from('<I', e, p + 8)[0] if ty == 119 else None))
        elif ty == 14: un.append(('EOF data', e[p + 8:p + sz - 4])); un.append(('after EOF', e[p + sz:]))
        elif ty == 1: un.append(('header description and pixel format', e[p + 108 + 24:p + sz]))
        elif ty == 82: un.append(('LOGFONT full name, style, script', e[p + 104:p + sz])); s = e[p + 40:p + 104]; k = next((i for i in range(0, 64, 2) if s[i:i + 2] == b'\0\0'), 64); un.append(('face after its NUL', s[k:])); add(('82 size', sz))
        elif ty == 84:
            n, os_, opt = struct.unpack_from('<3I', e, p + 44); od = struct.unpack_from('<I', e, p + 72)[0]; end = sorted([(os_, os_ + 2 * n), (od, od + 4 * n)]); un.append(('EXTTEXTOUT between fields', e[p + 76:p + end[0][0]] + e[p + end[0][1]:p + end[1][0]] + e[p + end[1][1]:p + sz]))
        elif ty in (81, 76, 77, 80): pass
        add(('EMF bytes', ty), sz)
    for k, b in un: add(('unused', k), len(b)); add(('unused not zero', k), sum(x != 0 for x in b)); mxs['largest ' + k] = max(mxs['largest ' + k], len(b))
    by = defaultdict(bytes)
    for k, b in un: by[k] += b
    for k, b in by.items(): search(b, 'EMF unused: ' + k)
for k in sorted(T, key=str): 
    if not (isinstance(k, tuple) and k[0] == 'EMF bytes'): print(T[k], k)
print('EMF record bytes, 10 largest types', sorted(((v, k[1]) for k, v in T.items() if isinstance(k, tuple) and k[0] == 'EMF bytes'), reverse=True)[:10])
print(dict(mxs))
