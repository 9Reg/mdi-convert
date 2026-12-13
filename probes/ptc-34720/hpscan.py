# Coder track 2: for Y streams with count > 16 m, every byte offset b (1..len-1) as the HP start: decode count - 16 m
# symbols from b with coder.P (fresh state), exact end test (last nonzero at the last index, ends inside the data, and
# the bits after it are zero). Prints how many offsets pass per tile; saves (tile id, count, data, [b...]) to a pickle. usage: hpscan.py <probe dir> <mdi> <pages> <n tiles> <out.pkl>   (plain python3)
import sys, pickle, random; sys.path.insert(0, sys.argv[1])
import coder, edgefit
edgefit.FULL = 1
E = [e for e in edgefit.edge_tiles(sys.argv[2], sys.argv[3]) if e[0] > 16 * e[2]]
random.seed(4); random.shuffle(E); E = E[:int(sys.argv[4])]
def hp_ok(data, b, n):
    try: v, last = coder.decode(data[b:], n)
    except ValueError: return False
    nz = [i for i, x in enumerate(v) if x]
    if not nz or nz[-1] != n - 1 or last > (len(data) - b) * 8: return False
    return not any((data[b + (i >> 3)] >> (7 - (i & 7))) & 1 for i in range(last, (len(data) - b) * 8))
from collections import Counter
H = Counter(); out = []
for c, data, m, pg in E:
    n = c - 16 * m; bs = [b for b in range(1, len(data)) if hp_ok(data, b, n)]
    H[min(len(bs), 5)] += 1; out.append((c, data, m, bs))
print(sys.argv[2].split('/')[-1][:20], 'tiles', len(E), 'offsets passing per tile:', sorted(H.items()), flush=True)
pickle.dump(out, open(sys.argv[5], 'wb'))
