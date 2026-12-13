"""For each DC target, find every sequence of per-symbol states (k, kr) under which the Y bits parse exactly to
the target with the unified grammar ('0' = 2^k zeros; '1' + k run bits + sign + GR(kr) magnitude-1; k = 0 is
the same grammar with no run bits), trailing bits all zero. Prints, per tile, the symbol events and the set of
(k, kr) each symbol allows (intersection over solutions is not taken: all solutions listed, capped).
usage: statepath.py <dct.pkl> [maxk] [n tiles shown] [filter: 'fail' = only tiles coder.P decodes wrongly]"""
import sys, pickle
sys.setrecursionlimit(10000)
import coder
MAXK = 4
CAP = 64
STOPNZ = False   # True: a path ends at the last nonzero (trailing zeros need no state)
def bitsof(d): return ''.join('{:08b}'.format(x) for x in d)
deep = [None]
def paths(b, tg):
    """DFS: returns list of [(event, k, kr)] where event = ('z', n) full run or ('nz', run, value, vk)."""
    sols = []; deep[0] = (-1, 0, None); nb = len(b); b = b + '0' * 64   # stripped trailing zeros are real bits
    def go(p, i, acc):
        if len(sols) >= CAP: return
        if i > deep[0][0]: deep[0] = (i, p, list(acc))
        if i >= len(tg) or (STOPNZ and not any(tg[i:])):
            if p >= nb or (STOPNZ and '1' not in b[p:nb]): sols.append(list(acc))
            return
        for k in range(MAXK + 1):
            if p + 40 > len(b): return
            if b[p] == '0':
                n = 1 << k
                seg = tg[i:i + n]
                if all(x == 0 for x in seg):
                    acc.append((('z', len(seg)), k, None)); go(p + 1, i + n, acc); acc.pop()
            if b[p] == '1':
                q = p + 1
                if q + k > len(b): continue
                r = int(b[q:q + k], 2) if k else 0; q += k
                if i + r >= len(tg) or any(tg[i:i + r]) or tg[i + r] == 0: continue
                v = tg[i + r]
                if q >= len(b): continue
                if (b[q] == '1') != (v < 0): continue
                q += 1; m = abs(v) - 1
                for kr in range(MAXK + 1):
                    vk = m >> kr; low = m & ((1 << kr) - 1)
                    code = '1' * vk + '0' + (format(low, '0%db' % kr) if kr else '')
                    seg = b[q:q + len(code)]
                    if seg + '0' * (len(code) - len(seg)) == code:
                        acc.append((('nz', r, v, vk), k, kr)); go(q + len(code), i + r + 1, acc); acc.pop()
    go(0, 0, [])
    return sols
if __name__ == '__main__':
    L = pickle.load(open(sys.argv[1], 'rb'))
    MAXK = int(sys.argv[2]) if len(sys.argv) > 2 else 4
    NS = int(sys.argv[3]) if len(sys.argv) > 3 else 20
    FILT = sys.argv[4] if len(sys.argv) > 4 else ''
    shown = 0; nsol = []
    for data, tg in L:
        if FILT in ('fail', 'none'):
            try: r = coder.decode(data, 16)[0]
            except ValueError: r = None
            if r == tg: continue
        b = bitsof(data).rstrip('0'); S = paths(b, tg); nsol.append(len(S))
        if FILT == 'none':
            if S: continue
            i, p, acc = deep[0]
            if shown < NS:
                shown += 1; print('tg', tg[1:], 'stuck at', i, 'tail', b[p:], 'after', ' '.join(('Z%d' % e[1] if e[0] == 'z' else '%+d' % e[2]) + '@k%d' % k + ('r%d' % kr if kr is not None else '') for e, k, kr in acc[1:]))
            continue
        if shown < NS:
            shown += 1
            print('tg', tg, 'bits', b, 'solutions', len(S))
            for s in S[:6]:
                print('   ', ' '.join(('Z%d' % e[1] if e[0] == 'z' else '%+d/r%d/v%d' % (e[2], e[1], e[3])) + '@k%d' % k + ('r%d' % kr if kr is not None else '') for e, k, kr in s))
    from collections import Counter
    print('tiles', len(nsol), 'solution counts', sorted(Counter(min(x, 9) for x in nsol).items()))
