# Strict EMF parser + parameter census: `strict.py CACHE OUT.json`. Every record of every page: exact size, offsets and counts in bounds,
# values defined by [MS-EMF] (S64), handles live, SAVEDC/RESTOREDC and path brackets balanced. Counts and structure only, no text, no names.
import sys, os, struct, zlib, json
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pages
from collections import defaultdict
C = defaultdict(int); P = defaultdict(set); F = defaultdict(set)
NAMES = {}
for x in """1:HEADER 9:SETWINDOWEXTEX 10:SETWINDOWORGEX 11:SETVIEWPORTEXTEX 12:SETVIEWPORTORGEX 13:SETBRUSHORGEX 14:EOF 17:SETMAPMODE
18:SETBKMODE 19:SETPOLYFILLMODE 20:SETROP2 21:SETSTRETCHBLTMODE 22:SETTEXTALIGN 24:SETTEXTCOLOR 25:SETBKCOLOR 27:MOVETOEX 28:SETMETARGN
29:EXCLUDECLIPRECT 30:INTERSECTCLIPRECT 33:SAVEDC 34:RESTOREDC 35:SETWORLDTRANSFORM 36:MODIFYWORLDTRANSFORM 37:SELECTOBJECT 38:CREATEPEN
39:CREATEBRUSHINDIRECT 40:DELETEOBJECT 42:ELLIPSE 43:RECTANGLE 48:SELECTPALETTE 54:LINETO 58:SETMITERLIMIT 59:BEGINPATH 60:ENDPATH
61:CLOSEFIGURE 62:FILLPATH 64:STROKEPATH 67:SELECTCLIPPATH 70:COMMENT 75:EXTSELECTCLIPRGN 76:BITBLT 77:STRETCHBLT 81:STRETCHDIBITS
82:EXTCREATEFONTINDIRECTW 84:EXTTEXTOUTW 85:POLYBEZIER16 86:POLYGON16 87:POLYLINE16 88:POLYBEZIERTO16 89:POLYLINETO16 91:POLYPOLYGON16
92:POLYDRAW16 93:CREATEMONOBRUSH 95:EXTCREATEPEN 98:SETICMMODE 100:SETCOLORSPACE 106:EXTESCAPE 108:SMALLTEXTOUT 109:FORCEUFIMAPPING
114:ALPHABLEND 115:SETLAYOUT 119:SETLINKEDUFIS 123:COMPRESSED""".split():
    a, b = x.split(':'); NAMES[int(a)] = b
FIXED = {9: 16, 10: 16, 11: 16, 12: 16, 13: 16, 14: 20, 17: 12, 18: 12, 19: 12, 20: 12, 21: 12, 22: 12, 24: 12, 25: 12, 27: 16, 28: 8, 29: 24,
         30: 24, 33: 8, 34: 12, 35: 32, 36: 36, 37: 12, 38: 28, 39: 24, 40: 12, 42: 24, 43: 24, 48: 12, 54: 16, 58: 12, 59: 8, 60: 8, 61: 8,
         62: 24, 64: 24, 67: 12, 98: 12, 100: 12, 109: 16, 115: 12}
ENUM = {17: {1, 2, 3, 4, 5, 6, 7, 8}, 18: {1, 2}, 19: {1, 2}, 20: set(range(1, 17)), 21: {1, 2, 3, 4}, 67: {1, 2, 3, 4, 5}, 98: {1, 2, 3, 4}}
STOCKNAME = {0: 'WHITE_BRUSH', 1: 'LTGRAY_BRUSH', 2: 'GRAY_BRUSH', 3: 'DKGRAY_BRUSH', 4: 'BLACK_BRUSH', 5: 'NULL_BRUSH', 6: 'WHITE_PEN', 7: 'BLACK_PEN',
             8: 'NULL_PEN', 10: 'OEM_FIXED_FONT', 11: 'ANSI_FIXED_FONT', 12: 'ANSI_VAR_FONT', 13: 'SYSTEM_FONT', 14: 'DEVICE_DEFAULT_FONT',
             15: 'DEFAULT_PALETTE', 16: 'SYSTEM_FIXED_FONT', 17: 'DEFAULT_GUI_FONT', 18: 'DC_BRUSH', 19: 'DC_PEN'}
ROPN = {0xCC0020: 'SRCCOPY', 0xEE0086: 'SRCPAINT', 0x8800C6: 'SRCAND', 0x660046: 'SRCINVERT', 0x440328: 'SRCERASE', 0x330008: 'NOTSRCCOPY',
        0x1100A6: 'NOTSRCERASE', 0xC000CA: 'MERGECOPY', 0xBB0226: 'MERGEPAINT', 0xF00021: 'PATCOPY', 0xFB0A09: 'PATPAINT', 0x5A0049: 'PATINVERT',
        0x550009: 'DSTINVERT', 0x42: 'BLACKNESS', 0xFF0062: 'WHITENESS', 0xB8074A: 'PSDPxax', 0xE20746: 'DSPDxax', 0xAC0744: 'SPSDxax', 0xCA0749: 'DPSDxax', 0xAA0029: 'NOP'}
def ropn(r): return ROPN.get(r & 0xFFFFFF, '0x%06X' % (r & 0xFFFFFF)) + (' hi=0x%02X' % (r >> 24) if r >> 24 else '')
def K(*a):
    k = '|'.join(str(x) for x in a); C[k] += 1; P[k].add((fi, pi)); F[k].add(fi)
def fault(ty, why): K('FAULT', NAMES.get(ty, ty), why)
def up4(n): return (n + 3) & ~3
def colc(c):
    hi = c >> 24; return ('rgb' if hi == 0 else 'hi=%02x' % hi) + (' black' if c & 0xffffff == 0 else ' white' if c & 0xffffff == 0xffffff else ' grey' if (c & 255) == (c >> 8 & 255) == (c >> 16 & 255) else ' colour')
def wc(w): return w if w in (0, 1) else '>1'
def dib(ty, r, fixed, ob, cb, oi, ci, usage):
    """the DIB inside r; returns (w, h, bpp, desc) or None when there is none"""
    if not (ob or cb or oi or ci): return None
    if ob < fixed or ob + cb > len(r): fault(ty, 'bmi out of record'); return None
    if oi < ob + cb or oi + ci > len(r): fault(ty, 'bits out of record or before bmi end'); return None
    if up4(oi + ci) != len(r): fault(ty, 'record size != end of bits')
    if oi != ob + cb: K('dib', NAMES[ty], 'gap between bmi and bits', oi - ob - cb)
    hs, w, h, pl, bc, co, si, xp, yp, cu, im = struct.unpack_from('<IiiHHIIiiII', r, ob)
    if hs != 40: K('dib', NAMES[ty], 'header size', hs)
    if pl != 1: fault(ty, 'planes %d' % pl)
    nc = (cu or 1 << bc) if bc <= 8 else (3 if co == 3 else cu)
    if usage > 2: fault(ty, 'usage %d' % usage)
    want = 40 + nc * (2 if usage == 1 else 4)
    if cb != want: K('dib', NAMES[ty], 'cbBmi - (40 + table)', cb - want, 'bpp', bc, 'comp', co, 'clrUsed', cu, 'usage', usage)
    st = ((abs(w) * bc + 31) // 32 * 4); need = st * abs(h)
    if co in (0, 3) and ci != need: K('dib', NAMES[ty], 'cbBits against stride*h', 'less' if ci < need else 'more', 'multiple of stride' if st and ci % st == 0 else 'not')
    tab = ''
    if bc == 1 and usage == 0:
        t = [x & 0xffffff for x in struct.unpack_from('<%dI' % nc, r, ob + 40)]
        tab = 'table ' + ','.join('black' if x == 0 else 'white' if x == 0xffffff else 'other' for x in t)
    elif bc <= 8: tab = 'table n=%s' % ('full' if nc == 1 << bc else 'short' if nc < 1 << bc else 'over')
    if bc == 32 and ty == 114: tab = 'alpha'
    if co == 3: tab = 'masks ' + ','.join('%x' % x for x in struct.unpack_from('<3I', r, ob + 40))
    return w, h, bc, 'bpp %d comp %d %s usage %d %s' % (bc, co, 'top-down' if h < 0 else 'bottom-up', usage, tab)
def poly16(ty, r, off, n): return struct.unpack_from('<%dh' % (2 * n), r, off)
def xfc(m):
    a, b, c, d, e, f = m
    if b or c: return ('rot90' if a == d == 0 else 'rotate/shear') + (' mirrored' if a * d - b * c < 0 else '')
    return ('mirror ' if a * d < 0 else 'rot180 ' if a < 0 else '') + ('scale' if (abs(a), abs(d)) != (1, 1) else '') + (' uniform' if abs(a) == abs(d) != 1 else '') + (' translate' if e or f else '') or 'identity'
COMMON = {'arial', 'times new roman', 'courier new', 'symbol', 'wingdings', 'verdana', 'tahoma', 'calibri', 'cambria', 'georgia', 'trebuchet ms',
          'comic sans ms', 'garamond', 'ms sans serif', 'microsoft sans serif', 'webdings', 'century gothic', 'arial narrow', 'arial black', 'lucida console', 'lucida sans unicode', 'impact', 'palatino linotype', 'book antiqua', 'bookman old style', 'arial unicode ms', 'marlett', 'cambria math', 'consolas', 'segoe ui', 'mt extra', 'wingdings 2', 'wingdings 3', 'ms gothic', 'simsun', 'ms mincho', 'franklin gothic medium', 'helvetica', 'courier', 'times', 'system', 'terminal', 'ms serif', 'small fonts', 'fixedsys'}

def page(e):
    n = len(e)
    if n < 108 or struct.unpack_from('<I', e)[0] != 1: fault(1, 'no header'); return
    nh = struct.unpack_from('<H', e, 56)[0]; hs = struct.unpack_from('<I', e, 4)[0]
    nd, od = struct.unpack_from('<2I', e, 60)
    if od + 2 * nd > hs or od < 108: fault(1, 'description out of record')
    if struct.unpack_from('<I', e, 48)[0] != n: fault(1, 'nBytes')
    if struct.unpack_from('<2I', e, 88) != (0, 0): K('hdr', 'pixel format present')
    objs = {}; stack = []; pos = 0; path = 0; eof = False; first = True; nrec = 0
    S = dict(rop2=13, pen=('stock', 'BLACK_PEN'), brush=('stock', 'WHITE_BRUSH'), font=('stock', 'SYSTEM_FONT'), fill=1, bk=2, bkc=0xffffff, ta=0, sm=None, mm=1, xf=(1., 0., 0., 1., 0., 0.), icm=None, layout=0, clip='none', meta=0, wext=(1, 1), vext=(1, 1), tc=0, miter=None, pal='default', pos=0)
    pathops = []; lastimg = None; maxh = 0
    def pen(): return 'pen ' + ' '.join(str(x) for x in S['pen'])
    def brush(): return 'brush ' + ' '.join(str(x) for x in S['brush'])
    def draw(ty, usepen, usebrush, *more):
        nonlocal path
        nm = NAMES[ty]
        if path == 1 and ty not in (62, 64): pathops.append(ty); K('inpath', nm); return
        nopen = not usepen or S['pen'][-1] == 'NULL_PEN' or 'NULL' in S['pen']; nobr = not usebrush or S['brush'][-1] == 'NULL_BRUSH' or 'NULL' in S['brush']
        K('draw', nm, 'rop2=%d' % S['rop2'], 'pen' if usepen and not nopen else '-', 'brush' if usebrush and not nobr else '-')
        if usepen and not nopen: K('stroke', nm, pen(), 'rop2=%d' % S['rop2'])
        if usebrush and not nobr: K('fill', nm, brush(), 'rop2=%d' % S['rop2'])
        if usebrush and not nobr: K('fillmode', nm, S['fill'])
        if nopen and nobr: K('draw', nm, 'nothing drawn (no pen, no brush)')
        K('drawstate', 'xf ' + xfc(S['xf']), 'mm %d' % S['mm'], 'layout %d' % S['layout']); K('drawclip', S['clip'], 'meta %d' % S['meta'])
        for m in more: K('drawx', nm, m)
    while pos + 8 <= n:
        ty, sz = struct.unpack_from('<2I', e, pos)
        if sz < 8 or pos + sz > n: fault(ty, 'size'); return
        r = e[pos:pos + sz]; pos += sz; nrec += 1
        if eof: fault(ty, 'after EOF')
        if ty not in NAMES: fault(ty, 'unknown type'); continue
        nm = NAMES[ty]
        if ty != 123 and sz % 4: fault(ty, 'size not a multiple of 4')
        if ty in FIXED and sz != FIXED[ty]: fault(ty, 'size %d, want %d' % (sz, FIXED[ty]))
        u = struct.unpack_from('<%dI' % (min(sz, 160) // 4), r)
        if ty in ENUM and u[2] not in ENUM[ty]: fault(ty, 'value %d' % u[2])
        if not first and ty == 1: fault(ty, 'second header')
        first = False
        if ty == 14:
            eof = True
            if u[2] or u[4] != 20: fault(ty, 'palette entries or sizeLast')
        elif ty == 9: S['wext'] = struct.unpack_from('<2i', r, 8); K('ext', 'window', S['mm'], S['wext'] if 0 in S['wext'] else tuple(x > 0 for x in S['wext']))
        elif ty == 11: S['vext'] = struct.unpack_from('<2i', r, 8); K('ext', 'viewport', S['mm'], S['vext'] if 0 in S['vext'] else tuple(x > 0 for x in S['vext']))
        elif ty == 10: K('org', 'window', 'zero' if u[2:4] == (0, 0) else 'non-zero')
        elif ty == 12: K('org', 'viewport', 'zero' if u[2:4] == (0, 0) else 'non-zero')
        elif ty == 13: S['borg'] = u[2:4]; K('brushorg', 'zero' if u[2:4] == (0, 0) else 'non-zero')
        elif ty == 17: S['mm'] = u[2]; K('state', nm, u[2])
        elif ty == 18: S['bk'] = u[2]; K('state', nm, u[2])
        elif ty == 19: S['fill'] = u[2]; K('state', nm, u[2])
        elif ty == 20: S['rop2'] = u[2]; K('state', nm, u[2])
        elif ty == 21: S['sm'] = u[2]; K('state', nm, u[2])
        elif ty == 22: S['ta'] = u[2]; K('state', nm, '0x%x' % u[2])
        elif ty == 24: S['tc'] = u[2]; K('state', nm, colc(u[2]))
        elif ty == 25: S['bkc'] = u[2]; K('state', nm, colc(u[2]))
        elif ty == 27:
            if path == 1: pathops.append(27)
        elif ty == 28: S['meta'] += 1; K('clip', nm, 'clip then: ' + S['clip']); S['clip'] = 'none'
        elif ty in (29, 30):
            l, t, rr, b = struct.unpack_from('<4i', r, 8); K('clip', nm, 'normal' if l < rr and t < b else 'empty/inverted', 'xf ' + xfc(S['xf'])); S['clip'] = (S['clip'] + '+' if '+' not in S['clip'] and S['clip'] != 'none' else '') + ('rect' if ty == 30 else 'exclude')
        elif ty == 75:
            rd, mode = u[2], u[3]
            if sz != up4(16 + rd): fault(ty, 'size')
            if mode not in (1, 2, 3, 4, 5): fault(ty, 'mode')
            if rd:
                dh, it, nr, rs = u[4:8]
                if dh != 32 or it != 1 or 32 + 16 * nr != rd or rs not in (0, 16 * nr): fault(ty, 'region data')
                bad = sum(1 for i in range(nr) for l, t, rr, b in [struct.unpack_from('<4i', r, 48 + 16 * i)] if l >= rr or t >= b)
                K('clip', nm, 'mode %d' % mode, 'rects %s' % (nr if nr < 3 else '3+'), 'empty rects %d' % min(bad, 1), 'xf ' + xfc(S['xf']))
                S['clip'] = 'rgn%d' % mode + ('x' if nr > 1 else 'e' if nr == 0 else '')
            else: K('clip', nm, 'mode %d' % mode, 'no data'); S['clip'] = 'none'
            if rd == 0 and mode != 5: fault(ty, 'no data with mode != COPY')
        elif ty == 33: stack.append(dict(S)); K('state', nm, 'in path' if path == 1 else 'outside')
        elif ty == 34:
            rel = struct.unpack_from('<i', r, 8)[0]
            if rel >= 0 or -rel > len(stack): fault(ty, 'relative %d, stack %d' % (rel, len(stack)))
            else:
                for _ in range(-rel): s0 = stack.pop()
                S = s0
                if path == 2: K('path', 'RESTOREDC with a closed path pending')
                if path == 1: fault(ty, 'in an open path bracket')
        elif ty in (35, 36):
            m = struct.unpack_from('<6f', r, 8)
            if any(x != x or abs(x) > 1e7 for x in m): fault(ty, 'matrix value')
            md = u[8] if ty == 36 else 4
            if md not in (1, 2, 3, 4): fault(ty, 'mode %d' % md)
            K('xform', nm, 'mode %s' % md, xfc(m) if md != 1 else '')
            a = S['xf']; mul = lambda p, q: (p[0] * q[0] + p[1] * q[2], p[0] * q[1] + p[1] * q[3], p[2] * q[0] + p[3] * q[2], p[2] * q[1] + p[3] * q[3], p[4] * q[0] + p[5] * q[2] + q[4], p[4] * q[1] + p[5] * q[3] + q[5])
            S['xf'] = (1., 0., 0., 1., 0., 0.) if md == 1 else mul(m, a) if md == 2 else mul(a, m) if md == 3 else m
        elif ty in (38, 39, 82, 93, 95):
            ih = u[2]; maxh = max(maxh, ih)
            if ih == 0 or ih >= nh: fault(ty, 'handle out of table')
            if ih in objs: fault(ty, 'handle in use')
            if ty == 38:
                st, w = u[3], struct.unpack_from('<i', r, 16)[0]; objs[ih] = ('pen', ('CREATEPEN', 'style 0x%x' % st, 'width %s' % wc(w), colc(u[6])) + (('NULL',) if st & 15 == 5 else ()))
                if st & ~0xf or st & 15 > 8: fault(ty, 'style 0x%x' % st)
                K('pen', *objs[ih][1])
            elif ty == 39:
                st, co, ha = u[3:6]
                if st not in (0, 1, 2): fault(ty, 'style %d' % st)
                objs[ih] = ('brush', ('style %d' % st, colc(co) if st != 1 else 'NULL') + (('hatch %d' % ha,) if st == 2 else ())); K('brush', *objs[ih][1])
            elif ty == 93:
                us, ob, cb, oi, ci = u[3:8]; d = dib(ty, r, 32, ob, cb, oi, ci, us)
                if d: K('monobrush', '%dx%d' % (d[0], abs(d[1])), d[3]); objs[ih] = ('brush', ('mono', '%dx%d' % (d[0], abs(d[1]))))
                else: fault(ty, 'no DIB'); objs[ih] = ('brush', ('mono',))
            elif ty == 95:
                ob, cb, oi, ci, st, w, bs, co, ha, ne = u[3:13]
                if sz != 56 + 4 * ne: fault(ty, 'size %d entries %d' % (sz, ne))      # the C struct's one-element array is counted besides the entries
                K('extpen', 'last 4 bytes', 'zero' if u[-1] == 0 else 'not zero')
                if st & ~0x1fffff or st & 15 > 8 or st & 0xf00 not in (0, 0x100, 0x200) or st & 0xf000 not in (0, 0x1000, 0x2000): fault(ty, 'style 0x%x' % st)
                if ob and (ob + cb > sz): fault(ty, 'bmi')
                K('extpen', 'offBmi %d cbBmi %d offBits %d cbBits %d' % (ob, cb, oi, ci), 'entries %d' % ne)
                if bs not in (0, 1): K('extpen', 'brush style', bs)
                objs[ih] = ('pen', ('EXTCREATEPEN', 'style 0x%05x' % st, 'width %s' % wc(w), 'bs %d' % bs, colc(co)) + (('dash ' + ','.join(str(x) for x in u[13:13 + ne]),) if ne else ()) + (('NULL',) if st & 15 == 5 else ())); K('pen', *objs[ih][1])
            else:
                lf = struct.unpack_from('<5i8B', r, 12); face = r[40:104].decode('utf-16le', 'replace').split('\0')[0]
                dv = (sz - 368) // 4 if sz >= 368 else None
                if sz != 332 and (sz < 368 or sz % 4): fault(ty, 'size %d' % sz)
                if sz >= 368:
                    sg, na = struct.unpack_from('<2I', r, 360)
                    if sg != 0x08007664 or na > 16 or sz != 368 + 4 * na: fault(ty, 'design vector')
                if len(face) > 31: fault(ty, 'face not terminated')
                h, wd, es, orn, we, it, ul, so, cs, op, cp, q, pf = lf
                K('font', 'size', sz); K('font', 'height', 'negative' if h < 0 else 'zero' if not h else 'positive'); K('font', 'width', 'zero' if not wd else 'set' if wd > 0 else 'negative')
                K('font', 'escapement', es, 'orientation', orn); K('font', 'weight', we); K('font', 'italic %d underline %d strikeout %d' % (it, ul, so)); K('font', 'charset', cs)
                K('font', 'outprecision', op); K('font', 'clipprecision 0x%x' % cp); K('font', 'quality', q); K('font', 'pitch', pf & 3, 'family', pf >> 4)
                K('font', 'face', 'vertical(@)' if face[:1] == '@' else 'common Windows face' if face.lower() in COMMON else 'empty' if not face else 'other')
                objs[ih] = ('font', ('cs%d' % cs, 'esc%d' % es, 'w' if wd else 'w0', 'common' if face.lower() in COMMON else 'other', 'ul%d so%d' % (ul, so), face))
        elif ty == 37:
            ih = u[2]
            if ih & 0x80000000:
                s = STOCKNAME.get(ih & 0x7fffffff)
                if not s: fault(ty, 'stock 0x%x' % ih)
                else: kk = 'brush' if 'BRUSH' in s else 'pen' if 'PEN' in s else 'font' if 'FONT' in s else 'palette'; S[kk] = ('stock', s); K('stock', s)
            elif ih == 0 or ih not in objs: fault(ty, 'handle not live')
            else: S[objs[ih][0]] = objs[ih][1]
        elif ty == 40:
            if u[2] not in objs: fault(ty, 'handle not live')
            else: objs.pop(u[2])
        elif ty == 48: K('state', nm, 'stock 15' if u[2] == 0x8000000f else 'handle %d' % u[2])
        elif ty == 58: S['miter'] = u[2]; K('state', nm, u[2] if u[2] < 100 else 'float %g' % struct.unpack_from('<f', r, 8))
        elif ty == 59:
            if path == 1: fault(ty, 'nested')
            if path == 2: K('path', 'BEGINPATH drops a closed path')
            path = 1; pathops = []
        elif ty == 60:
            if path != 1: fault(ty, 'no bracket open')
            path = 2
        elif ty == 61:
            if path != 1: K('path', 'CLOSEFIGURE outside a bracket')
            else: pathops.append(61)
        elif ty in (62, 64, 67):
            if path != 2: fault(ty, 'no closed path')
            K('pathuse', nm, 'empty path' if not pathops else 'path of ' + ','.join(sorted(NAMES[x] for x in set(pathops))))
            path = 0
            if ty == 67: K('clip', nm, 'mode %d' % u[2], 'fill %d' % S['fill']); S['clip'] = 'path%d' % u[2] if u[2] == 5 else (S['clip'].split('+')[0] + '+path%d' % u[2])
            else: draw(ty, ty == 64, ty == 62)
        elif ty == 70:
            dn = u[2]; idt = u[3] if sz >= 16 else 0
            if up4(12 + dn) != sz: fault(ty, 'size')
            K('comment', 'id', '0x%08x' % idt, 'size', dn, 'then', u[4] if idt == 0x43494447 else '')
        elif ty == 106:
            if up4(16 + u[3]) != sz: fault(ty, 'size')
            K('escape', u[2], 'bytes', u[3], 'all bytes 0' if not any(r[16:]) else '')
        elif ty == 109: K('state', nm)
        elif ty == 119:
            if sz not in (12 + 8 * u[2], 20 + 8 * u[2]): fault(ty, 'size %d for %d' % (sz, u[2]))
            K('state', nm, 'ufis', u[2])
        elif ty == 98: S['icm'] = u[2]; K('state', nm, u[2])
        elif ty == 100: K('state', nm, 'stock 0x%x' % u[2])
        elif ty == 115: S['layout'] = u[2]; K('state', nm, u[2])
        elif ty == 54: draw(ty, True, False)
        elif ty in (42, 43):
            l, t, rr, b = struct.unpack_from('<4i', r, 8)
            draw(ty, True, True, 'box ' + ('normal' if l < rr and t < b else 'empty' if l == rr or t == b else 'inverted'))
        elif ty in (85, 86, 87, 88, 89, 92):
            np_ = u[6]
            if sz != 28 + 4 * np_ + (up4(np_) if ty == 92 else 0): fault(ty, 'size')
            if ty == 85 and np_ % 3 != 1 or ty == 88 and np_ % 3 or np_ == 0: fault(ty, 'count %d' % np_)
            if ty == 92:
                t = r[28 + 4 * np_:28 + 5 * np_]; i = 0; cl = 0
                while i < np_:
                    a = t[i] & 6
                    if t[i] & ~7 or a == 0: fault(ty, 'point type %d' % t[i]); break
                    if a == 4:
                        if i + 3 > np_ or any(x & 6 != 4 for x in t[i:i + 3]) or t[i] & 1 or t[i + 1] & 1: fault(ty, 'bezier group'); break
                        cl += t[i + 2] & 1; i += 3
                    else: cl += t[i] & 1; i += 1; 
                    if a == 6 and t[i - 1] & 1: fault(ty, 'move with close')
                K('polydraw', 'starts with type %d' % t[0], 'closes %s' % min(cl, 2))
            draw(ty, True, ty == 86)
        elif ty == 91:
            npo, np_ = u[6:8]
            if sz != 32 + 4 * npo + 4 * np_ or sum(struct.unpack_from('<%dI' % npo, r, 32)) != np_: fault(ty, 'counts')
            draw(ty, True, True)
        elif ty in (84, 108):
            if ty == 84:
                gm, ex, ey = struct.unpack_from('<I2f', r, 24); rx, ry, nc, os_, op, l, t, rr, b, od = struct.unpack_from('<2i3I4iI', r, 36)
                if os_ < 76 or os_ + 2 * nc > sz: fault(ty, 'string out of record')
                nd = nc * (2 if op & 0x2000 else 1); dx = ()
                if od == 0: K('text', nm, 'no Dx', 'chars 0' if not nc else '')
                elif od < 76 or od + 4 * nd > sz or od % 4: fault(ty, 'Dx out of record')
                else: dx = struct.unpack_from('<%di' % nd, r, od)
                if dx and min(dx) < 0: K('text', nm, 'negative Dx')
                if dx and max(dx) > 100000: fault(ty, 'Dx value')
                cu = struct.unpack_from('<%dH' % nc, r, os_)
                if sz != max(up4(os_ + 2 * nc), od + 4 * nd if od else 0): K('text', nm, 'size beyond string and Dx', sz - max(up4(os_ + 2 * nc), od + 4 * nd if od else 0))
                hasr = not op & 0x100
            else:
                rx, ry = struct.unpack_from('<2i', r, 8); nc, op, gm = u[4:7]; ex, ey = struct.unpack_from('<2f', r, 28); hasr = not op & 0x100
                o = 36 + (16 if hasr else 0); w = 1 if op & 0x200 else 2
                if sz != up4(o + w * nc): fault(ty, 'size')
                cu = struct.unpack_from('<%d%s' % (nc, 'B' if w == 1 else 'H'), r, o)
            gi = bool(op & 0x10)
            K('text', nm, 'options 0x%x' % op, 'gmode %d' % gm); K('text', nm, 'chars %s' % ('0' if not nc else '1' if nc == 1 else 'n'))
            if op & ~0x13fd6 & 0xffffffff: fault(ty, 'options 0x%x' % op)
            if gm not in (1, 2): fault(ty, 'gmode')
            if gm == 1: K('text', nm, 'scale x=y' if abs(ex - ey) < 1e-5 else 'scale x!=y')
            K('text', nm, 'font', *S['font'][:5]); K('text', nm, 'align 0x%x' % S['ta'], 'bk %d' % S['bk'], 'opaque rect' if op & 2 else '')
            K('text', nm, 'xf ' + xfc(S['xf']), 'mm %d' % S['mm'])
            if not gi:
                if any(0xd800 <= c < 0xe000 for c in cu): K('text', nm, 'has surrogates')
                if any(0xe000 <= c < 0xf900 for c in cu): K('text', nm, 'has private-use codes', S['font'][0])
                if any(c < 32 for c in cu): K('text', nm, 'has control codes')
                if any(0x590 <= c < 0x900 for c in cu): K('text', nm, 'has RTL letters')
                if any(0x300 <= c < 0x370 for c in cu): K('text', nm, 'has combining marks')
            if path == 1: K('inpath', nm); pathops.append(ty)
            else: K('draw', nm, 'bk %d' % S['bk']); K('drawstate', 'xf ' + xfc(S['xf']), 'mm %d' % S['mm'], 'layout %d' % S['layout']); K('drawclip', S['clip'], 'meta %d' % S['meta'])
            if path == 1 and S['bk'] == 2: K('text', nm, 'in path with opaque bk')
        elif ty in (76, 77, 81, 114):
            if path == 1: K('inpath', nm)
            if ty == 81:
                xd, yd, xs, ys, cx, cy, ob, cb, oi, ci, us, rop, dw, dh = struct.unpack_from('<6i6I2i', r, 24); fx = 80
            else:
                xd, yd, dw, dh, rop, xs, ys = struct.unpack_from('<4iI2i', r, 24); xfm = struct.unpack_from('<6f', r, 52); bkc, us, ob, cb, oi, ci = struct.unpack_from('<6I', r, 76)
                cx, cy = struct.unpack_from('<2i', r, 100) if ty != 76 else (dw, dh); fx = 100 if ty == 76 else 108
                if cb: K('image', nm, 'XformSrc ' + xfc(xfm), 'bk ' + colc(bkc))
                else: us = 0
            d = dib(ty, r, fx, ob, cb, oi, ci, us)
            nosrc = d is None
            if nosrc and sz != fx: fault(ty, 'no source and size %d' % sz)
            rn = ropn(rop) if ty != 114 else 'blend op %d flags %d const %d fmt %d' % (rop & 255, rop >> 8 & 255, rop >> 16 & 255, rop >> 24)
            needs = ty == 114 or ((rop >> 16 & 0xff) >> 2 & 0x33) != (rop >> 16 & 0x33)
            usespat = ty != 114 and (rop >> 20 & 15) != (rop >> 16 & 15); usesdst = ty != 114 and (rop >> 17 & 0x55) != (rop >> 16 & 0x55)
            if nosrc != (not needs): fault(ty, 'source %s for rop %s' % ('missing' if nosrc else 'given and unused', rn))
            K('image', nm, 'rop ' + rn, 'no source' if nosrc else d[3])
            if usespat: K('imagepat', nm, 'rop ' + rn, brush())
            sg = 'dest ' + '+-0'[(dw < 0) + 2 * (dw == 0)] + '+-0'[(dh < 0) + 2 * (dh == 0)]
            if d:
                w, h = d[0], abs(d[1]); K('image', nm, sg, 'src ' + '+-0'[(cx < 0) + 2 * (cx == 0)] + '+-0'[(cy < 0) + 2 * (cy == 0)])
                whole = (xs, ys, cx, cy) == (0, 0, w, h); inside = 0 <= min(xs, xs + cx) and max(xs, xs + cx) <= w and 0 <= min(ys, ys + cy) and max(ys, ys + cy) <= h
                K('image', nm, 'whole source' if whole else 'part of the source, inside, %s%s' % ('top-down' if d[1] < 0 else 'bottom-up', ' y cut' if abs(cy) < h else '') if inside else 'source rectangle outside the DIB')
                K('image', nm, 'stretch mode %s' % S['sm'], '1:1' if (abs(dw), abs(dh)) == (abs(cx), abs(cy)) else 'stretched')
            else: K('image', nm, sg)
            K('drawstate', 'xf ' + xfc(S['xf']), 'mm %d' % S['mm'], 'layout %d' % S['layout']); K('drawclip', S['clip'], 'meta %d' % S['meta'])
            if not nosrc:
                key = (xd, yd, dw, dh); 
                if lastimg and lastimg[0] == key: lastimg[1].append(rn)
                else:
                    if lastimg and len(lastimg[1]) > 1: K('imageseq', ' '.join(lastimg[1][:4]))
                    if lastimg and len(lastimg[1]) == 1: K('imageseq', 'alone ' + lastimg[1][0])
                    lastimg = (key, [rn])
        elif ty == 123: K('drawstate', 'xf ' + xfc(S['xf']), 'mm %d' % S['mm'], 'layout %d' % S['layout']); K('drawclip', S['clip'], 'meta %d' % S['meta']); K('image', nm, 'stretch mode %s' % S['sm'])
    if lastimg: K('imageseq', ('alone ' if len(lastimg[1]) == 1 else '') + ' '.join(lastimg[1][:4]))
    if not eof: fault(14, 'missing')
    if pos != n: fault(14, 'bytes after the last record')
    if stack: K('end', 'SAVEDC not restored', len(stack))
    if path: K('end', 'path state', path)
    if objs: K('end', 'objects not deleted')
    if maxh + 1 != nh: K('end', 'nHandles != highest handle + 1')
for fi, pi, t, h, z in pages.load(sys.argv[1]): page(zlib.decompress(z))
json.dump({k: [C[k], len(P[k]), len(F[k])] for k in C}, open(sys.argv[2], 'w'))
# per-key pages of rare things, for later looking (indexes only)
json.dump({k: sorted(P[k])[:20] for k in C if len(P[k]) < 2000}, open(sys.argv[2] + '.pages', 'w'))
print('keys', len(C), 'faults', sum(v for k, v in C.items() if k.startswith('FAULT')))
for k in sorted(C):
    if k.startswith('FAULT'): print(C[k], len(P[k]), len(F[k]), k)
