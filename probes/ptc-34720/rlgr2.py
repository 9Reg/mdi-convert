"""RLGR decoder with every constant a parameter (MS-RDPRFX RLGR1 shape). Hostile-safe: caps on unary
length and on bits read past the end. Q keys: LS, kp0, krp0 (initial scaled states), UP, DN, UQ, DQ,
KRDN (krp drop when vk == 0), KRT (krp += vk when vk >= KRT), MAP ('rfx': odd -> negative; 'alt': odd ->
positive), KPMAX."""
Q = dict(LS=3, kp0=8, krp0=8, UP=4, DN=6, UQ=3, DQ=3, KRDN=2, KRT=2, MAP='rfx', KPMAX=80, SEP=0, krpg0=8, KRS=0)
# SEP=1: run-mode magnitudes and GR-mode values keep separate kr states (krp0 / krpg0); KRS: krp += vk >> KRS
class Bits:
    __slots__ = ('b', 'n', 'p')
    def __init__(s, b):
        s.b = b; s.n = len(b) * 8; s.p = 0
    def bit(s):
        p = s.p; s.p = p + 1
        if p >= s.n: return 0
        return (s.b[p >> 3] >> (7 - (p & 7))) & 1
    def read(s, k):
        v = 0
        for _ in range(k): v = (v << 1) | s.bit()
        return v
def decode(data, count, q=Q, maxun=256, stop=None):
    """Return (values, bit position after the last nonzero symbol). stop: optional list to compare
    against while decoding; returns None at the first mismatch (fast rejection in searches)."""
    LS = q['LS']; UP = q['UP']; DN = q['DN']; UQ = q['UQ']; DQ = q['DQ']; KM = q['KPMAX']
    KRDN = q['KRDN']; KRT = q['KRT']; alt = q['MAP'] == 'alt'; sep = q['SEP']; KRS = q['KRS']
    bs = Bits(data); out = []; kp = q['kp0']; k = kp >> LS; krp = q['krp0']; kr = krp >> LS; last = 0
    gkrp = q['krpg0'] if sep else None
    lim = bs.n + 64
    while len(out) < count:
        if bs.p > lim: raise ValueError('overrun')
        if sep: kr = krp >> LS
        if k:
            run = 0; full = True
            while not bs.bit():
                run += 1 << k; kp = min(KM, kp + UP); k = kp >> LS
                if len(out) + run >= count: full = False; break
                if bs.p > lim: raise ValueError('overrun')
            if not full:
                out.extend([0] * run); break
            run += bs.read(k)
            out.extend([0] * run)
            if len(out) >= count: break
            sgn = bs.bit()
            vk = 0
            while bs.bit():
                vk += 1
                if vk > maxun: raise ValueError('unary')
            mag = ((vk << kr) | bs.read(kr)) + 1
            if vk == 0: krp = max(0, krp - KRDN)
            elif vk >= KRT: krp = min(KM, krp + (vk >> KRS))
            kr = krp >> LS
            out.append(-mag if sgn else mag); last = bs.p
            kp = max(0, kp - DN); k = kp >> LS
        else:
            vk = 0
            while bs.bit():
                vk += 1
                if vk > maxun: raise ValueError('unary')
            if sep:
                gkr = gkrp >> LS; mag = (vk << gkr) | bs.read(gkr)
                if vk == 0: gkrp = max(0, gkrp - KRDN)
                elif vk >= KRT: gkrp = min(KM, gkrp + (vk >> KRS))
            else:
                mag = (vk << kr) | bs.read(kr)
                if vk == 0: krp = max(0, krp - KRDN)
                elif vk >= KRT: krp = min(KM, krp + (vk >> KRS))
                kr = krp >> LS
            if mag == 0:
                out.append(0); kp = min(KM, kp + UQ); k = kp >> LS
            else:
                h = (mag + 1) >> 1
                if mag & 1: out.append(h if alt else -h)
                else: out.append(-(mag >> 1) if alt else mag >> 1)
                last = bs.p; kp = max(0, kp - DQ); k = kp >> LS
        if stop is not None:
            n = min(len(out), len(stop))
            if out[:n] != stop[:n]: return None
    return out[:count], last
