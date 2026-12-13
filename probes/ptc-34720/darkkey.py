"""Key levels of darkscan.py's flat macroblocks (3x3 of DC-only grey tiles, one DC d): histogram of the key's central 8x8
pixels per d, all three channels, beside the two DC formulas of darkscan.level. usage: darkkey.py <mdi> <tif>  (Docker, Pillow)"""
import sys, os, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from collections import Counter, defaultdict
from PIL import Image
import numpy as np
Image.MAX_IMAGE_PIXELS = 1 << 28
import coder, darkscan
from mdiwalk import pages
from tiles import bands, tiles
im = Image.open(sys.argv[2]); R = defaultdict(Counter); near = defaultdict(Counter)
for pg in pages(sys.argv[1]):
    if (pg['tags'].get(259) or [0])[0] != 34720 or not pg['strips']: continue
    o, l = pg['strips'][0]; d = pg['data'][o:o + l]
    h = struct.unpack_from('<I', d, 48)[0]; H, W = struct.unpack_from('<II', d, 60); tw = struct.unpack_from('<H', d, 84)[0]
    n = tw // 16; nt = -(-W // tw); cache = {}; rows = []
    for b in bands(d):
        row = [None] * (nt * n)
        for t, s in enumerate(tiles(b)[:nt]):
            if isinstance(s, tuple): break
            if s not in cache: cache[s] = darkscan.tile_dc(s, n, coder)
            if cache[s]: row[t * n:(t + 1) * n] = cache[s]
        rows.append(row)
    im.seek(pg['index']); a = np.asarray(im.convert('RGB'))
    if a.shape[:2] != (H, W): print('p%d shape differs' % pg['index']); continue
    for r in range(1, len(rows) - 1):
        for m in range(1, nt * n - 1):
            v = rows[r][m]
            if v is None or any(rows[y][x] != v for y in (r - 1, r, r + 1) for x in (m - 1, m, m + 1)): continue
            y0 = H - 16 * (r + 1) + 4; x0 = 16 * m + 4
            if y0 < 0 or x0 + 8 > W: continue
            for c in range(3): R[h, v, c].update(a[y0:y0 + 8, x0:x0 + 8, c].ravel().tolist())
for (h, v) in sorted({k[:2] for k in R}):
    x = v * h / 65536; A, B = darkscan.level(h, v)
    print('0x%x d %d | A %d B(floor) %d B(toward 0) %d%s | %s' % (h, v, A, B, max(0, min(255, 128 + int(x / 1.28))), ' *' if A != B else '',
          ' | '.join('RGB'[c] + ' ' + ' '.join('%d:%d' % g for g in R[h, v, c].most_common(4)) for c in range(3))))
