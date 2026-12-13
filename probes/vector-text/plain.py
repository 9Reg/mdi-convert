# plain.py CACHE VECTORLIST ALLLIST KEYDIR SAMPLEDIR : plain text in named fonts against the converter's TIFF, drawn with this machine's copy of the font.
# Top-aligned: the baseline shift that fits best, in pixels, from y + round(winAscent x size). No advances: the shift of the last glyph from the pen summed with
# rounded or unrounded advances. Named symbol fonts: overlap with the local Wingdings. Numbers only.
import sys; from ink import *
from fontTools.ttLib import TTFont
S = '/System/Library/Fonts/Supplemental/'; TT = {}
def std(f):
    k = known(f['face']); k = {'Helvetica': 'Arial', 'Times': 'Times New Roman'}.get(k, k)
    if not k: return None
    b, i = f['wt'] >= 600, f['it']
    for s in ((' Bold Italic' if b and i else ' Bold' if b else ' Italic' if i else ''),):
        p = S + k + s + '.ttf'
        if os.path.exists(p):
            if p not in TT: t = TTFont(p); TT[p] = (t['head'].unitsPerEm, t['OS/2'].usWinAscent, t['OS/2'].usWinDescent, {c: t['hmtx'].metrics[g][0] for c, g in (t.getBestCmap() or {}).items()}, t['hhea'].ascent)
            return p
def best(ink, G, x, y, rx, ry):
    m, (ox, oy) = G; h, w = m.shape; b = (-1, 0, 0)
    for dx in rx:
        for dy in ry:
            if x + ox + dx < 0 or y + oy + dy < 0: continue
            a = ink[y + oy + dy:y + oy + dy + h, x + ox + dx:x + ox + dx + w]
            if a.shape != m.shape: continue
            u = (a | m).sum(); s = (a & m).sum() / u if u else 0
            if (s, -abs(dx) - abs(dy)) > (b[0], -abs(b[1]) - abs(b[2])): b = (s, dx, dy)
    return b
R = defaultdict(list); im = None; cur = None; npg = defaultdict(set)
for fi, pi, t, hd, z in load(sys.argv[1]):
    n = ix[V[fi]]
    if n not in kf or hd[4]: continue
    e = zlib.decompress(z); T = [x for x in text(e) if x[4] and x[1] and not x[3] & 16 and x[10] & 0xffffff == 0 and not x[4]['esc'] and std(x[4]) and (x[4]['cs'] != 2) and x[4]['w'] == 0 and not any(map(pua, x[1]))]
    if not T: continue
    if cur != n: im = Image.open(kf[n]); cur = n
    im.seek(pi); ink = np.array(im.convert('L')) < 128; X = xform(e)
    for x in random.sample(T, min(60, len(T))):
        f = x[4]; s = X[x[9]][0]; p = std(f); up, wa, wd, adv, ha = TT[p]
        if s['mm'] != 1 or abs(s['w'][0] - 1) > 1e-6 or len(x[1]) > 100: continue
        px = -f['h'] if f['h'] < 0 else f['h'] * up / (wa + wd); ppem = round(px)
        if ppem < 12: continue
        X0, Y0 = dev(s, x[6], x[7]); X0, Y0 = round(X0), round(Y0); al = x[8]; base = Y0 + (round(wa * px / up) if al & 24 == 0 else 0)
        kind = ('EXT' if x[0] == 84 else 'SMALL') + (' top' if al & 24 == 0 else ' baseline'); c = x[1][0]
        if c in adv and c != 32:
            G = glyph(p, p, ppem, c)
            if G:
                q = best(ink, G, X0, base, range(-2, 3), range(-8, 9))
                if q[0] >= .5: R[kind, 'first glyph dy'].append(q[2]); R[kind, 'first glyph dx'].append(q[1])
                R[kind, 'first glyph overlap'].append(q[0]); npg[kind].add((n, pi)); R[kind, 'overlap at dx, dy within 1'].append(best(ink, G, X0, base, range(-1, 2), range(-1, 2))[0])
        if not x[2] and len(x[1]) > 8 and all(k in adv for k in x[1]) and x[1][-1] not in (32, 46, 44, 45, 105, 108):
            G = glyph(p, p, ppem, x[1][-1])
            if G:
                for nm, w in (('linear', sum(adv[k] for k in x[1][:-1]) * px / up), ('rounded', sum(round(adv[k] * ppem / up) for k in x[1][:-1])), ('hinted', sum(round(ft(p, p, ppem).getlength(chr(k))) for k in x[1][:-1]))):
                    q = best(ink, G, round(X0 + w), base, range(-12, 13), range(-2, 3)); R[kind, 'last glyph: ' + nm + ' |dx|<=1'].append(q[0] >= .5 and abs(q[1]) <= 1); R[kind, 'last glyph: ' + nm + ' overlap >= .5'].append(q[0] >= .5); R[kind, 'last glyph: chars'].append(len(x[1]))
for k in sorted(R):
    q = np.array(R[k]); print(k, 'n', len(q), 'median %.2f' % np.median(q), 'mean %.3f' % q.mean(), dict(Counter(map(int, q)).most_common(7)) if 'glyph d' in k[1] else '')
print({k: (len(v), len({a for a, _ in v})) for k, v in npg.items()})
