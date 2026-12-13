"""Step 13: per page the header u32 at 48, the key colour share (|R - B| or |R - G| > 2) and the tiles with empty chroma
streams (with HP). usage: greyscan.py <base>:<page>[,...]   (Docker; needs <base>-p<pg>.npy and -hp.pkl)"""
import sys, struct, pickle, numpy as np
from tiles import strip34720
for spec in sys.argv[1].split(','):
    b, pg = spec.split(':'); pg = int(pg)
    d = strip34720('/m/%s.mdi' % b, pg)
    if d is None or len(d) < 86: print(spec, 'no strip'); continue
    h48 = struct.unpack_from('<I', d, 48)[0]
    rgb = np.load('/s/out/%s-p%d.npy' % (b, pg)).astype(np.int16)
    col = ((np.abs(rgb[:, :, 0] - rgb[:, :, 2]) > 2) | (np.abs(rgb[:, :, 0] - rgb[:, :, 1]) > 2)).mean()
    dec = pickle.load(open('/s/out/%s-p%d-hp.pkl' % (b, pg), 'rb'))
    g = hp = 0
    for row in dec:
        for s in row:
            if s is None or s[0][1] is None: continue
            if s[1][0] or s[2][0]: continue
            g += 1; hp += s[0][0] > 256
    print('%-28s p%-2d h48 %#x colour share %.4f grey tiles %d with HP %d' % (b, pg, h48, col, g, hp), flush=True)
