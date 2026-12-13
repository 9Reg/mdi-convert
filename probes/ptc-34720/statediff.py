"""Where does coder.P's state first leave every exact parse? For each target tile: all parses (statepath.paths,
ending at the last nonzero), coder.P's (k, kr) per symbol, and the first symbol where no parse sharing the
coder's state prefix has the coder's state. Groups by (event before, coder state, allowed states).
usage: statediff.py <dct.pkl> [n examples per group]"""
import sys, pickle
from collections import Counter, defaultdict
import coder, statepath as SP
SP.STOPNZ = True; SP.CAP = 100000
L = pickle.load(open(sys.argv[1], 'rb')); NE = int(sys.argv[2]) if len(sys.argv) > 2 else 2
q = coder.P; LS = q['LS']
def ev(e): return 'Z%d' % e[1] if e[0] == 'z' else '%+d(vk%d)' % (e[2], e[3])
grp = Counter(); ex = defaultdict(list); ok = 0; nopath = 0
for data, tg in L:
    b = SP.bitsof(data).rstrip('0'); S = SP.paths(b, tg)
    if not S: nopath += 1; continue
    tr = []; coder.decode(data, 16, q, tr)
    cs = [(kp >> LS, krp >> LS) for _, _, kp, krp in tr]
    live = S; j = 0
    while True:
        if j >= len(cs) or all(len(s) <= j for s in live): break
        k, kr = cs[j]
        nxt = [s for s in live if len(s) > j and s[j][1] == k and (s[j][2] is None or s[j][2] == kr)]
        if not nxt:
            allowed = sorted(set((s[j][1], s[j][2]) for s in live if len(s) > j), key=str)
            prev = live[0][:j]
            key = (ev(prev[-1][0]) if prev else '-', 'at k%d kr%d' % (k, kr), 'want ' + ev(live[0][j][0]), 'allowed %s' % allowed[:6])
            grp[key] += 1
            if len(ex[key]) < NE: ex[key].append(' '.join(ev(e) + '@%d,%s' % (kk, r) for e, kk, r in prev))
            break
        live = nxt; j += 1
    else: ok += 1
    if j >= len(cs) or all(len(s) <= j for s in live): ok += 1
print('tiles', len(L), 'coder state inside a parse throughout', ok, 'no parse', nopath)
for key, c in grp.most_common(30):
    print(c, key)
    for e in ex[key]: print('     ', e)
