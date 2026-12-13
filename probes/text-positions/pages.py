# Reads every MDI file of a list and caches, per page, the fields the probe needs. The cache holds page text: it is
# written only where the caller says (a scratchpad), and nothing here prints text, names or bytes.
import struct, sys, zlib, pickle
SIZES = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 7: 1}

def pages_of(path):
    """Yields per page a dict: tag -> (type, count, raw bytes)."""
    b = open(path, 'rb').read()
    if b[:4] not in (b'EP\x2a\x00', b'II\x2a\x00'): raise ValueError('magic')
    off = struct.unpack_from('<I', b, 4)[0]; seen = set()
    while off and off not in seen:
        seen.add(off)
        n = struct.unpack_from('<H', b, off)[0]; T = {}
        for i in range(n):
            tag, ty, c = struct.unpack_from('<HHI', b, off + 2 + 12 * i)
            size = SIZES.get(ty, 1) * c
            p = off + 2 + 12 * i + 8
            if size > 4: p = struct.unpack_from('<I', b, p)[0]
            T[tag] = (ty, c, b[p:p + size])
        so = num(T, 273); sl = num(T, 279)
        yield T, (b[so:so + sl] if so is not None else b'')
        off = struct.unpack_from('<I', b, off + 2 + 12 * n)[0]

def num(T, tag):
    if tag not in T: return None
    ty, c, r = T[tag]
    if ty == 3: return struct.unpack_from('<H', r)[0]
    if ty == 4: return struct.unpack_from('<I', r)[0]
    if ty == 5:
        a, d = struct.unpack_from('<II', r); return a / d if d else 0.0
    return None

def text_of(raw):
    v, n = struct.unpack_from('<HI', raw)
    return raw[6:6 + n]

def body_of(raw):
    o = struct.unpack_from('<IIIII', raw)
    d = zlib.decompressobj(); x = d.decompress(raw[20:])
    return o, x, d.unused_data

def load(list_path):
    out = []
    for fi, line in enumerate(open(list_path, encoding='utf-8').read().splitlines()):
        for pi, (T, strip) in enumerate(pages_of(line)):
            if 37681 not in T: continue
            o, x, un = body_of(T[37681][2])
            t = T[37679][2] if 37679 in T else None
            out.append(dict(f=fi, p=pi, kind=num(T, 259), w=num(T, 256), h=num(T, 257), rx=num(T, 282), ry=num(T, 283),
                            t679=t, x=x, outer=o, unused=len(un)))
    return out

if __name__ == '__main__':
    try:
        P = load(sys.argv[1]); pickle.dump(P, open(sys.argv[2], 'wb')); print('pages', len(P))
    except Exception as e: print('error', type(e).__name__, e.__traceback__.tb_lineno)
