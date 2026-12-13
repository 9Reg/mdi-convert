# filemap.py CACHE VECTORLIST ALLLIST KEYDIR : file numbers (index in the whole list, counted from 0) of every file with private-use text, and whether a converter TIFF exists for it. Numbers only.
from txt import *
from collections import Counter, defaultdict
V = open(sys.argv[2]).read().split('\n'); A = open(sys.argv[3]).read().split('\n'); ix = {p: i for i, p in enumerate(A) if p}
C = defaultdict(lambda: [0, set(), 0, set()])
for fi, pi, t, h, z in load(sys.argv[1]):
    for x in text(zlib.decompress(z)):
        if x[0] == 84 and x[1] and any(map(pua, x[1])) and not x[3] & 16:
            k = 0 if x[4]['cs'] == 1 else 2; C[fi][k] += 1; C[fi][k + 1].add(pi)
print('listed files found in the whole list', sum(p in ix for p in V if p), 'of', len([p for p in V if p]))
for base in (0, 1):
    print('numbering from', base, [(fi, ix[V[fi]] + base, 'cs1', v[0], len(v[1]), 'cs2', v[2], len(v[3])) for fi, v in sorted(C.items())] if base == 0 else '')
import re
K = []
for dp, dn, fn in os.walk(sys.argv[4]):
    for f in fn:
        m = re.match(r'^(\d{3})\D', f); K.append((int(m.group(1)) if m else None, f.lower().endswith(('.tif', '.tiff')), os.path.basename(dp) == '226'))
print('key files', len(K), 'numbered tiffs', sorted({k[0] for k in K if k[1] and k[0] is not None}), 'in 226/', sum(k[2] for k in K), 'other', sum(k[0] is None for k in K))
