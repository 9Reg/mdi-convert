"""k sequences left after the kr rule (LS 4, krp0 19, vk 0 -> -1, else +vk) filters the exact parses of each
target tile; prints the tiles with one k sequence (event string, '.' = one zero, 'z' = full run, '+'/'-' =
nonzero (r = run length before it), with k per symbol) and a summary. usage: kseq.py <dct.pkl> [n]"""
import sys, pickle
from collections import Counter
import statepath as SP
SP.STOPNZ = True; SP.CAP = 200000
def krok(seq, LS=4, krp0=19, KRDN=1, KM=80):
    krp = krp0
    for vk, kr in seq:
        if krp >> LS != kr: return False
        krp = max(0, krp - KRDN) if vk == 0 else min(KM, krp + vk)
    return True
def kseqs(d, tg):
    S = SP.paths(SP.bitsof(d).rstrip('0'), tg)
    S = [s for s in S if krok([(e[3], kr) for e, k, kr in s if e[0] == 'nz'])]
    return set(tuple((e[0], e[1] if e[0] == 'nz' else e[1], k) for e, k, kr in s) for s in S)
if __name__ == '__main__':
    L = pickle.load(open(sys.argv[1], 'rb')); n = int(sys.argv[2]) if len(sys.argv) > 2 else 30
    cnt = Counter(); shown = 0
    for d, tg in L:
        K = kseqs(d, tg); cnt[min(len(K), 5)] += 1
        if len(K) == 1 and shown < n:
            s = next(iter(K)); shown += 1
            print(' '.join(('z%d' % x if ev == 'z' else 'N%d' % x) + ':%d' % k for ev, x, k in s[1:]))
    print('k sequences per tile', sorted(cnt.items()))
