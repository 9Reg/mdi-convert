# lang.py CACHE LIST : is the text under the mirror rule language? A letter-pair model trained on the EMF's plain (non private-use) records scores each face:
# the score of its text under the rule, against 200 random permutations of its own letters and against the plain text's own spread. Numbers only.
from txt import *
from collections import Counter, defaultdict
import math, random
mir = lambda c: 32 if c & 255 == 32 else 0x120 - (c & 255)
def sym(o): # one class per letter (case folded), digit, space, other
    return chr(o | 32) if 65 <= o <= 90 or 97 <= o <= 122 else '0' if 48 <= o <= 57 else ' ' if o == 32 else '.'
P = Counter(); U = Counter(); plain = defaultdict(list); F = defaultdict(list); pg = defaultdict(set)
for fi, pi, t, h, z in load(sys.argv[1]):
    for x in text(zlib.decompress(z)):
        f = x[4]
        if not f or not x[1] or x[3] & 16: continue
        if all(map(pua, x[1])) and f['cs'] == 1: F[fi, f['face']].append(x[1]); pg[fi, f['face']].add(pi)
        elif f['cs'] in (0, 1) and all(32 <= c < 256 for c in x[1]):
            s = ''.join(map(sym, x[1])); plain[fi].append(s); s = ' ' + s + ' '
            P.update(zip(s, s[1:])); U.update(s[:-1])
A = 'abcdefghijklmnopqrstuvwxyz0 .'
lp = {(a, b): math.log((P[a, b] + .5) / (U[a] + .5 * len(A))) for a in A for b in A}
def score(S):
    n = s = 0
    for w in S:
        for a, b in zip(w, w[1:]):
            if a.isalpha() and b.isalpha(): s += lp[a, b]; n += 1
    return (s / n, n) if n else (0, 0)
ps = sorted(score(s)[0] for s in plain.values() if score(s)[1] > 100); print('plain text of %d files: pair score min, 10%%, median, max' % len(ps), [round(ps[i], 2) for i in (0, len(ps) // 10, len(ps) // 2, -1)])
random.seed(2); cls = Counter(); cod = Counter(); pgs = defaultdict(set); rows = []
for i, (k, R) in enumerate(sorted(F.items(), key=lambda q: -sum(map(len, q[1])))):
    S = [''.join(sym(mir(c)) for c in r) for r in R]; n = sum(map(len, S)); s, m = score(S); dg = sum(ch == '0' for w in S for ch in w); lt = sum(ch.isalpha() for w in S for ch in w); ls = [c for c in A if c.isalpha()]
    if m >= 20:
        T = [w[:400] for w in S][:400]; s0 = score(T)[0]; better = 0
        for _ in range(200):
            q = ls[:]; random.shuffle(q); tr = str.maketrans(''.join(ls), ''.join(q)); better += score([w.translate(tr) for w in T])[0] >= s0
        c = 'language (beats 200 of 200 permutations, score >= %.1f)' % ps[0] if better == 0 and s >= ps[0] - .05 else 'beats all permutations, low score' if better == 0 else 'fails'
        rows.append((i, k[0], len(pg[k]), n, m, round(s, 2), better, c))
    else: c = 'too few letter pairs: ' + ('digits and points' if dg > lt else 'letters') + (' (1 to 3 codes)' if n < 4 else '')
    cls[c] += 1; cod[c] += n; pgs[c] |= {(k[0], p) for p in pg[k]}
for c in sorted(cls): print('faces', cls[c], 'codes', cod[c], 'pages', len(pgs[c]), '|', c)
for r in rows:
    if not r[-1].startswith('language'): print('face', r)
