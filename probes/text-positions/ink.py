# usage: ink.py <list> <pages.pkl> <bin dir> <temp dir> <out.json> [step [(kinds) [json of [file, page] to run]]]. Every step-th raster page with words: its boxes scored on its decoded pixels.
# Categories: 0 words (through the page matrix), 1 gaps between consecutive words of a line, 2 control: words mirrored through the page
# centre (a half turn), 3 the gaps of the control, 4 (matrix pages only) words without the matrix. Counts only.
import sys, os, pickle, collections, json, subprocess, concurrent.futures as cf, re, threading
sys.path.insert(0, os.path.dirname(os.path.abspath(sys.argv[0])))
import decode as D, geometry as G, pages
LST = open(sys.argv[1], encoding='utf-8').read().splitlines(); BIN, TMP = sys.argv[3], sys.argv[4]
step = int(sys.argv[6]) if len(sys.argv) > 6 else 1
def job(p):
    try:
        t = D.text(p['t679']); P = D.decode(p['x'], t); m = P['matrix']; W, H = p['w'], p['h']; lay = D.layer(P, t)
        ident = m[:4] == (1, 0, 0, 1)
        rows = []; prev = None
        for (w, b, li) in lay:
            x = G.xf(m, b); rows.append((0, x)); rows.append((2, (W - x[2], H - x[3], W - x[0], H - x[1])))
            if not ident: rows.append((4, b))
            if prev and prev[2] == li and b[0] - prev[1][2] >= 2:
                g = (prev[1][2], max(b[1], prev[1][1]), b[0], min(b[3], prev[1][3]))
                if g[3] > g[1]:
                    y = G.xf(m, g); rows.append((1, y)); rows.append((3, (W - y[2], H - y[3], W - y[0], H - y[1])))
            prev = (w, b, li)
        f = os.path.join(TMP, 'boxes.%d.%d.txt' % (p['f'], p['p'])); img = f + '.img'
        open(f, 'w').write(''.join('%d %d %d %d %d\n' % ((c,) + tuple(round(v) for v in b)) for c, b in rows))
        path = LST[p['f']]
        if p['kind'] == 34720: r = subprocess.run([BIN + '/ink34720', path, str(p['p']), f], capture_output=True, text=True, timeout=300)
        else:
            T, strip = list(pages.pages_of(path))[p['p']]
            if p['kind'] == 4 and pages.num(T, 266) == 2: strip = bytes(int('{:08b}'.format(q)[::-1], 2) for q in strip)
            r = subprocess.run([BIN + '/inkbi', str(p['kind']), str(W), str(H), f, img], input=strip, capture_output=True, timeout=300); r.stdout = r.stdout.decode()
        for q in (f, img):
            if os.path.exists(q): os.remove(q)
        return dict(kind=p['kind'], f=p['f'], p=p['p'], rot=P['rot'], ident=ident, out=r.stdout, n=len(lay), tail=P['tail'])
    except Exception as e: return dict(kind=p['kind'], f=p['f'], p=p['p'], rot=-1, ident=True, out='error ' + type(e).__name__, n=0)
ps = [p for p in pickle.load(open(sys.argv[2], 'rb')) if p['kind'] != 34719][::step]
if len(sys.argv) > 7: ps = [p for p in ps if p['kind'] in eval(sys.argv[7])]
if len(sys.argv) > 8: only = {tuple(q) for q in json.load(open(sys.argv[8]))}; ps = [p for p in ps if (p['f'], p['p']) in only]
with cf.ThreadPoolExecutor(6) as ex: R = list(ex.map(job, ps))
json.dump(R, open(sys.argv[5], 'w')); print('done', len(R))
