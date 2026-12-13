"""kr after the DC, read from the bits: for DC targets whose first nonzero (position p >= 4, run mode) is
followed by another nonzero, Z = zeros after its sign bit (= 1 + kr when the magnitude is 1). Tabulates
(DC vk, b) -> Z. k at the first nonzero: p 4..7 -> 1, 8..11 -> 2, 12.. -> 3 (NOTES Step 5).
usage: krdc.py <base> <page>"""
import sys, pickle
from collections import defaultdict, Counter
base, pg = sys.argv[1], int(sys.argv[2])
L = pickle.load(open('/s/out/%s-p%d-dct.pkl' % (base, pg), 'rb'))
tab = defaultdict(Counter)
for data, tg in L:
    bits = ''.join('{:08b}'.format(x) for x in data)
    if not bits.startswith('100'): continue
    i = 3; vk = 0
    while i < len(bits) and bits[i] == '1': vk += 1; i += 1
    b = bits[i + 1]; tail = bits[i + 2:]
    nz = [j for j in range(1, 16) if tg[j]]
    if len(nz) < 2 or nz[0] < 4 or abs(tg[nz[0]]) != 1: continue
    p = nz[0]; k = 1 if p < 8 else 2 if p < 12 else 3
    j = tail.find('1')
    if j < 0: continue
    j += 1 + k + 1          # past '1', run bits, sign
    z = 0
    while j < len(tail) and tail[j] == '0': z += 1; j += 1
    tab[(vk, b)][z] += 1
for key in sorted(tab): print('DC vk %d b %s  Z %s' % (key[0], key[1], dict(tab[key])))
