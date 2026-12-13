# ink.py CACHE VECTORLIST ALLLIST KEYDIR SAMPLEDIR : the converter's TIFF under each private-use glyph against (a) the embedded font's outline,
# (b) another code's outline of the same font, (c) the mirror letter in Arial, Times New Roman or Courier New, the best of them.
# Score: overlap / union of the two ink masks in the glyph's box, best of a +-1 pixel shift. Numbers only.
from txt import *
from fonts import stream, entries, sfnt
from collections import Counter, defaultdict
from PIL import Image, ImageDraw, ImageFont
import io, random, warnings; import numpy as np
warnings.simplefilter('ignore'); Image.MAX_IMAGE_PIXELS = None; random.seed(3)
V = open(sys.argv[2]).read().split('\n'); A = open(sys.argv[3]).read().split('\n'); ix = {p: i for i, p in enumerate(A) if p}
kf = {}
for r, d, fs in os.walk(sys.argv[4]):
    for f in fs:
        b, x = os.path.splitext(f)
        if b.isdigit() and x.lower() in ('.tif', '.tiff'): kf[int(b)] = os.path.join(r, f)
for r, d, fs in os.walk(sys.argv[5]):  # older keys: sample-mdi-<s>.tif beside the sample; the sample is found in the list by its bytes
    for f in fs:
        b, x = os.path.splitext(f)
        if x.lower() in ('.tif', '.tiff') and b in ('sample-mdi-34719-1', 'sample-mdi-34719-2', 'sample-mdi-34719-3', 'sample-mdi-34719+34720-1'):
            for i in (185, 186, 187, 346):
                q = [os.path.join(r2, b + '.mdi') for r2, _, f2 in os.walk(sys.argv[5]) if b + '.mdi' in f2]
                if q and open(A[i], 'rb').read() == open(q[0], 'rb').read(): kf.setdefault(i, os.path.join(r, f))
def xform(e):  # device offset before each text record: origins, map mode 1 or 8, world transform (scale + translate)
    o = {}; s = dict(wo=(0, 0), vo=(0, 0), we=(1, 1), ve=(1, 1), mm=1, w=(1, 0, 0, 1, 0, 0)); st = []
    for p, ty, sz in recs(e):
        g = lambda: struct.unpack_from('<2i', e, p + 8)
        if ty == 10: s['wo'] = g()
        elif ty == 12: s['vo'] = g()
        elif ty == 9: s['we'] = g()
        elif ty == 11: s['ve'] = g()
        elif ty == 17: s['mm'] = g()[0] if sz >= 16 else struct.unpack_from('<I', e, p + 8)[0]
        elif ty == 33: st.append(dict(s))
        elif ty == 34: s = st.pop()
        elif ty == 35: s['w'] = struct.unpack_from('<6f', e, p + 8)
        elif ty == 36:
            m = struct.unpack_from('<6fI', e, p + 8); a = s['w']
            if m[6] == 1: s['w'] = (1, 0, 0, 1, 0, 0)
            elif m[6] == 4: s['w'] = m[:6]
            else:
                l, r = (m[:6], a) if m[6] == 2 else (a, m[:6])
                s['w'] = (l[0] * r[0] + l[1] * r[2], l[0] * r[1] + l[1] * r[3], l[2] * r[0] + l[3] * r[2], l[2] * r[1] + l[3] * r[3], l[4] * r[0] + l[5] * r[2] + r[4], l[4] * r[1] + l[5] * r[3] + r[5])
        elif ty in (84, 108): o[p] = (dict(s), st and 0)
    return o
def dev(s, x, y):
    w = s['w']; x, y = x * w[0] + y * w[2] + w[4], x * w[1] + y * w[3] + w[5]
    kx, ky = (s['ve'][0] / s['we'][0], s['ve'][1] / s['we'][1]) if s['mm'] == 8 else (1, 1)
    return (x - s['wo'][0]) * kx + s['vo'][0], (y - s['wo'][1]) * ky + s['vo'][1]
FC = {}
def ft(key, data, px):
    if (key, px) not in FC: FC[key, px] = ImageFont.truetype(data if isinstance(data, str) else io.BytesIO(data), px, layout_engine=ImageFont.Layout.BASIC)
    return FC[key, px]
GC = {}
def glyph(key, data, px, ch):  # boolean mask and its offset from the baseline point
    k = (key, px, ch)
    if k not in GC:
        f = ft(key, data, px); m, off = f.getmask2(chr(ch), mode='1', anchor='ls'); w, h = m.size
        GC[k] = (np.array(m).reshape(h, w) > 0, off) if w and h else None
    return GC[k]
def score(ink, G, x, y):
    if G is None: return None
    m, (ox, oy) = G; h, w = m.shape; best = 0
    for dx in (-1, 0, 1):
        for dy in (-1, 0, 1):
            a = ink[y + oy + dy:y + oy + dy + h, x + ox + dx:x + ox + dx + w]
            if a.shape != m.shape or x + ox + dx < 0 or y + oy + dy < 0: continue
            u = (a | m).sum(); best = max(best, (a & m).sum() / u if u else 0)
    return best
S = '/System/Library/Fonts/Supplemental/'; STD = [S + 'Arial.ttf', S + 'Times New Roman.ttf', S + 'Courier New.ttf', S + 'Arial Bold.ttf', S + 'Times New Roman Bold.ttf']
mir = lambda c: 0x120 - (c & 255)
def uni(b):  # FreeType here looks characters up in a Unicode cmap only: the symbol cmap is relabelled, codes unchanged
    from fontTools.ttLib import TTFont
    t = TTFont(io.BytesIO(b)); c = next(x for x in t['cmap'].tables if x.platformID == 3); c.platEncID = 1; t['cmap'].tables = [c]; o = io.BytesIO(); t.save(o); return o.getvalue()
FT = {}; im = None; cur = None; RES = defaultdict(list); pages = Counter()
def efonts(fi):
    if fi not in FT:
        r = stream(open(V[fi], 'rb').read()); FT[fi] = {em[40:104].decode('utf-16le').split('\0')[0]: uni(sfnt(f)) for p, e, em, f in entries(r[2])} if r else {}
    return FT[fi]
if __name__ == '__main__':
    for fi, pi, t, hd, z in load(sys.argv[1]):
        n = ix[V[fi]]
        if n not in kf or hd[4]: continue
        e = zlib.decompress(z); F = efonts(fi); T = [x for x in text(e) if x[0] == 84 and x[4] and x[4]['face'] in F and x[4]['cs'] == 1 and not x[3] & 16 and all(map(pua, x[1])) and x[10] & 0xffffff == 0 and not x[4]['esc'] and not x[4]['w']]
        if not T: continue
        if cur != n: im = Image.open(kf[n]); cur = n
        im.seek(pi); g = np.array(im.convert('L')); ink = g < 128; X = xform(e); pages[n] += 1
        for x in random.sample(T, min(40, len(T))):
            f = x[4]; s = X[x[9]][0]; px = -f['h']; xx = x[6]
            for c, d in list(zip(x[1], x[2]))[:12]:
                X0, Y0 = dev(s, xx, x[7]); X0, Y0 = round(X0), round(Y0); xx += d
                if c == 0xf020 or s['mm'] != 1 or s['w'][0] != 1: continue
                try:
                    a = score(ink, glyph((fi, f['face']), F[f['face']], px, c), X0, Y0); q = [k for k in x[1] if k not in (c, 0xf020)]
                    if a is None: continue
                    b = score(ink, glyph((fi, f['face']), F[f['face']], px, random.choice(q)), X0, Y0) if q else None
                    sd = [score(ink, glyph(p, p, px, mir(c)), X0, Y0) for p in STD] if 33 <= mir(c) < 127 else [None]
                except OSError: RES[n, 'font size error'].append(0); continue
                RES[n, 'embedded'].append(a); RES[n, 'other code'].append(b) if b is not None else 0
                sd = [v for v in sd if v is not None]; RES[n, 'best standard'].append(max(sd)) if sd else 0
    for n in sorted(pages):
        o = []
        for k in ('embedded', 'other code', 'best standard'):
            q = np.array(RES[n, k] or [0]); o.append('%s n %d median %.3f 10%% %.3f >=0.7: %.3f' % (k, len(RES[n, k]), np.median(q), np.quantile(q, .1), (q >= .7).mean()))
        print(n, 'pages', pages[n], '|', ' | '.join(o), '| size errors', len(RES[n, 'font size error']))
    a = np.concatenate([RES[n, 'embedded'] for n in pages]); print('all', len(a), 'median', np.median(a), '<0.3', (a < .3).mean())
