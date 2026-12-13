# Coder track 3: max kr (at a nonzero) in the coder.P DC+LP parse, by length-test pass/fail (0x4cd36 pickle).
# usage: krmax.py <probe dir> <s1b pkl> <ref pkl>   (pickles from hpscan.py)
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.argv = ['lp3'] + sys.argv[1:4]
import lp3, coder
from collections import defaultdict
log = []; orig = coder.readmag
def rm(bs, kr, q, first=False):
    vk, mag = orig(bs, kr, q, first); log.append((vk, kr, first)); return vk, mag
coder.readmag = rm
H = defaultdict(lambda: [0, 0]); H2 = defaultdict(lambda: [0, 0])
for g, d, m, b in lp3.GA:
    log.clear(); good = lp3.ok(d, m, b, coder.P)
    # log is refilled by ok's decode; first nonzero excluded for kr
    krs = [kr for vk, kr, f in log if not f]
    mk = max(krs, default=0)
    # kr at the first nonzero after the first symbol with vk >= 7
    H[(g, mk)][0] += good; H[(g, mk)][1] += 1
for (g, mk), (a, n) in sorted(H.items()): print('large' if g else 'small', 'max kr', mk, '%d/%d' % (a, n))
