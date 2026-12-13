# Shared reader: every text record of a page with its selected font. Prints nothing.
# text(emf) yields (record type, codes, dx or None, options, font dict or None, gm, x, y, align, offset, extra)
import os, sys, struct, zlib, pickle
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'vector-decode'))
from pages import load, ifds
KNOWN = ('Arial','Arial Narrow','Arial Black','Arial Unicode MS','Times New Roman','Courier New','Verdana','Tahoma','Georgia','Trebuchet MS',
 'Symbol','Wingdings','Wingdings 2','Wingdings 3','Webdings','Calibri','Cambria','Cambria Math','Candara','Consolas','Constantia','Corbel','Segoe UI',
 'MS Sans Serif','Microsoft Sans Serif','MS Serif','Lucida Sans Unicode','Lucida Console','Lucida Sans','Comic Sans MS','Impact','Palatino Linotype',
 'Book Antiqua','Bookman Old Style','Century Gothic','Century','Century Schoolbook','Garamond','Helvetica','Times','Courier','Franklin Gothic Medium',
 'Franklin Gothic Book','Monotype Corsiva','MS Mincho','MS Gothic','SimSun','System','Marlett','MT Extra','Estrangelo Edessa','Sylfaen','Haettenschweiler',
 'Arial Rounded MT Bold','Agency FB','Rockwell','Tw Cen MT','Gill Sans MT','MS Reference Sans Serif','MS Outlook','Bookshelf Symbol 7','Monotype Sorts','OCR A Extended','OCR-B','ZapfDingbats')
LK = {k.lower(): k for k in KNOWN}
def face(raw):
    s = raw.decode('utf-16le', 'replace').split('\0')[0]
    return s
def known(s): return LK.get(s.lower())
def recs(e):
    p = 0
    while p < len(e):
        ty, sz = struct.unpack_from('<II', e, p); yield p, ty, sz; p += sz
def lf(r):
    h, w, esc, ori, wt = struct.unpack_from('<5i', r, 12); it, ul, so, cs, op, cp, q, pf = r[32:40]
    return dict(h=h, w=w, esc=esc, ori=ori, wt=wt, it=it, ul=ul, so=so, cs=cs, op=op, cp=cp, q=q, pf=pf, raw=r[40:104], face=face(r[40:104]), full=r[12:])
def text(e):
    fo = {}; cur = None; al = 0; st = []; px = py = 0; col = 0
    for p, ty, sz in recs(e):
        if ty == 82:
            fo[struct.unpack_from('<I', e, p + 8)[0]] = lf(e[p:p + sz])
        elif ty == 37:
            h = struct.unpack_from('<I', e, p + 8)[0]
            if h in fo: cur = fo[h]
            elif h & 0x80000000 and 10 <= (h & 255) <= 17: cur = None
        elif ty == 40: fo.pop(struct.unpack_from('<I', e, p + 8)[0], None)
        elif ty == 22: al = struct.unpack_from('<I', e, p + 8)[0]
        elif ty == 24: col = struct.unpack_from('<I', e, p + 8)[0]
        elif ty == 33: st.append((cur, al, col))
        elif ty == 34: cur, al, col = st.pop()
        elif ty == 27: px, py = struct.unpack_from('<2i', e, p + 8)
        elif ty == 84:
            gm = struct.unpack_from('<I', e, p + 24)[0]; exs = struct.unpack_from('<2f', e, p + 28)
            x, y, n, os_, opt = struct.unpack_from('<2i3I', e, p + 36); odx = struct.unpack_from('<I', e, p + 72)[0]
            pdy = 2 if opt & 0x2000 else 1
            dx = struct.unpack_from('<%di' % (n * pdy), e, p + odx) if odx and n else ()
            yield 84, struct.unpack_from('<%dH' % n, e, p + os_) if n else (), dx[::pdy], opt, cur, (gm,) + exs, x, y, al, p, col
        elif ty == 108:
            x, y, n, opt, gm = struct.unpack_from('<2i3I', e, p + 8); o = p + 36 + (0 if opt & 0x100 else 16)
            c = tuple(e[o:o + n]) if opt & 0x200 else struct.unpack_from('<%dH' % n, e, o)
            yield 108, c, None, opt, cur, (gm,) + struct.unpack_from('<2f', e, p + 28), x, y, al, p, col
pua = lambda c: 0xf000 <= c <= 0xf0ff
