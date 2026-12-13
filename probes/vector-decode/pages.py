# Every vector page of a list of MDI files, as (file index, page index, tags, strip header, inflated EMF).
# `pages.py LIST CACHE` writes CACHE (a pickle, gitignored place only: it holds page content). Prints counts only.
import struct, sys, zlib, pickle

TAGS = (256, 257, 258, 259, 262, 274, 277, 278, 282, 283, 296, 37679, 37681, 37686)
SIZES = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 6: 1, 7: 1, 8: 2, 9: 4, 10: 8, 11: 4, 12: 8}

def ifds(d):
    if d[:4] not in (b'EP*\0', b'II*\0'): raise ValueError('magic')
    off = struct.unpack_from('<I', d, 4)[0]; seen = set()
    while off:
        if off in seen or off + 2 > len(d): raise ValueError('ifd chain')
        seen.add(off); n = struct.unpack_from('<H', d, off)[0]; t = {}
        for i in range(n):
            tag, ty, cnt = struct.unpack_from('<HHI', d, off + 2 + 12 * i)
            sz = SIZES[ty] * cnt; p = off + 10 + 12 * i
            if sz > 4: p = struct.unpack_from('<I', d, p)[0]
            if p + sz > len(d): raise ValueError('tag out of file')
            if tag in (37679, 37681, 37686, 37680): t[tag] = (p, sz)
            elif ty == 3: t[tag] = struct.unpack_from('<%dH' % cnt, d, p)
            elif ty == 4: t[tag] = struct.unpack_from('<%dI' % cnt, d, p)
            elif ty == 5: t[tag] = struct.unpack_from('<%dI' % (2 * cnt), d, p)
        yield t
        off = struct.unpack_from('<I', d, off + 2 + 12 * n)[0]

def pages(path):
    with open(path, 'rb') as f: d = f.read()
    for pi, t in enumerate(ifds(d)):
        if t.get(259) != (34719,): continue
        (o,), (n,) = t[273], t[279]
        s = d[o:o + n]; h = struct.unpack_from('<7I', s)
        z = zlib.decompressobj(); emf = z.decompress(s[28:], h[2] + 1)
        if len(emf) != h[2] or not z.eof: raise ValueError('inflate')
        yield pi, t, h, emf, len(z.unused_data)

def load(cache):
    with open(cache, 'rb') as f:
        while True:
            try: yield pickle.load(f)
            except EOFError: return

if __name__ == '__main__':
    n = b = tail = bad = 0
    with open(sys.argv[2], 'wb') as out:
        for fi, l in enumerate(open(sys.argv[1]).read().split('\n')):
            if not l: continue
            try:
                for pi, t, h, emf, un in pages(l):
                    pickle.dump((fi, pi, t, h, zlib.compress(emf, 1)), out); n += 1; b += len(emf); tail += un > 0
            except Exception as e: bad += 1; print('file', fi, type(e).__name__, e.args[:1] if isinstance(e, ValueError) else '')
    print('pages', n, 'inflated bytes', b, 'pages with bytes after zlib', tail, 'files failed', bad)
