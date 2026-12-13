"""Tiles whose Y stream is a lone first value (all later bits 0) and chroma counts 0: first value -> the
answer key's pixel values (R,G,B histogram over the tile's middle 8 macroblocks). usage: dclevel.py <base> <page>"""
import sys, struct, glob
import numpy as np
from tiles import strip34720, bands, tiles
from simple import subs
base, pg = sys.argv[1], int(sys.argv[2])
d = strip34720('/m/%s.mdi' % base, pg); B = bands(d)
H, W = struct.unpack_from('<II', d, 60); TW = struct.unpack_from('<H', d, 84)[0]
ref = np.load('/s/out/%s-p%d.npy' % (base, pg))
lv = {}
for bi, b in enumerate(B):
    r0 = H - 16 * (bi + 1)
    if r0 < 0: continue
    for ti, t in enumerate(tiles(b)):
        s = subs(t)
        if s[1][0] or s[2][0]: continue
        bits = ''.join('{:08b}'.format(x) for x in s[0][1])
        if not bits.startswith('100'): continue
        i = 3; vk = 0
        while i < len(bits) and bits[i] == '1': vk += 1; i += 1
        if i + 2 > len(bits) or '1' in bits[i + 2:]: continue
        dc = (vk << 1 | int(bits[i + 1])) + 1
        blk = ref[r0:r0 + 16, ti * TW + 64:ti * TW + 192].reshape(-1, 3)
        if blk.shape[0] < 16 * 128: continue
        lv.setdefault(dc, []).append(blk)
for dc in sorted(lv):
    a = np.concatenate(lv[dc])
    out = []
    for c in range(3):
        v, n = np.unique(a[:, c], return_counts=True); o = np.argsort(-n)[:3]
        out.append(' '.join('%d:%.3f' % (v[j], n[j] / len(a)) for j in o))
    print('DC', dc, 'tiles', len(lv[dc]), '| R', out[0], '| G', out[1], '| B', out[2])
