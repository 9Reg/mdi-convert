# codes.py CACHE LIST : per file with private-use charset-1 text: shape of the face names (character classes), code statistics, 37679. Counts only.
from txt import *
from collections import Counter, defaultdict
L = open(sys.argv[2]).read().split('\n')
cl = lambda s: ''.join(sorted({'D' if ch.isdigit() else 'U' if ch.isupper() else 'l' if ch.islower() else '+' if ch in '+' else 'o' for ch in s}))
F = defaultdict(list)
for fi, pi, t, h, z in load(sys.argv[1]):
    r = [x for x in text(zlib.decompress(z)) if x[0] == 84 and x[4] and x[4]['cs'] == 1 and x[1] and all(map(pua, x[1]))]
    if r: F[fi].append((pi, t, r))
for fi in sorted(F):
    P = F[fi]; n = Counter(); faces = Counter(); full = Counter(); fonts = defaultdict(Counter); perpage = Counter(); fp = defaultdict(set)
    for pi, t, r in P:
        for x in r:
            f = x[4]; faces[f['face']] += 1; fp[f['face']].add(pi); n.update(x[1]); fonts[f['face']].update(x[1])
            full['full=face' if f['full'][92:].decode('utf-16le', 'replace').split('\0')[0] == f['face'] else 'full empty' if not any(f['full'][92:220]) else 'full other', 'style/script', any(f['full'][220:284]), any(f['full'][284:348]), 'dv', f['full'][348:356].hex()] += 1
    tot = sum(n.values()); o = sorted(n, key=lambda k: -n[k])
    al = sum(v for k, v in n.items() if chr(k & 255).isalnum() and k & 255 < 128)
    print('f', fi, 'pages', len(P), 'recs', sum(len(r) for _, _, r in P), 'codes', tot, 'distinct', len(n), 'min/max', hex(min(n)), hex(max(n)), 'faces', len(faces), 'face classes', dict(Counter(cl(a) + str(len(a)) for a in faces)), 'pages per face max', max(map(len, fp.values())))
    print('   top codes', [(hex(k - 0xf000), round(n[k] / tot, 3)) for k in o[:8]], 'alnum', round(al / tot, 2), 'space F020', round(n[0xf020] / tot, 3), dict(full) if fi == min(F) else len(full))
