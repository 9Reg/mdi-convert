"""Coder track 4: the whole 34720 entropy coder in one short function, no test keys (NOTES "Coder track 4").
Start of every stream (DC+LP, HP): k = kr = 1, kp = 8, krp = 4; k = kp >> 4 after a kp update, kr = krp >> 3 after a krp
update. Every magnitude, zero included in the third mode, with unary part vk moves krp by vk - 1, clamped 0..80.
  k > 0:            '0' = 2^k zeros, kp + 10 (max 160); '1' + k run bits + sign + GR(kr) of mag - 1, kp - 14 (min 0)
  k = 0, kr < 3:    '0' = one zero, kp + 6;             '1' + sign + GR(kr) of mag - 1, kp - 4
  k = 0, kr >= 3:   sign + GR(kr) of mag: mag 0 = a zero, kp + 4; else kp - 4 (a negative zero never occurs)
GR(kr) of v: v >> kr ones, '0', kr low bits, MSB first. Sign 1 = negative. Reads past the end give 0.
segment(bits, pos, n) -> (values, pos after them); stream(data, count, m) -> (values, end bit): DC+LP = the first 16 m symbols,
HP the rest from the next byte boundary. C: the constants, for controls.
usage: ptcdec.py <mdi> ...   (compares with allend.py's decode (coder.P) on every substream: values and end bit; plain python3)"""
import sys, os, struct
C = dict(kp0=8, krp0=4, k0=1, kr0=1, run=10, nzk=14, z=6, nz=4, hz=4, hnz=4, ht=3, kmax=160, krmax=80)
MAXUN = 1 << 12
def segment(data, pos, n, c=C, neg=None, st=None):
    N = len(data) * 8; B = int.from_bytes(data, 'big'); lim = N + 64
    def bit():
        nonlocal pos
        p = pos; pos += 1
        return (B >> (N - 1 - p)) & 1 if p < N else 0
    def read(w):
        v = 0
        for _ in range(w): v = v << 1 | bit()
        return v
    def gr():
        vk = 0
        while bit():
            vk += 1
            if vk > MAXUN: raise ValueError('unary')
        if st is not None: st['vk'] = max(st.get('vk', 0), vk); st['kr'] = max(st.get('kr', 0), kr)
        return vk, vk << kr | read(kr)
    kp, krp, k, kr = c['kp0'], c['krp0'], c['k0'], c['kr0']; out = []
    while len(out) < n:
        if pos > lim: raise ValueError('overrun')
        if k:
            if not bit():
                out += [0] * min(1 << k, n - len(out)); kp = min(c['kmax'], kp + c['run']); k = kp >> 4; continue
            out += [0] * min(read(k), n - len(out))
            if len(out) == n: break
            s = bit(); vk, v = gr(); v += 1; kp = max(0, kp - c['nzk'])
        elif kr < c['ht']:
            if not bit(): out.append(0); kp = min(c['kmax'], kp + c['z']); k = kp >> 4; continue
            s = bit(); vk, v = gr(); v += 1; kp = max(0, kp - c['nz'])
        else:
            s = bit(); vk, v = gr()
            if s and not v and neg is not None: neg.append(pos)
            kp = min(c['kmax'], kp + c['hz']) if not v else max(0, kp - c['hnz'])
        out.append(-v if s else v); k = kp >> 4
        krp = min(c['krmax'], max(0, krp + vk - 1)); kr = krp >> 3
    return out, pos
def stream(data, count, m, c=C, neg=None, st=None):
    v, e = segment(data, 0, min(count, 16 * m), c, neg, st)
    if count > 16 * m:
        w, e = segment(data, -(-e // 8) * 8, count - 16 * m, c, neg, st); v += w
    return v, e
def passes(data, count, m, c=C, neg=None, st=None):
    try: v, e = stream(data, count, m, c, neg, st)
    except ValueError: return False
    if not 0 <= len(data) * 8 - e < 8: return False
    if any((data[i >> 3] >> (7 - (i & 7))) & 1 for i in range(e, len(data) * 8)): return False
    return bool(sum(v)) if count <= m else v[-1] != 0
def walk(path):
    """Every nonempty substream of every 34720 page: (header, component, kind, m, count, data)."""
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from mdiwalk import pages
    from tiles import bands, tiles
    from simple import subs
    for pg in pages(path):
        if pg['tags'].get(259, [0])[0] != 34720 or not pg['strips']: continue
        o, l = pg['strips'][0]; d = pg['data'][o:o + l]
        if len(d) < 86 or d[:8] != b'PTC+MSHM': continue
        h = struct.unpack_from('<I', d, 48)[0]; H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
        for b in bands(d):
            tl = tiles(b); nt = len(tl)
            for ti, t in enumerate(tl):
                s = None if isinstance(t, tuple) else subs(t)
                if not s: continue
                edge = ti == nt - 1; w = W - TW * (nt - 1); m = min(TW // 16, (-(-w // 16) + 1) // 2 * 2) if edge else TW // 16
                for ci, (c, x) in enumerate(s):
                    mm = m // 2 if ci else m
                    if c: yield h, 'YUV'[ci], ('edge ' if edge else 'full ') + ('dc' if c <= mm else 'lp' if c <= 16 * mm else 'hp'), mm, c, x
if __name__ == '__main__':
    from collections import Counter
    import coder
    for p in sys.argv[1:]:
        R = Counter(); neg = []; st = {}; mk = {}
        for h, ci, kind, m, c, x in walk(p):
            mk[c, m, x] = mk.get((c, m, x), 0) + 1
        for (c, m, x), n in mk.items():
            R['n'] += n; R['distinct'] += 1; R['pass'] += n * passes(x, c, m, C, neg, st)
            if R['distinct'] % 4 == 0:     # the comparison with coder.P on every 4th distinct stream
                q = dict(coder.P); q['SEGS'] = (16 * m,); q['SEGALIGN'] = 1
                a, _ = coder.decode(x, c, q); R['cmp'] += 1; R['same'] += a == stream(x, c, m)[0]
        print(os.path.basename(p), dict(R), 'negative zeros', len(neg), 'max', st, flush=True)
