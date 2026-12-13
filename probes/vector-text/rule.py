# rule.py CACHE LIST OUT : the code-to-letter table read off 37679 on the pages where it holds letters; per face agreement. Code points and counts only.
from txt import *
from collections import Counter, defaultdict
import difflib
L = open(sys.argv[2]).read().split('\n'); D = {}
mir = lambda c: chr(32 if c & 255 == 32 else 0x120 - (c & 255))
tab = defaultdict(Counter); ft = defaultdict(Counter); ori = Counter()
for fi, pi, t, h, z in load(sys.argv[1]):
    if 37679 not in t: continue
    if fi not in D: D = {fi: open(L[fi], 'rb').read()}
    a, l = t[37679]; b = D[fi][a:a + l]; s = b[6:].rstrip(b'\0').decode('utf-8')
    if any(pua(ord(c)) for c in s): continue
    g = [(c, (fi, x[4]['face'])) for x in text(zlib.decompress(z)) if x[0] == 84 and x[4] and x[4]['cs'] == 1 and x[1] and all(map(pua, x[1])) for c in x[1] if c & 255 != 32]
    if len(g) < 50: continue
    A = [mir(c) for c, _ in g]; B = [c for c in s if c > ' ']
    for op, i1, i2, j1, j2 in difflib.SequenceMatcher(None, A, B, autojunk=False).get_opcodes():
        # a replaced run counts only when short, so that a line read in another order is not taken for a substitution
        if op == 'equal' or (op == 'replace' and i2 - i1 == j2 - j1 <= 3):
            for k in range(i2 - i1): tab[g[i1 + k][0] & 255][ord(B[j1 + k])] += 1; ft[g[i1 + k][1]]['same' if op == 'equal' else 'diff'] += 1
        elif op == 'replace' and i2 - i1 == 1 and j2 - j1 in (2, 3): tab[g[i1][0] & 255]['+'.join(hex(ord(c)) for c in B[j1:j2])] += 1; ft[g[i1][1]]['one to many'] += 1
        elif op == 'delete' or op == 'replace':
            for k in range(i1, i2): tab[g[k][0] & 255]['unaligned'] += 1; ft[g[k][1]]['unaligned'] += 1
out = open(sys.argv[3], 'w')
ok = Counter()
for c in sorted(tab):
    v = tab[c]; al = {k: n for k, n in v.items() if k != 'unaligned'}; top = sorted(al.items(), key=lambda q: -q[1])[:4]; m = 0x120 - c
    out.write('code %02x mirror %02x n %d unaligned %d top %s\n' % (c, m, sum(v.values()), v['unaligned'], [(hex(k) if isinstance(k, int) else k, n) for k, n in top]))
    r = 'ascii' if m < 0x7f else '80-9f' if 0x7f <= m < 0xa0 else 'a0-ff'
    ok[r, 'codes'] += 1; ok[r, 'top is mirror'] += bool(top) and top[0][0] == m; ok[r, 'n'] += sum(v.values())
    try: w = ord(bytes([m]).decode('cp1252'))
    except UnicodeDecodeError: w = None
    ok[r, 'top is cp1252(mirror)'] += bool(top) and top[0][0] == w
out.write(str(dict(ok)) + '\n')
for i, (k, v) in enumerate(sorted(ft.items(), key=lambda q: -sum(q[1].values()))): out.write('face %d file %d %s\n' % (i, k[0], dict(v)))
