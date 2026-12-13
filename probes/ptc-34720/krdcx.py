"""Which krp value right after the DC does each DC target tile allow? Exact parses (statepath) filtered by the
step-7 k rule (kp 16 for the DC, 0 after it; UQ 6, UP 10, DQ 4, DN 14, LS 4); later kr from krp = x, vk == 0
-> -KRDN, else +vk (LS 4). Prints, per DC unary length vk, the x values every tile allows (intersection) and
how many tiles allow each x. usage: krdcx.py <dct.pkl> [KRDN] [LS of kr, default 4]   (plain python3)"""
import sys, pickle
from collections import Counter, defaultdict
import statepath as SP
SP.STOPNZ = True; SP.CAP = 200000
L = pickle.load(open(sys.argv[1], "rb")) if __name__ == "__main__" else []; KRDN = int(sys.argv[2]) if len(sys.argv) > 2 else 1
KLS = int(sys.argv[3]) if len(sys.argv) > 3 else 4
def kok(s):
    kp = 16
    for j, (e, k, kr) in enumerate(s):
        if kp >> 4 != k: return False
        if j == 0: kp = 0; continue
        kp += (6 if k == 0 else 10) if e[0] == 'z' else -(4 if k == 0 else 14)
        kp = max(0, min(80, kp))
    return True
def krx(seq, x):
    krp = x
    for vk, kr in seq:
        if kr is not None and krp >> KLS != kr: return False
        krp = max(0, krp - KRDN) if vk == 0 else min(80, krp + vk)
    return True
if __name__ != "__main__": L = []
by = defaultdict(Counter); ntile = Counter(); inter = {}
for d, tg in L:
    P = [s for s in SP.paths(SP.bitsof(d).rstrip('0'), tg) if kok(s)]
    if not P: continue
    vk0 = P[0][0][0][3]
    seqs = set(tuple((e[3], kr) for e, k, kr in s[1:] if e[0] == 'nz')[:-1] + ((0, None),) for s in P)  # last nz: kr free (trailing)
    ok = {x for x in range(0, 81) if any(krx(q, x) for q in seqs)}
    ntile[vk0] += 1; by[vk0].update(ok); inter[vk0] = inter.get(vk0, set(range(81))) & ok
for vk in sorted(ntile):
    print('DC vk %d: tiles %d, x allowed by all: %s' % (vk, ntile[vk], sorted(inter[vk])))
    print('    x: tiles', sorted((x, c) for x, c in by[vk].items() if c >= ntile[vk] - 3))
