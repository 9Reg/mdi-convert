"""34720 entropy coder written from the hand-read rules (NOTES Step 6), not rlgr2's rule space.
One grammar (GR='signmag'): '0' = a run of 2^k zeros (one zero at k = 0); '1' + k run bits + sign (1 = negative)
+ magnitude GR(kr) (mag = ((vk << kr) | kr bits) + 1). State kp, krp scaled by 2^LS. k: zero at k = 0 -> kp += UQ,
full run -> += UP, nonzero at k = 0 -> -= DQ, at k > 0 -> -= DN. kr: vk == 0 -> krp -= KRDN, else KRMODE.
KLS: scale of krp (default LS). KRDC: krp = vk + KRDC after the DC (step 7: KLS 3, KRDC 3).
DDC: decrement of kp after the first symbol (the DC) instead of DN/DQ (step 7: 16 = k state 0 after the DC).
SEGS: optional boundaries where the state resets (kpS/krpS); SEGRST 'both' (default), 'k' or 'kr' picks which state
resets; SEGALIGN 1 starts each segment on a byte boundary. SEGDC 0 keeps the DC rules (DDC, KRDC) to the stream's first symbol only (default 1: every segment's first). GR='mapped' keeps the old step-4 GR mode.
Step 8 defaults: KPMAX 128 (k up to 8; 80 capped k at 5), kr 'tab:0,1,2,3,4' (vk 0 -> -1, vk >= 1 -> + vk - 1):
still 1268/1268 DC targets, and 81 of 81 DC+LP-only Y streams (count 17..255) end exactly at count - 1.
Step 9 test keys (absent by default; defaults unchanged): FZK (kp after a leading full run on a segment's first symbol),
LUP, LKP (kp after leading run r), LRN (length of leading run r, None = 2^k), FNZA (kp after the first nonzero from k).
Step 10 test keys: K1 (the segment's first symbol is coded with k >= K1, whatever kp0), NZKP (kp after the first nonzero: an int, or f(leading runs, k, kp after the DDC) -> kp).
Coder track 2: test keys KRDCC, KRDCF (kr state after the first nonzero, see krdc()); module attribute LASTP = bit position after the last decoded symbol (any value, zero runs included).
Coder track 4 defaults: HT 3 (at k = 0 and kr >= HT a symbol is sign + GR(kr) of the magnitude itself, zeros included), HUQ 4 / HDQ 4 (kp
of a zero / nonzero there), KRM 80 (cap on krp); test keys HKZ, HKR (callables: krp after a zero / nonzero there); NEGZ counts
negative zeros. HT=99 KRM=10**9 gives back the old coder.P. ptcdec.py is the same coder in its short form.
Coder track 3 test keys (callables, absent by default): KUPF(event, kp, krp, vk) -> kp replaces the k update (event 'z0' zero at
k = 0, 'run' full run, 'nz0' nonzero at k = 0, 'nzk' nonzero at k > 0; vk None for zeros; not for a segment's first nonzero);
KRUF(krp, vk, mag) -> krp replaces kr_update for non-first nonzeros; KRZF(krp, event) -> krp after a zero symbol or run;
MAGF(bs, kr, q) -> (vk, mag) replaces readmag for non-first nonzeros (escapes).
Coder track 1 test keys: KRCAP (cap on the kr increment of the 'tab:' mode), OVR ({symbol index: (kp, krp)} forced state), ESC (unary escape, readmag), SEGAL (alignment per SEGS boundary), SEGRSTS (reset kind per boundary: 'both', 'k', 'kr', 'none'), KRDCM ((lo, hi, KRMODE) used for symbols at index lo..hi-1).
Step 10 defaults (NOTES Step 10): kp0 8 with the first symbol coded at k >= 1 (K1 1) replaces kp0 16 + DDC 16: every
nonzero takes DN, the first leading full run leaves kp 18; KPMAX 160 (k up to 10); KRDC fires on the first nonzero
(FIRSTNZ 1). Still 1268/1268 DC targets and 81/81 DC+LP-only streams; HP 671/720 on sample-mdi-34720-1 p0.
Hostile-safe: unary capped (MAXUN), reads past the end return 0, overrun cap.
decode(data, count, P, trace) -> (values, bit pos after last nonzero); trace gets (index, bitpos, kp, krp).
usage (target fit): coder.py <dct.pkl> [n shown]   (plain python3; pickle = dctarget.py output)"""
import sys, pickle
from collections import Counter, defaultdict
P = dict(LS=4, KLS=3, KRDC=3, kp0=8, K1=1, krp0=8, UP=10, DN=14, UQ=6, DQ=4, KPMAX=160, FIRSTNZ=1, KRMODE='tab:0,1,2,3,4', GKR=0, GR='signmag', KRDN=1, HT=3, HUQ=4, HDQ=4, KRM=80)
NEGZ = [0]
MAXUN = 1 << 12    # largest seen 253 (coder track 4)
class Bits:
    __slots__ = ('b', 'n', 'p')
    def __init__(s, b): s.b = b; s.n = len(b) * 8; s.p = 0
    def bit(s):
        p = s.p; s.p = p + 1
        return 0 if p >= s.n else (s.b[p >> 3] >> (7 - (p & 7))) & 1
    def read(s, k):
        v = 0
        for _ in range(k): v = (v << 1) | s.bit()
        return v
    def unary(s):
        vk = 0
        while s.bit():
            vk += 1
            if vk > MAXUN: raise ValueError('unary')
        return vk
def kr_update(krp, vk, q):
    m = q['KRMODE']
    if vk == 0: return max(0, krp - q['KRDN'])
    if m == 'half': return min(q['KPMAX'], krp + (vk >> 1))
    if m == 'rfx': return min(q['KPMAX'], krp + vk) if vk > 1 else krp      # MS-RDPRFX shape (decrement = KRDN)
    if m == 'full': return min(q['KPMAX'], krp + vk)
    if m == 'none': return krp
    if m.startswith('tab:'):                  # step 8: increment by table for vk = 1, 2, ... (last entry + (vk - len) beyond)
        t = [int(x) for x in m[4:].split(',')]
        inc = t[vk - 1] if vk <= len(t) else t[-1] + vk - len(t)
        if 'KRCAP' in q: inc = min(inc, q['KRCAP'])       # coder track 1 test: cap on the kr increment
        return min(q['KPMAX'], krp + inc)
    return m(krp, vk)
def krdc(vk, q):
    """kr state after a segment's first nonzero: vk + KRDC. Coder track 2 test keys: KRDCC (cap on it), KRDCF (callable
    vk -> krp, replaces the rule)."""
    if 'KRDCF' in q: return q['KRDCF'](vk)
    r = vk + q['KRDC']
    return min(r, q['KRDCC']) if 'KRDCC' in q else r
def readmag(bs, kr, q, first=False):
    """Magnitude: unary vk + kr bits (mag = ((vk << kr) | bits) + 1). Coder track 1 test key ESC = (U, mode, B): after U
    ones the unary stops (no 0); mode 0: vk = U + B-bit value; 1: mag = B-bit value + 1 + (U << kr) (no kr bits);
    2: vk = U + Exp-Golomb(0) value. ESCNF 1: ESC skips a segment's first nonzero. Returns (vk for the kr update, mag)."""
    e = q.get('ESC')
    if first and q.get('ESCNF'): e = None
    if not e: vk = bs.unary(); return vk, ((vk << kr) | bs.read(kr)) + 1
    U, mode, B = e; vk = 0
    while vk < U and bs.bit(): vk += 1
    if vk < U: return vk, ((vk << kr) | bs.read(kr)) + 1
    if mode == 0: vk = U + bs.read(B); return vk, ((vk << kr) | bs.read(kr)) + 1
    if mode == 1: return U, (U << kr) + bs.read(B) + 1
    z = 0
    while not bs.bit():
        z += 1
        if z > 24: raise ValueError('expgolomb')
    vk = U + ((1 << z) | bs.read(z)) - 1; return vk, ((vk << kr) | bs.read(kr)) + 1
def decode(data, count, q=P, trace=None):
    LS = q['LS']; KLS = q.get('KLS', LS); KM = q['KPMAX']; KRM = q.get('KRM', 1 << 30)
    bs = Bits(data); out = []; kp = q['kp0']; krp = q['krp0']; last = 0; lim = bs.n + 64; nsym = 0; nnz = 0
    FN = q.get('FIRSTNZ', 0)      # step 8 test: 1 = the DC rules (DDC, KRDC) fire on a segment's first nonzero, not its first symbol
    segs = [b for b in q.get('SEGS', ()) if b < count] + [count]; si = 0   # SEGS: boundaries where the state resets
    while len(out) < count:
        if bs.p > lim: raise ValueError('overrun')
        if len(out) >= segs[si]:
            si += 1; rs = q.get('SEGRST', 'both'); skp, skr = kp, krp
            if rs in ('both', 'k'): kp = q.get('kpS', q['kp0'])
            if rs in ('both', 'kr'): krp = q.get('krpS', q['krp0'])
            nsym = 0 if q.get('SEGDC', 1) else 99; nnz = 0
            al = q.get('SEGALIGN', 0); al = 8 if al == 1 else al    # step 8: segment starts on a byte (1 = 8 bits)
            if 'SEGAL' in q: al = q['SEGAL'][si - 1] if si - 1 < len(q['SEGAL']) else 0; al = 8 if al == 1 else al   # coder track 1 test: per boundary
            if 'SEGRSTS' in q and si - 1 < len(q['SEGRSTS']): rs = q['SEGRSTS'][si - 1]; kp, krp = skp, skr   # undo, then per-boundary reset
            if 'SEGRSTS' in q and si - 1 < len(q['SEGRSTS']):
                if rs in ('both', 'k'): kp = q.get('kpS', q['kp0'])
                if rs in ('both', 'kr'): krp = q.get('krpS', q['krp0'])
            if al: bs.p = -(-bs.p // al) * al
        end = segs[si]; nsym += 1
        first = (nnz == 0 and nsym < 99) if FN else nsym == 1
        if 'OVR' in q and len(out) in q['OVR']:     # coder track 1 test: force (kp, krp) at a symbol index (None = keep)
            okp, okr = q['OVR'][len(out)]; kp = kp if okp is None else okp; krp = krp if okr is None else okr
        krp = min(krp, KRM); k = kp >> LS; kr = krp >> KLS
        if nsym == 1 and 'K1' in q: k = max(k, q['K1'])   # step 10 test: the first symbol is coded with k >= K1
        if trace is not None: trace.append((len(out), bs.p, kp, krp))
        if k:
            if not bs.bit():
                n = 1 << k
                if nnz == 0 and 'LRN' in q and nsym <= len(q['LRN']) and q['LRN'][nsym - 1] is not None: n = q['LRN'][nsym - 1]   # step 9 test
                n = min(n, end - len(out)); out.extend([0] * n); kp = min(KM, kp + q['UP'])
                if 'KUPF' in q and nnz: kp = max(0, min(KM, q['KUPF']('run', kp - q['UP'], krp, None)))   # coder track 3 test
                if 'KRZF' in q and nnz: krp = q['KRZF'](krp, 'run')
                if nsym == 1 and 'FZK' in q: kp = q['FZK']        # step 9 test: state after a leading full run
                if nnz == 0 and 'LUP' in q: kp = min(KM, kp - q['UP'] + q['LUP'])   # step 9 test: UP before the first nonzero
                if nnz == 0 and 'LKP' in q and nsym <= len(q['LKP']): kp = q['LKP'][nsym - 1]   # step 9 test: kp after leading run r
                continue
            run = bs.read(k); n = min(run, end - len(out)); out.extend([0] * n)
            if len(out) >= end: continue
            sgn = bs.bit(); vk, mag = q['MAGF'](bs, kr, q) if 'MAGF' in q and not first else readmag(bs, kr, q, first)
            krp0_ = krp
            krp = krdc(vk, q) if first and 'KRDC' in q else kr_update(krp, vk, q if 'KRDCM' not in q or not q['KRDCM'][0] <= len(out) < q['KRDCM'][1] else dict(q, KRMODE=q['KRDCM'][2]))
            if 'KRUF' in q and not first: krp = max(0, q['KRUF'](krp0_, vk, mag))      # coder track 3 test
            out.append(-mag if sgn else mag); last = bs.p; kp0_ = kp; kp = max(0, kp - (q['DDC'] if first and 'DDC' in q else q['DN'])); nnz += 1
            if 'KUPF' in q and not first: kp = max(0, min(KM, q['KUPF']('nzk', kp0_, krp, vk)))   # coder track 3 test
            if first and 'FNZA' in q: kp = max(0, (k << LS) + q['FNZA'])     # step 9 test: kp after the first nonzero from k alone
            if first and 'NZKP' in q: kp = q['NZKP'](nsym - 1, k, kp) if callable(q['NZKP']) else q['NZKP']   # step 10 test
        else:
            if 'HT' in q and kr >= q['HT']:      # coder track 4: k = 0 and kr >= HT: sign, then GR(kr) of the magnitude itself (zeros included)
                sgn = bs.bit(); vk = bs.unary(); mag = (vk << kr) | bs.read(kr)
                f4 = first
                if mag == 0:
                    out.append(0); kp = min(KM, kp + q['HUQ']); krp = q['HKZ'](krp) if 'HKZ' in q else kr_update(krp, vk, q)
                    if sgn: NEGZ[0] += 1
                    continue
                krp = q['HKR'](krp, vk, kr) if 'HKR' in q else kr_update(krp, vk, q); last = bs.p; nnz += 1
                kp = max(0, kp - q['HDQ']); out.append(-mag if sgn else mag); continue
            if q['GR'] == 'signmag':          # '0' = one zero; '1' + sign + GR(kr) magnitude (run mode, k = 0)
                if not bs.bit():
                    out.append(0); kp = min(KM, kp + q['UQ'])
                    if 'KUPF' in q and nnz: kp = max(0, min(KM, q['KUPF']('z0', kp - q['UQ'], krp, None)))   # coder track 3 test
                    if 'KRZF' in q and nnz: krp = q['KRZF'](krp, 'z0')
                    continue
                sgn = bs.bit(); vk, mag = q['MAGF'](bs, kr, q) if 'MAGF' in q and not first else readmag(bs, kr, q, first)
                krp0_ = krp
                krp = krdc(vk, q) if first and 'KRDC' in q else kr_update(krp, vk, q if 'KRDCM' not in q or not q['KRDCM'][0] <= len(out) < q['KRDCM'][1] else dict(q, KRMODE=q['KRDCM'][2]))
                if 'KRUF' in q and not first: krp = max(0, q['KRUF'](krp0_, vk, mag))      # coder track 3 test
                out.append(-mag if sgn else mag); last = bs.p; kp0_ = kp; kp = max(0, kp - (q['DDC'] if first and 'DDC' in q else q['DQ'])); nnz += 1
                if 'KUPF' in q and not first: kp = max(0, min(KM, q['KUPF']('nz0', kp0_, krp, vk)))   # coder track 3 test
                if first and 'FNZA' in q: kp = max(0, q['FNZA'])
                if first and 'NZKP' in q: kp = q['NZKP'](nsym - 1, 0, kp) if callable(q['NZKP']) else q['NZKP']   # step 10 test
                continue
            g = q['GKR']; vk = bs.unary(); mag = (vk << g) | bs.read(g)
            if mag == 0: out.append(0); kp = min(KM, kp + q['UQ'])
            else:
                out.append((mag + 1) >> 1 if mag & 1 else -(mag >> 1)); last = bs.p; kp = max(0, kp - q['DQ'])
    global LASTP; LASTP = bs.p      # coder track 2: bit position after the count-th symbol (read by DC-only tests)
    return out[:count], last
def fit(L, q=P, show=0):
    good = 0; groups = Counter(); ex = defaultdict(list)
    for data, tg in L:
        tr = []
        try: r, _ = decode(data, 16, q, tr)
        except ValueError: r = None
        if r == tg: good += 1; continue
        if r is None: groups['error'] += 1; continue
        i = next(j for j in range(16) if r[j] != tg[j])
        st = [s for s in tr if s[0] <= i][-1]          # state at the symbol covering index i
        mode = 'run' if st[2] >> q['LS'] else 'gr'
        prev = tg[i - 1] if i else None
        key = (mode, st[2] >> q['LS'], st[3] >> q['LS'], 'prev0' if prev == 0 else 'prevnz', 'want %d' % tg[i])
        groups[key] += 1
        if len(ex[key]) < show:
            bits = ''.join('{:08b}'.format(x) for x in data).rstrip('0')
            ex[key].append('i %d tg %s dec %s bits %s' % (i, tg, r, bits))
    return good, groups, ex
if __name__ == '__main__':
    L = pickle.load(open(sys.argv[1], 'rb')); ns = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    good, groups, ex = fit(L, P, ns)
    print('exact %d / %d' % (good, len(L)))
    for key, c in groups.most_common(25):
        print(c, key)
        for e in ex[key]: print('   ', e)
