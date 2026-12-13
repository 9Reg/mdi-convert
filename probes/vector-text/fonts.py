# Fonts in tag 37680: stream() gives the inflated font stream of a file (or None); entries(b) splits it. As a script: fonts.py LIST counts every field over the list.
import os, sys, struct, zlib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from txt import ifds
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
        yield D[j:j + 64].decode('utf-16le').split('\0')[0], (b''.join(M[x * 64:(x + 1) * 64] for x in ch(s, mf)) if z < u(56) else sec(ch(s, fat)))[:z]
def stream(d):
    for t in ifds(d):
        if 37680 in t:
            p, n = t[37680]
            for nm, s in ole(d[p:p + n]):
                if len(s) > 24 and struct.unpack_from('<2I', s) == (1, 1) and struct.unpack_from('<I', s, 12)[0] == 24 and s[24] == 0x78:
                    h = struct.unpack_from('<6I', s); o = zlib.decompressobj(); b = o.decompress(s[24:], 1 << 26)
                    return nm, h, b, o.eof, len(o.unused_data)
def entries(b):  # offsets count from the stream's own start, so from 24 bytes before the inflated data
    p = 0
    while True:
        fs, fo, nx, lo, ls = struct.unpack_from('<5I', b, p); yield p, (fs, fo, nx, lo, ls), b[lo - 24:lo - 24 + ls], b[fo - 24:fo - 24 + fs]
        if nx == 0xffffffff or nx == 0: return
        if nx - 24 <= p: raise ValueError('entry order')
        p = nx - 24
        if p == len(b): return
def eot(f):  # Embedded OpenType header: fixed part, four names, root string (versions as in the W3C submission)
    size, fds, ver, fl = struct.unpack_from('<4I', f); o = 82; names = []
    for i in range(4 + (ver > 0x10000)):
        n, = struct.unpack_from('<H', f, o); names.append(f[o + 2:o + 2 + n]); o += 2 + n + 2 * (i < 4)
    if ver > 0x10000: o -= 0
    return size, fds, ver, fl, names, o
def sfnt(f):
    size, fds, ver, fl, names, o = eot(f); d = f[len(f) - fds:]
    return bytes(x ^ 0x50 for x in d) if fl & 0x10000000 else d
if __name__ == '__main__':
    from collections import Counter
    import io
    from fontTools.ttLib import TTFont
    C = Counter(); L = open(sys.argv[1]).read().split('\n'); fs = 0
    for fi, l in enumerate(L):
        if not l: continue
        try: r = stream(open(l, 'rb').read())
        except Exception as e: C['error ' + type(e).__name__] += 1; continue
        if not r: continue
        nm, h, b, eof, un = r; fs += 1; n = 0; end = 0; gap = 0; H = set()
        C['stream name: ASCII, length', all(ord(x) < 128 for x in nm), len(nm)] += 1; C['header', h[0], h[1], 'raw size is inflated' if h[2] == len(b) else 'differs', h[3:]] += 1; C['zlib ends', eof, un] += 1
        for p, (sz, fo, nx, lo, ls), em, f in entries(b):
            n += 1; C['entry: font offset - entry', fo - 24 - p, 'EMR offset - entry, length', lo - 24 - p, ls] += 1; C['next', 'is font end' if nx - 24 == fo - 24 + sz else 'last: %x' % nx if nx in (0, 0xffffffff) else 'other'] += 1; C['next = stream end' if nx - 24 == len(b) else 'inner'] += 1
            C['EMR', struct.unpack_from('<2I', em), 'handle 1' if struct.unpack_from('<I', em, 8)[0] == 1 else 'other'] += 1; end = fo - 24 + sz; C['LOGFONT charset, outprec, clip, quality, pitch', tuple(em[12 + 20 + 3:12 + 28])] += 1
            q = eot(f); C['EOT size = length', q[0] == len(f), 'version', hex(q[2]), 'flags', hex(q[3]), 'magic', hex(struct.unpack_from('<H', f, 34)[0]), 'charset', f[26]] += 1; C['EOT header end + data = size', q[5] - (len(f) - q[1])] += 1
            face = em[40:104].split(b'\0\0\0')[0].rstrip(b'\0'); C['EOT names: family lengths; family = LOGFONT face', len(q[4][0]) and 1, q[4][0].decode('utf-16le').rstrip(chr(0)) == em[40:104].decode('utf-16le').split(chr(0))[0]] += 1; H.add(face)
            try:
                t = TTFont(io.BytesIO(sfnt(f))); C['sfnt tables', ' '.join(sorted(k for k in t.reader.keys()))] += 1; t['head'], t['hmtx'], t['maxp'], t['loca']
                cm = t['cmap'].tables; C['cmap', tuple((x.platformID, x.platEncID, x.format) for x in cm)] += 1; g = t['glyf']; bad = 0
                for k in t.getGlyphOrder():
                    try: g[k]
                    except Exception: bad += 1
                C['all glyphs parse', bad == 0] += 1; C['unitsPerEm', t['head'].unitsPerEm] += 1; C['fsType', hex(t['OS/2'].fsType)] += 1; cs = set().union(*[x.cmap.keys() for x in cm]); C['cmap codes all F0xx or low', all(0xf000 <= c <= 0xf0ff or c < 256 for c in cs)] += 1
            except Exception as e: C['sfnt parse fails', type(e).__name__] += 1
        C['entries end at stream end', end == len(b)] += 1; C['entries'] += n; C['faces distinct in file', len(H) == n] += 1
    print('files with a font stream', fs)
    for k in sorted(C, key=str): print(C[k], k)
