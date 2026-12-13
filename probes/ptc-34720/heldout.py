"""Held-out test of ptcdec.py: the strict end test on files nobody fitted on. Reads a darkscan.py work folder's file list (real
names: keep it in a scratchpad), skips files whose content is in test-media and files over 6 MB, and tests up to 120 random
distinct streams per file, header, component and kind. Prints counts only. usage: heldout.py <darkscan workdir> <test-media> [seconds]"""
import sys, os, json, random, hashlib, glob, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ptcdec as P
from collections import Counter
w, media = sys.argv[1:3]; tmax = float(sys.argv[3]) if len(sys.argv) > 3 else 480
seen = {hashlib.sha256(open(f, 'rb').read()).digest() for f in glob.glob(os.path.join(media, '*.mdi'))}
F = [json.loads(x) for x in open(os.path.join(w, 'files.tsv'))]
F = [f for f in F if 'err' not in f and any(z == 34720 for z, _ in f['codes'])]
random.seed(11); random.shuffle(F); T = Counter(); H = Counter(); bad = Counter(); st = {}; neg = []; nf = skipped = 0; t0 = time.time()
for f in F:
    if time.time() - t0 > tmax: print('stopped at the time limit'); break
    if os.path.getsize(f['p']) > 6 << 20: skipped += 1; continue
    g = hashlib.sha256(open(f['p'], 'rb').read()).digest()
    if g in seen: skipped += 1; continue
    seen.add(g); nf += 1; D = {}
    for h, ci, kind, m, c, x in P.walk(f['p']): D.setdefault((h, ci, kind), {})[c, m, x] = 1
    for k, v in D.items():
        L = list(v); random.shuffle(L)
        for c, m, x in L[:120]:
            ok = P.passes(x, c, m, P.C, neg, st); T[k] += 1; H[k] += ok; bad[f['i']] += not ok
print('files', nf, 'skipped', skipped, 'streams', sum(T.values()), 'pass', sum(H.values()), 'negative zeros', len(neg), 'max', st)
for k in sorted(T): print(hex(k[0]), *k[1:], H[k], T[k])
print('failing files', {i: n for i, n in bad.items() if n})
