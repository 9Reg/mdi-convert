"""DC-only tiles (counts 16,0,0): first value parsed as '100' + unary + 0 + 1 bit; print the remaining bits
beside the answer key's expected DC per macroblock, q_i = round((grey at row 8, col 16i+8) - 128) / step),
as differences q_i - q_(i-1). usage: dctail.py <base> <page> <step> <n> [maxnonzero]"""
import sys, struct
import numpy as np
from tiles import strip34720, bands, tiles
from simple import subs
base, pg, step, n = sys.argv[1], int(sys.argv[2]), float(sys.argv[3]), int(sys.argv[4])
mx = int(sys.argv[5]) if len(sys.argv) > 5 else 99
d = strip34720('/m/%s.mdi' % base, pg); B = bands(d)
H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
ref = np.load('/s/out/%s-p%d.npy' % (base, pg)).astype(float).mean(axis=2)
k = 0
for bi, b in enumerate(B):
    r0 = H - 16 * (bi + 1)
    if r0 < 0: continue
    for ti, t in enumerate(tiles(b)):
        s = subs(t)
        if s[0][0] != 16 or s[1][0] or s[2][0]: continue
        if (ti + 1) * TW > W: continue
        bits = ''.join('{:08b}'.format(x) for x in s[0][1])
        i = 3; vk = 0
        while i < len(bits) and bits[i] == '1': vk += 1; i += 1
        dc = (vk << 1 | int(bits[i + 1])) + 1
        tail = bits[i + 2:].rstrip('0')
        q = np.round((ref[r0 + 8, ti * TW + 8:ti * TW + TW:16] - 128) / step).astype(int)
        df = np.diff(q)
        if np.count_nonzero(df) > mx or not tail: continue
        print('b%d t%d dc %d q0 %d diffs %s tail %s' % (bi, ti, dc, q[0], ''.join('%+d' % x if x else '.' for x in df), tail))
        k += 1
        if k >= n: sys.exit()
