# `score.py ALL.pkl TEST-MEDIA PIX.bin [file[:page],...] [-v] [opt=value ...]`: plays keyed vector pages and scores them against the converter's TIFF page, per kind of record. Counts only.
# The keys are TEST-MEDIA/mdi2tif/<sample>.tif (files 185, 186, 187, 346 of the share list) and TEST-MEDIA/vm-keys/NNN.tif. PIX.bin is ptcpix's output.
import sys, os, struct, zlib
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '../vector-decode'))
import pages, numpy as np
from PIL import Image
from play import play
from collections import defaultdict
Image.MAX_IMAGE_PIXELS = None
OLD = {185: 'sample-mdi-34719-1', 186: 'sample-mdi-34719-2', 187: 'sample-mdi-34719-3', 346: 'sample-mdi-34719+34720-1'}
NEW = (24, 69, 126, 127, 137, 192, 196, 199, 202, 208, 212, 216, 217, 231, 249, 321, 335, 362, 419, 421,
       12, 52, 189, 215, 239, 242, 245, 313, 349)
_im = {}
def key(tm, fi, pi):
    if fi not in _im: _im.clear(); _im[fi] = Image.open(tm + ('/mdi2tif/%s.tif' % OLD[fi] if fi in OLD else '/vm-keys/%03d.tif' % fi))
    _im[fi].seek(pi); return np.asarray(_im[fi].convert('RGB'))
class Pix:
    def __init__(s, path):
        s.f = open(path, 'rb'); s.ix = defaultdict(list)
        while (h := s.f.read(16)): fi, pi, W, H = struct.unpack('<4I', h); s.ix[fi, pi].append((s.f.tell(), W, H)); s.f.seek(3 * W * H, 1)
    def page(s, fi, pi):
        for o, W, H in s.ix.get((fi, pi), []): s.f.seek(o); yield np.frombuffer(s.f.read(3 * W * H), np.uint8).reshape(H, W, 3)
def ctl(im, c): return {None: im, 'flip': im[::-1], 'bgr': im[:, :, ::-1], 'mirror': im[:, ::-1], 'both': im[::-1, ::-1]}[c]
def load(cache, want):
    for fi, pi, t, h, z in pages.load(cache):
        if want(fi, pi): yield fi, pi, t, zlib.decompress(z)
def rot(cv, r): return np.rot90(cv, {0: 0, 90: 3, 180: 2, 270: 1}[r])      # clockwise by r degrees
if __name__ == '__main__':
    al, tm, px = sys.argv[1:4]; sel = None; opt = {}; verb = 0
    for a in sys.argv[4:]:
        if '=' in a: k, v = a.split('='); opt[k] = v if k in ('scale', 'ctl', 'r123', 'ab', 'abr', 'mono') else float(v) if '.' in v else int(v)
        elif a == '-v': verb = 1
        else: sel = [tuple(map(int, x.split(':'))) for x in a.split(',')]
    P = Pix(px); T = defaultdict(lambda: np.zeros(5, np.int64)); np_ = 0
    for fi, pi, t, h, z in pages.load(al):
        if fi not in OLD and fi not in NEW or sel is not None and (fi,) not in sel and (fi, pi) not in sel: continue
        K = key(tm, fi, pi); r = h[4]; K = rot(K, (360 - r) % 360); H, W = K.shape[:2]; np_ += 1; it = P.page(fi, pi)
        cv, who, log = play(zlib.decompress(z), W, H, opt, lambda b: ctl(next(it), opt.get('ctl'))); d = np.abs(cv.astype(int) - K).max(2)
        for ri, what, n, bb in log:
            m = who == ri; nm = int(m.sum())
            if not nm: continue
            x = d[m]; k = ' '.join(q for q in what.split(' ') if '->' not in q); c = [int((x > v).sum()) for v in (0, 2, 16)]
            if verb: print(fi, pi, ri, what, 'box', *map(int, bb), 'owned', nm, 'wrong %d >2 %d >16 %d' % tuple(c), 'max', int(x.max()))
            T[k] += [1, nm] + c
        for k, m in (('(never painted: white)', who == 0), ('(text boxes, not scored)', who < 0)): x = d[m]; T[k] += [1, m.sum()] + [(x > v).sum() for v in (0, 2, 16)]
        if verb: m = who >= 0; print('page', fi, pi, 'rot', r, 'scored', int(m.sum()), 'wrong', int((d[m] > 0).sum()), '>16', int((d[m] > 16).sum()))
    print('pages', np_)
    for k in sorted(T): print('%-58s records %d px %d wrong %d >2 %d >16 %d' % (k, *T[k]))
