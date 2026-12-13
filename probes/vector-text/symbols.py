# symbols.py CACHE VECTORLIST ALLLIST KEYDIR SAMPLEDIR : charset-2 records against the converter's TIFF: overlap of the ink with candidate outlines (best of +-3 pixels). Numbers only.
from ink import *
from fontTools.ttLib import TTFont
SD = '/System/Library/Fonts/Supplemental/'; CAND = {}
for k in ('Wingdings', 'Wingdings 2', 'Webdings'):
    if os.path.exists(SD + k + '.ttf'): CAND[k] = (uni(open(SD + k + '.ttf', 'rb').read()), lambda c: c)
CAND['ZapfDingbats (25CF, 25A0)'] = ('/System/Library/Fonts/ZapfDingbats.ttf', lambda c: {0x6c: 0x25cf, 0x6e: 0x25a0}.get(c & 255)); CAND['Symbol'] = ('/System/Library/Fonts/Symbol.ttf', lambda c: {0xb7: 0x2022}.get(c & 255))
CAND['Arial, the low byte as a letter'] = (SD + 'Arial.ttf', lambda c: c & 255)
CAND['Arial mirrored'] = (SD + 'Arial.ttf', lambda c: 0x120 - (c & 255))
WA = {}
for k in ('Wingdings',): t = TTFont(SD + k + '.ttf'); WA[k] = t['OS/2'].usWinAscent / t['head'].unitsPerEm
R = defaultdict(list); nofi = Counter(); cur = None; pg = defaultdict(set)
def big(ink, G, x, y):
    m, (ox, oy) = G; h, w = m.shape; b = 0
    for dx in range(-3, 4):
        for dy in range(-3, 4):
            if x + ox + dx < 0 or y + oy + dy < 0: continue
            a = ink[y + oy + dy:y + oy + dy + h, x + ox + dx:x + ox + dx + w]
            if a.shape == m.shape: b = max(b, (a & m).sum() / (a | m).sum())
    return b
for fi, pi, t, hd, z in load(sys.argv[1]):
    n = ix[V[fi]]
    e = zlib.decompress(z); T = [x for x in text(e) if x[4] and x[4]['cs'] == 2 and x[0] == 84 and x[1] and all(map(pua, x[1]))]
    for x in T: nofi[known(x[4]['face']), n if n in kf else 'no key'] += 1
    if n not in kf or hd[4] or not T: continue
    if cur != n: im = Image.open(kf[n]); cur = n
    im.seek(pi); g = np.array(im.convert('L')).astype(int); ink = g < 128; ink2 = g < 250; X = xform(e)
    for x in T:
        f = x[4]; s = X[x[9]][0]; c = x[1][0]; k = known(f['face'])
        if c & 255 == 32: continue
        if s['mm'] != 1 or abs(s['w'][0] - 1) > 1e-6: R[k, hex(c & 255), 'scaled, not tested'].append(0); continue
        X0, Y0 = map(round, dev(s, x[6], x[7])); px = abs(f['h']); pg[k].add((n, pi))
        R[k, hex(c & 255), 'ink share of the cell'].append(ink2[max(0, Y0 - px):Y0 + px // 4, X0:X0 + px].mean()); R[k, hex(c & 255), 'align %d height neg %s' % (x[8], f['h'] < 0)].append(1)
        base = Y0 + (round(WA.get(k, .9) * px) if x[8] & 24 == 0 else 0)
        for nm, (d, mp) in CAND.items():
            u = mp(c); G = u and glyph(nm, d, px, u)
            if not G: continue
            R[k, hex(c & 255), nm].append(big(ink, G, X0, base))
for k in sorted(R): print(k, 'n', len(R[k]), 'median %.2f' % np.median(R[k]))
print({k: len(v) for k, v in pg.items()}); print(dict(nofi))
