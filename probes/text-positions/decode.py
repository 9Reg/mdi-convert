# The whole layout of tag 37681 (README.md), read in order; every length is checked before it is read. Nothing is printed.
import struct, zlib, re

class Bad(Exception): pass

class Reader:
    def __init__(s, b): s.b, s.o = b, 0
    def u(s, f):
        n = struct.calcsize('<' + f)
        if s.o + n > len(s.b): raise Bad('short')
        v = struct.unpack_from('<' + f, s.b, s.o); s.o += n
        return v
    def raw(s, n):
        if n < 0 or s.o + n > len(s.b): raise Bad('short')
        v = s.b[s.o:s.o + n]; s.o += n
        return v

def need(ok, why):
    if not ok: raise Bad(why)

def boxes(r, n):
    """Columns: n x (gap i16, width u16), then n x (gap i16, height u16). A gap counts from the previous box's right
    (bottom) edge; the first from 0."""
    out = []
    for _ in (0, 1):
        v = r.u('hH' * n) if n else (); pos = 0; col = []
        for i in range(n):
            a = pos + v[2 * i]; pos = a + v[2 * i + 1]; col.append((a, pos))
        out.append(col)
    return [(x0, y0, x1, y1) for (x0, x1), (y0, y1) in zip(*out)]

def text(raw):
    """Tag 37679 -> str."""
    need(len(raw) >= 6, 'text head'); v, n = struct.unpack_from('<HI', raw)
    need(v == 1 and n <= len(raw) - 6, 'text head')
    t = raw[6:6 + n]
    if t.endswith(b'\0'): t = t[:-1]
    need(b'\0' not in t, 'text NUL')
    try: return t.decode('utf-8')
    except UnicodeDecodeError: raise Bad('text UTF-8')

def outer(raw, cap=16 << 20):
    need(len(raw) >= 22, 'outer'); o = struct.unpack_from('<IIIiI', raw)
    need(o[0] == 2 and o[2:] == (1, -1, 0) and o[1] <= cap, 'outer head')
    d = zlib.decompressobj(); x = d.decompress(raw[20:], o[1] + 1)
    need(d.eof and not d.unused_data and len(x) == o[1], 'zlib')
    return x

def decode(x, t):
    """x: the inflated 37681; t: 37679's text. Returns a dict; raises Bad."""
    r = Reader(x); P = {}
    P['ver'], c1 = r.u('II'); need(c1 == 64 and P['ver'] in (0x1000002, 0x1010003), 'version')
    P['lcid'], c3 = r.u('II'); need(c3 == 63, 'dword 3')
    P['bounds'] = r.u('4I'); P['rot'], = r.u('I'); P['dpi'] = r.u('II'); P['matrix'] = r.u('6f')
    need(r.u('I')[0] == 40, 'dword 17')
    C, a, b, W, c, d, L, Q, P['conf'] = r.u('9I'); need((a, b, c, d) == (0, 0, 0, 0), 'zero dwords')
    P.update(C=C, W=W, L=L, Q=Q)
    words = [w for w in re.split('[ \r\n]+', t) if w]
    K = t.count('\r')
    need(len(words) == W, 'words'); need(t.count('\n') == L, 'lines'); need(sum(map(len, words)) == C, 'chars')
    P['ffs'] = t.count('\f'); P['K'] = K; P['words'] = words
    n, = r.u('H'); P['n'] = n; P['fonts'] = []
    for i in range(n):
        size, z = r.u('HI'); need(z == 0, 'font zero'); P['fonts'].append(size)
    P['zones'] = boxes(r, K); P['zrot'] = r.raw(K); P['z1'] = r.u('I' * K); P['z2'] = r.u('I' * K)
    P['lines'] = boxes(r, L); P['l4'] = r.u('I' * L)
    P['boxes'] = boxes(r, W); P['wconf'] = r.raw(W); P['cconf'] = r.raw(C); P['cfont'] = r.raw(C)
    P['tail'] = P['ver'] == 0x1010003 and r.o < len(x)
    if P['tail']:
        A, = r.u('H'); P['A'] = [r.u('8I') for _ in range(A)]
        n2, = r.u('I'); need(n2 == n, 'fonts again')
        P['styles'] = []
        for i in range(n):
            if i: need(r.u('H')[0] == i, 'font index')
            P['styles'].append(r.u('IIIHI5H'))
        g, = r.u('H'); P['pics'] = [r.u('4I') for _ in range(g)]
        B, = r.u('H'); P['tables'] = [r.u('8I') for _ in range(B)]
        g, = r.u('H'); P['cells'] = [r.u('4I') for _ in range(g)]
        g, = r.u('H'); need(g == W, 'words again'); P['w16'] = [r.u('IiII') for _ in range(g)]
        P['end'] = r.raw(len(x) - r.o)
    P['left'] = len(x) - r.o
    return P

def layer(P, t):
    """The text layer: [(word text without control characters, box)], plus the line each word is on."""
    out = []; wi = 0; li = 0
    for part in re.split('([ \r\n]+)', t):
        if not part: continue
        if part[0] in ' \r\n': li += part.count('\n'); continue
        out.append((''.join(c for c in part if c >= ' '), P['boxes'][wi], li)); wi += 1
    return out
