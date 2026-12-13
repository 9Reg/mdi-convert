"""From dctarget.py's pickle: strip the DC symbol (1 0 0, unary vk, 0, b) and print the remaining bits
beside the target DPCM values (1..15), for tiles with <= <maxnz> nonzero values, grouped by target.
usage: tails.py <base> <page> <maxnz> <n>"""
import sys, pickle
from collections import defaultdict
base, pg, mx, nn = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
L = pickle.load(open('/s/out/%s-p%d-dct.pkl' % (base, pg), 'rb'))
g = defaultdict(set)
for data, tg in L:
    bits = ''.join('{:08b}'.format(x) for x in data)
    if not bits.startswith('100'): continue
    i = 3
    while i < len(bits) and bits[i] == '1': i += 1
    tail = bits[i + 2:].rstrip('0')
    if sum(1 for x in tg[1:] if x) <= mx: g[tuple(tg[1:])].add(tail)
k = 0
for tg in sorted(g, key=lambda t: [abs(x) for x in t]):
    if k >= nn: break
    print(' '.join('%2d' % x if x else ' .' for x in tg), ' | ', ' / '.join(sorted(g[tg]))); k += 1
