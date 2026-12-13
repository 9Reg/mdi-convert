# summary.py CACHE VECTORLIST : pages by what their text needs; LOGFONT width on embedded fonts. Counts only.
from txt import *
from fonts import stream, entries, sfnt
from collections import Counter, defaultdict
from fontTools.ttLib import TTFont
import io, statistics
L = open(sys.argv[2]).read().split('\n'); PC = Counter(); PF = defaultdict(set); EF = {}; W = Counter(); OTH = Counter()
MET = {'Arial', 'Times New Roman', 'Courier New', 'Helvetica', 'Times', 'Courier'}; SYM = {'Symbol', 'Wingdings', 'Monotype Sorts', 'Marlett'}
for fi, pi, t, h, z in load(sys.argv[1]):
    if fi not in EF:
        r = stream(open(L[fi], 'rb').read()); EF[fi] = {em[40:104].decode('utf-16le').split('\0')[0]: TTFont(io.BytesIO(sfnt(f))) for _, _, em, f in entries(r[2])} if r else {}
    need = set()
    for x in text(zlib.decompress(z)):
        f = x[4]
        if not x[1] or all(c == 32 for c in x[1]): continue
        k = f and known(f['face'])
        if f and f['face'] in EF[fi]:
            need.add('embedded font')
            if f['w'] and x[2] and len(x[1]) > 1:
                tt = EF[fi][f['face']]; o = next(y.cmap for y in tt['cmap'].tables if y.platformID == 3); hm = tt['hmtx'].metrics
                q = [(d, hm[o[c]][0] * -f['h'] / 1000) for c, d in zip(x[1], x[2]) if c in o and hm[o[c]][0]]
                if len(q) > 1 and min(b for _, b in q) > 0:
                    m = statistics.median(a / b for a, b in q); av = tt['OS/2'].xAvgCharWidth; s = f['w'] / (av * -f['h'] / 1000)
                    W['dx ratio / (w / (xAvgCharWidth x h)) within 3%', abs(m / s - 1) < .03] += 1; W['differ by 12% or more: closer is', 'the LOGFONT width' if abs(m / s - 1) < abs(m - 1) else 'unstretched'] += abs(s - 1) >= .12; W['w stretches by 12% or more', abs(s - 1) >= .12] += 1; W['within 10%', abs(m / s - 1) < .1] += 1; W['unstretched: dx ratio within 3% of 1', abs(m - 1) < .03] += 1
        elif f is None: need.add('stock font')
        elif f['cs'] == 2 or k in SYM: need.add('symbol font by name: ' + str(k))
        elif f['cs'] == 128: need.add('charset 128 (Arial Unicode MS)')
        elif k in MET: need.add('named font, metric family Arial / Times / Courier')
        elif k: need.add('named font, other Windows face')
        else: need.add('face not in the list'); OTH[fi, f['face']] += 1
        if x[3] & 16 and not (f and f['face'] in EF[fi]): need.add('glyph indices, font not embedded')
        if not x[2] and len(x[1]) > 1: need.add('no advances')
        if x[8] & 24 == 0: need.add('top aligned')
    if not need: PC['no text'] += 1; continue
    for k in need: PC['any: ' + k] += 1; PF[k].add(fi)
    PC['ONLY embedded fonts' if need == {'embedded font'} else 'embedded and others' if 'embedded font' in need else 'no embedded font'] += 1
for k in sorted(PC): print(PC[k], len(PF.get(k[5:], ())), k)
print(dict(W)); print('faces not in the list: distinct', len({f for _, f in OTH}), 'records', sum(OTH.values()), 'classes', Counter(('subset +' if '+' in f else 'digits' if any(c.isdigit() for c in f) else 'letters', len(f)) for _, f in OTH))
