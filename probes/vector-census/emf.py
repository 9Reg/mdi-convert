# EMF walker: record names from [MS-EMF] 2.1.1 (SOURCES S50) and the parameter variants a renderer must handle.
# Everything is bounds-checked; nothing here prints text, names or values of the page, only classes and numbers.
import struct, hashlib
from collections import Counter

NAMES = dict(x.split(':') and (int(x.split(':')[0]), x.split(':')[1]) for x in """
1:HEADER 2:POLYBEZIER 3:POLYGON 4:POLYLINE 5:POLYBEZIERTO 6:POLYLINETO 7:POLYPOLYLINE 8:POLYPOLYGON
9:SETWINDOWEXTEX 10:SETWINDOWORGEX 11:SETVIEWPORTEXTEX 12:SETVIEWPORTORGEX 13:SETBRUSHORGEX 14:EOF 15:SETPIXELV
16:SETMAPPERFLAGS 17:SETMAPMODE 18:SETBKMODE 19:SETPOLYFILLMODE 20:SETROP2 21:SETSTRETCHBLTMODE 22:SETTEXTALIGN
23:SETCOLORADJUSTMENT 24:SETTEXTCOLOR 25:SETBKCOLOR 26:OFFSETCLIPRGN 27:MOVETOEX 28:SETMETARGN 29:EXCLUDECLIPRECT
30:INTERSECTCLIPRECT 31:SCALEVIEWPORTEXTEX 32:SCALEWINDOWEXTEX 33:SAVEDC 34:RESTOREDC 35:SETWORLDTRANSFORM
36:MODIFYWORLDTRANSFORM 37:SELECTOBJECT 38:CREATEPEN 39:CREATEBRUSHINDIRECT 40:DELETEOBJECT 41:ANGLEARC 42:ELLIPSE
43:RECTANGLE 44:ROUNDRECT 45:ARC 46:CHORD 47:PIE 48:SELECTPALETTE 49:CREATEPALETTE 50:SETPALETTEENTRIES
51:RESIZEPALETTE 52:REALIZEPALETTE 53:EXTFLOODFILL 54:LINETO 55:ARCTO 56:POLYDRAW 57:SETARCDIRECTION 58:SETMITERLIMIT
59:BEGINPATH 60:ENDPATH 61:CLOSEFIGURE 62:FILLPATH 63:STROKEANDFILLPATH 64:STROKEPATH 65:FLATTENPATH 66:WIDENPATH
67:SELECTCLIPPATH 68:ABORTPATH 70:COMMENT 71:FILLRGN 72:FRAMERGN 73:INVERTRGN 74:PAINTRGN 75:EXTSELECTCLIPRGN
76:BITBLT 77:STRETCHBLT 78:MASKBLT 79:PLGBLT 80:SETDIBITSTODEVICE 81:STRETCHDIBITS 82:EXTCREATEFONTINDIRECTW
83:EXTTEXTOUTA 84:EXTTEXTOUTW 85:POLYBEZIER16 86:POLYGON16 87:POLYLINE16 88:POLYBEZIERTO16 89:POLYLINETO16
90:POLYPOLYLINE16 91:POLYPOLYGON16 92:POLYDRAW16 93:CREATEMONOBRUSH 94:CREATEDIBPATTERNBRUSHPT 95:EXTCREATEPEN
96:POLYTEXTOUTA 97:POLYTEXTOUTW 98:SETICMMODE 99:CREATECOLORSPACE 100:SETCOLORSPACE 101:DELETECOLORSPACE
102:GLSRECORD 103:GLSBOUNDEDRECORD 104:PIXELFORMAT 105:DRAWESCAPE 106:EXTESCAPE 108:SMALLTEXTOUT 109:FORCEUFIMAPPING
110:NAMEDESCAPE 111:COLORCORRECTPALETTE 112:SETICMPROFILEA 113:SETICMPROFILEW 114:ALPHABLEND 115:SETLAYOUT
116:TRANSPARENTBLT 118:GRADIENTFILL 119:SETLINKEDUFIS 120:SETTEXTJUSTIFICATION 121:COLORMATCHTOTARGETW
122:CREATECOLORSPACEW""".split())

def nm(t): return NAMES.get(t, 'UNKNOWN-%d' % t)
def u32(b, o): return struct.unpack_from('<I', b, o)[0] if o + 4 <= len(b) else None
def i32(b, o): return struct.unpack_from('<i', b, o)[0] if o + 4 <= len(b) else None
def u16(b, o): return struct.unpack_from('<H', b, o)[0] if o + 2 <= len(b) else None
def hx(v): return 'None' if v is None else '0x%X' % v

def xf_class(m):
    a, b, c, d, e, f = m
    eps = 1e-9
    if abs(b) > eps or abs(c) > eps: return 'rotate/shear'
    if a < 0 or d < 0: return 'mirror'
    if abs(a - 1) > eps or abs(d - 1) > eps: return 'scale'
    if abs(e) > eps or abs(f) > eps: return 'translate'
    return 'identity'
def mul(p, q):  # row-vector convention, as [MS-EMF]: p' = p x M ; result = p then q
    return (p[0]*q[0]+p[1]*q[2], p[0]*q[1]+p[1]*q[3], p[2]*q[0]+p[3]*q[2], p[2]*q[1]+p[3]*q[3],
            p[4]*q[0]+p[5]*q[2]+q[4], p[4]*q[1]+p[5]*q[3]+q[5])
IDENT = (1.0, 0.0, 0.0, 1.0, 0.0, 0.0)
DRAWN = {2,3,4,5,6,7,8,15,41,42,43,44,45,46,47,53,54,55,56,62,63,64,71,72,73,74,76,77,78,79,80,81,83,84,85,86,87,88,89,90,91,92,96,97,108,114,116,118}

def dib(b, off, cb, pre, K):
    """BITMAPINFO at off (record offset), cb bytes."""
    if not off or not cb or off + min(cb, 12) > len(b): K[pre + 'no-dib-or-out-of-record'] += 1; return None
    hs = u32(b, off)
    K[pre + 'dib-header-size=%s' % hs] += 1
    if hs == 12:
        w, h, bc = u16(b, off+4), u16(b, off+6), u16(b, off+10); K[pre + 'dib-core bitcount=%s' % bc] += 1; return (w, h, bc, 0)
    if hs is None or hs < 40 or off + 40 > len(b): return None
    w, h = i32(b, off+4), i32(b, off+8)
    bc, comp, si, cu = u16(b, off+14), u32(b, off+16), u32(b, off+20), u32(b, off+32)
    K[pre + 'dib-bitcount=%s' % bc] += 1
    K[pre + 'dib-compression=%s' % comp] += 1
    K[pre + 'dib-bitcount=%s,compression=%s' % (bc, comp)] += 1
    if h is not None and h < 0: K[pre + 'dib-top-down'] += 1
    if bc <= 8: K[pre + 'dib-palette clrused=%s' % ('0(full)' if cu == 0 else 'n')] += 1
    if comp in (3, 6) and off + hs + 12 <= len(b):
        mk = (u32(b, off+40), u32(b, off+44), u32(b, off+48)) if hs >= 52 or True else None
        if hs == 40 and off + 52 <= len(b): K[pre + 'dib-masks(bitfields, after 40-byte header)=%s,%s,%s' % tuple(hx(x) for x in mk)] += 1
        elif hs >= 52: mk = (u32(b, off+40), u32(b, off+44), u32(b, off+48)); K[pre + 'dib-masks(in header)=%s,%s,%s' % tuple(hx(x) for x in mk)] += 1
    return (w, h, bc, comp)

def walk(emf, K, depth_cap=2_000_000):
    """K: Counter of variant keys for this page (occurrence counts). Returns summary dict."""
    n = len(emf); S = {'walk_ok': False}
    if n < 88: K['emf|too short for header'] += 1; return S
    t, sz = u32(emf, 0), u32(emf, 4)
    sig = u32(emf, 40)
    if t != 1 or sig != 0x464D4520: K['emf|bad header type/signature'] += 1; return S
    K['hdr|header-size=%d' % sz] += 1
    K['hdr|version=%s' % hx(u32(emf, 44))] += 1
    nbytes, nrec, nh = u32(emf, 48), u32(emf, 52), u16(emf, 56)
    ndesc, ndoff, npal = u32(emf, 60), u32(emf, 64), u32(emf, 68)
    K['hdr|description-chars %s' % ('>0' if ndesc else '0')] += 1
    K['hdr|palette-entries %s' % ('>0' if npal else '0')] += 1
    K['hdr|reserved u16 @58 = %s' % hx(u16(emf, 58))] += 1
    dev, mm = (i32(emf, 72), i32(emf, 76)), (i32(emf, 80), i32(emf, 84))
    K['hdr|device px size = %sx%s ; mm size = %sx%s' % (dev + mm)] += 1
    if sz >= 100: K['hdr|openGL flag=%s' % u32(emf, 96)] += 1
    if sz >= 108: K['hdr|micrometers present'] += 1
    bounds = struct.unpack_from('<4i', emf, 8); frame = struct.unpack_from('<4i', emf, 24)
    K['hdr|frame (0.01mm) w x h = %dx%d' % (frame[2]-frame[0], frame[3]-frame[1])] += 1
    K['hdr|frame origin %s' % ('0,0' if frame[0] == 0 and frame[1] == 0 else 'non-zero')] += 1
    K['hdr|bounds origin %s' % ('0,0' if bounds[0] == 0 and bounds[1] == 0 else 'non-zero')] += 1
    K['hdr|bounds empty/inverted %s' % ('yes' if bounds[2] < bounds[0] or bounds[3] < bounds[1] else 'no')] += 1
    S.update(frame=frame, bounds=bounds, nbytes=nbytes, nrec=nrec)
    K['hdr|nBytes %s inflated length' % ('==' if nbytes == n else '!=')] += 1
    K['hdr|inflated length %% 4 = %d' % (n % 4)] += 1
    pos = 0; recs = 0; hist = Counter(); end_ok = False
    mapmode = 1; wext = vext = (1, 1); xf = IDENT; stack = []; textalign = 0; font = None
    objs = {}; sel = {}; fonts = {}; seenfaces = set()
    sizes_odd = 0
    while pos + 8 <= n and recs < depth_cap:
        t, sz = u32(emf, pos), u32(emf, pos + 4)
        if sz < 8 or pos + sz > n:
            K['walk|record size invalid (<8 or past end): type=%s' % nm(t)] += 1; break
        if sz % 4: K['walk|record size not a multiple of 4: type=%s(%d)' % (nm(t), t)] += 1; sizes_odd += 1
        if pos % 4: K['walk|record starts at an offset that is not a multiple of 4 (after an unaligned record): type=%s' % nm(t)] += 1
        b = emf[pos:pos + sz]; recs += 1; hist[t] += 1
        try: rec(t, sz, b, K, S)
        except (struct.error, TypeError, IndexError, ValueError, ZeroDivisionError):
            K['walk|record variant parser failed (record too short for its type): %s' % nm(t)] += 1
        # state tracking
        if t == 17: mapmode = u32(b, 8)
        elif t == 9: wext = (i32(b, 8), i32(b, 12))
        elif t == 11: vext = (i32(b, 8), i32(b, 12))
        elif t == 22: textalign = u32(b, 8)
        elif t in (35, 36) and sz >= 36:
            m = struct.unpack_from('<6f', b, 8)
            if t == 35: xf = m
            else:
                md = u32(b, 32)
                if md == 1: xf = IDENT
                elif md == 2: xf = mul(m, xf)
                elif md == 3: xf = mul(xf, m)
                elif md == 4: xf = m
        elif t == 33: stack.append((mapmode, wext, vext, xf, textalign, font))
        elif t == 34 and sz >= 12:
            r = i32(b, 8)
            if r > 0 or -r > len(stack) or r == 0:
                K['state|RESTOREDC outside the saved stack (relative=%s)' % (r if r >= 0 or r < -3 else 'neg')] += 1
                if r < 0 and -r <= len(stack) and False: pass
            else:
                for _ in range(-r - 1): stack.pop()
                mapmode, wext, vext, xf, textalign, font = stack.pop()
        elif t in (82, 37, 40, 38, 39, 95, 94, 93, 49) and sz >= 12:
            ih = u32(b, 8)
            if t == 82:
                if ih < 0x80000000 and ih >= (nh or 0): K['state|font handle >= header nHandles'] += 1
                fonts[ih] = font_props(b)
                objs[ih] = 'font'
            elif t in (38, 39, 95, 94, 93, 49):
                if ih >= (nh or 0): K['state|%s handle %s header nHandles' % (nm(t), '>=')] += 1
                if ih == 0: K['state|%s handle 0' % nm(t)] += 1
                if ih in objs and objs[ih] != 'deleted': K['state|handle reused without delete: %s' % nm(t)] += 1
                objs[ih] = nm(t)
            elif t == 37:
                if ih & 0x80000000: K['stock|SELECTOBJECT stock id=%d' % (ih & 0x7fffffff)] += 1; 
                elif ih not in objs or objs[ih] == 'deleted': K['state|SELECTOBJECT of a handle not created/deleted'] += 1
                if ih in fonts: font = fonts[ih]
                elif ih & 0x80000000 and (ih & 0x7fffffff) in (10, 11, 12, 13, 14, 16, 17): font = None
            elif t == 40:
                if ih not in objs: K['state|DELETEOBJECT of a handle not created'] += 1
                objs[ih] = 'deleted'
        if t in DRAWN:
            c = xf_class(xf)
            if c != 'identity': K['xform|%s drawn under %s' % (nm(t), c)] += 1
            if mapmode != 1 and True: K['mapmode|%s drawn under map mode %d' % (nm(t), mapmode)] += 1
            if mapmode in (7, 8):
                k = 'flip' if (wext[0] * vext[0] < 0 or wext[1] * vext[1] < 0) else ('scale!=1' if wext != vext else 'scale=1')
                K['mapmode|%s drawn under mode %d, window/viewport extents: %s' % (nm(t), mapmode, k)] += 1
        if t in (83, 84, 108):
            K['text|drawn with text align %s' % hx(textalign)] += 1
            if font is None: K['text|drawn with no created font selected'] += 1
            else:
                if font['esc'] or font['orient']: K['text|drawn with escapement/orientation != 0'] += 1
                if font['hgt'] > 0: K['text|drawn with positive font height (cell height)'] += 1
        pos += sz
        if t == 14: end_ok = True; break
    S['records'] = recs
    if not end_ok: K['walk|did not end on EMR_EOF'] += 1
    if pos != n: K['walk|bytes after EOF or unwalked tail = %s' % ('>0' if n - pos else 0)] += 1
    if stack: K['state|SAVEDC left unbalanced at EOF'] += 1
    K['hdr|nRecords %s walked (diff=%s)' % ('==' if nrec == recs else '!=', 'd' + str(nrec - recs) if nrec != recs else 0)] += 1
    for t, c in hist.items(): K['rec|%s(%d)' % (nm(t), t)] += c
    S['hist'] = hist; S['walk_ok'] = end_ok and pos == n
    return S

def font_props(b):
    if len(b) < 92: return dict(esc=0, orient=0, hgt=0)
    return dict(hgt=i32(b, 12), esc=i32(b, 20), orient=i32(b, 24))

FACES = set()

def rec(t, sz, b, K, S):
    k = K; N = nm(t)
    if t == 123 and sz >= 112:
        a = struct.unpack_from('<6I', b, 8)
        k['rec123|header u32s [embedded type, ?, off, off, off] = %s,%s,%s,%s,%s' % a[:5]] += 1
        k['rec123|payload length field %s size-112' % ('==' if a[5] == sz - 112 else '!=')] += 1
        k['rec123|size mod 4 = %d' % (sz % 4)] += 1
        pl = b[112:]
        k['rec123|payload starts with PTC+MSHM %s' % (pl[:8] == b'PTC+MSHM')] += 1
        if pl[:8] == b'PTC+MSHM' and len(pl) >= 86:
            h_, w_ = struct.unpack_from('<II', pl, 60)
            cxs, cys = i32(b, 72), i32(b, 76)
            k['rec123|PTC height,width %s embedded source cy,cx' % ('==' if (h_, w_) == (cys, cxs) else '!=')] += 1
            k['rec123|PTC strip length field(20)+86 %s payload length' % ('==' if struct.unpack_from('<I', pl, 20)[0] + 86 == len(pl) else '!=')] += 1
        k['rec123|embedded record type=%s, usage=%s, rop=%s' % (u32(b, 32), u32(b, 96), hx(u32(b, 100)))] += 1
        k['rec123|embedded cbBmi=%s offBmi=%s offBits=%s' % (u32(b, 84), u32(b, 80), u32(b, 88))] += 1
        stride = ((i32(b, 72) * 24 + 31) // 32) * 4
        k['rec123|embedded cbBits %s 24-bit stride*cy' % ('==' if u32(b, 92) == stride * i32(b, 76) else '!=')] += 1
        k['rec123|embedded size field %s 112 + cbBits - 80 + 40' % ('==' if u32(b, 36) == 80 + 40 + u32(b, 92) else '!=')] += 1
    if t not in NAMES: k['unknown|record type %d size class %s ; size mod 4 = %d' % (t, sz if sz < 64 else ('<1K' if sz < 1024 else ('<16K' if sz < 16384 else '>=16K')), sz % 4)] += 1; k['unknown|record type %d dwords after header=%s' % (t, ','.join(hx(u32(b, o)) for o in range(8, min(sz, 24), 4)))] += 1; return
    if t in (9, 11):
        x, y = i32(b, 8), i32(b, 12)
        k['ext|%s %s' % (N, ('negative-or-zero axis' if (x <= 0 or y <= 0) else 'positive'))] += 1
    elif t in (10, 12, 13):
        x, y = i32(b, 8), i32(b, 12)
        if x or y: k['org|%s non-zero' % N] += 1
    elif t == 17: k['mode|SETMAPMODE %s' % u32(b, 8)] += 1
    elif t == 18: k['mode|SETBKMODE %s' % u32(b, 8)] += 1
    elif t == 19: k['mode|SETPOLYFILLMODE %s' % u32(b, 8)] += 1
    elif t == 20: k['mode|SETROP2 %s' % u32(b, 8)] += 1
    elif t == 21: k['mode|SETSTRETCHBLTMODE %s' % u32(b, 8)] += 1
    elif t == 22: k['mode|SETTEXTALIGN %s' % hx(u32(b, 8))] += 1
    elif t in (98, 115, 57, 120, 16): k['mode|%s %s' % (N, hx(u32(b, 8)))] += 1
    elif t in (35, 36):
        m = struct.unpack_from('<6f', b, 8)
        k['xform|%s matrix %s' % (N, xf_class(m))] += 1
        if t == 36: k['xform|MODIFYWORLDTRANSFORM mode=%s' % u32(b, 32)] += 1
    elif t == 34: k['state|RESTOREDC relative=%s' % i32(b, 8)] += 1
    elif t in (24, 25):
        cr = u32(b, 8)
        k['color|%s high byte=%s, rgb %s' % (N, hx(cr >> 24), {0: 'black', 0xFFFFFF: 'white'}.get(cr & 0xFFFFFF, 'grey' if (cr & 255) == ((cr >> 8) & 255) == ((cr >> 16) & 255) else 'colour'))] += 1
    elif t == 30:
        l_, t_, r_, b_ = struct.unpack_from('<4i', b, 8)
        k['clip|INTERSECTCLIPRECT %s' % ('empty or inverted' if r_ <= l_ or b_ <= t_ else 'normal')] += 1
    elif t == 38:
        k['pen|CREATEPEN style=%s' % hx(u32(b, 12))] += 1
    elif t == 39:
        k['brush|CREATEBRUSHINDIRECT style=%s hatch=%s' % (u32(b, 12), 'n' if u32(b, 20) else '0')] += 1
    elif t == 95:
        ps = u32(b, 28); off_bmi, cb_bmi = u32(b, 12), u32(b, 16)
        k['pen|EXTCREATEPEN type=%d' % (ps & 0xFF)] += 1
        k['pen|EXTCREATEPEN line style (low nibble)=%d, type bits (0xF0000)=%s' % (ps & 0xF, hx(ps & 0xF0000))] += 1
        k['pen|EXTCREATEPEN endcap=%s join=%s %s' % (hx(ps & 0xF00), hx(ps & 0xF000), 'geometric' if ps & 0x10000 else 'cosmetic')] += 1
        k['pen|EXTCREATEPEN brush style=%s' % u32(b, 36)] += 1
        if u32(b, 48): k['pen|EXTCREATEPEN user-style dash entries=n'] += 1
        if cb_bmi: k['pen|EXTCREATEPEN with DIB pattern'] += 1
        w = u32(b, 32); k['pen|EXTCREATEPEN width %s' % ('0(hairline)' if w == 0 else ('1' if w == 1 else '>1'))] += 1
    elif t == 82:
        if sz < 92 + 12:
            k['font|record size %d (too small)' % sz] += 1; return
        h = i32(b, 12); w = i32(b, 16); esc = i32(b, 20); ori = i32(b, 24); wt = i32(b, 28)
        k['font|record size=%d' % sz] += 1
        k['font|charset=%d' % b[35]] += 1
        k['font|escapement %s' % ('0' if esc == 0 else ('900/2700 (90deg)' if esc in (900, 2700) else 'other non-zero'))] += 1
        k['font|orientation %s' % ('0' if ori == 0 else 'non-zero')] += 1
        k['font|escapement==orientation %s' % (esc == ori)] += 1
        k['font|weight=%s' % (wt if wt in (0, 400, 700) else 'other')] += 1
        k['font|italic=%d underline=%d strikeout=%d' % (b[32], b[33], b[34])] += 1
        k['font|quality=%d' % b[38]] += 1
        k['font|pitch-and-family=%s' % hx(b[39])] += 1
        k['font|out-precision=%d clip-precision=%d' % (b[36], b[37])] += 1
        k['font|height %s width %s' % ('<0 (char height)' if h < 0 else ('>0 (cell height)' if h > 0 else '0 (default)'), '0' if w == 0 else 'non-zero')] += 1
        face = b[40:104].split(b'\0\0')[0]
        FACES.add(hashlib.sha256(face).digest()[:6])
        k['font|face name non-ASCII %s' % any(c > 127 for c in b[41:104:2] ) ] += 1
        if sz >= 332: k['font|LogFontExDv: fullname/style/script present'] += 1
    elif t in (83, 84):
        gm, xs, ys = u32(b, 24), b[28:32], b[32:36]
        k['text|%s iGraphicsMode=%s' % (N, gm)] += 1
        k['text|%s exScale/eyScale %s' % (N, 'zero' if u32(b, 28) == 0 and u32(b, 32) == 0 else 'non-zero')] += 1
        nch, offs, opt = u32(b, 44), u32(b, 48), u32(b, 52)
        k['text|%s options=%s' % (N, hx(opt))] += 1
        for bit, nme in ((2, 'OPAQUE'), (4, 'CLIPPED'), (0x10, 'GLYPH_INDEX'), (0x80, 'RTLREADING'), (0x100, 'NO_RECT'), (0x200, 'SMALL_CHARS'),
                         (0x400, 'NUMERICSLOCAL'), (0x800, 'NUMERICSLATIN'), (0x1000, 'IGNORELANGUAGE'), (0x2000, 'PDY'), (0x10000000, 'REVERSE_INDEX_MAP')):
            if opt & bit: k['text|%s ETO_%s set' % (N, nme)] += 1
        if opt & ~(2|4|0x10|0x80|0x100|0x200|0x400|0x800|0x1000|0x2000|0x10000000): k['text|%s options with unlisted bit' % N] += 1
        offdx = u32(b, 72)
        k['text|%s nChars %s' % (N, '0' if nch == 0 else ('1' if nch == 1 else '>1'))] += 1
        if nch:
            k['text|%s Dx array %s' % (N, 'absent' if offdx == 0 else ('present, bounds ok' if offdx + 4 * nch * (2 if opt & 0x2000 else 1) <= sz else 'present, OUT OF RECORD'))] += 1
            bw = 2 if t == 84 else 1
            if offs + nch * bw > sz: k['text|%s string out of record' % N] += 1
            elif t == 84:
                s = b[offs:offs + 2 * nch]
                cs = struct.unpack('<%dH' % nch, s)
                if any(0xD800 <= c < 0xE000 for c in cs): k['text|EXTTEXTOUTW surrogate code units'] += 1
                if any(c == 0 for c in cs): k['text|EXTTEXTOUTW NUL inside string'] += 1
                if any(c < 32 and c not in (0,) for c in cs): k['text|EXTTEXTOUTW control characters < 0x20'] += 1
                if any(0xE000 <= c < 0xF900 for c in cs): k['text|EXTTEXTOUTW private-use code units'] += 1
                k['text|EXTTEXTOUTW string class %s' % ('ASCII' if all(c < 128 for c in cs) else ('Latin-1' if all(c < 256 for c in cs) else 'beyond Latin-1'))] += 1
                if any(c in (0x200B, 0x200C, 0x200D, 0xFEFF, 0x00AD) for c in cs): k['text|EXTTEXTOUTW zero-width/soft-hyphen chars'] += 1
            if offdx and offdx + 4 * nch <= sz:
                dx = struct.unpack_from('<%di' % nch, b, offdx)
                if any(d < 0 for d in dx): k['text|%s negative advance' % N] += 1
                if any(d == 0 for d in dx): k['text|%s zero advance' % N] += 1
    elif t == 108: k['text|SMALLTEXTOUT options=%s' % hx(u32(b, 20))] += 1
    elif t == 75:
        mode = u32(b, 12); cb = u32(b, 8)
        k['clip|EXTSELECTCLIPRGN mode=%s %s' % (mode, 'empty data' if cb == 0 else 'with region')] += 1
        if cb >= 32 and 16 + 32 <= sz:
            nc = u32(b, 16 + 8); k['clip|region rectangles %s' % ('0' if nc == 0 else ('1' if nc == 1 else '>1'))] += 1
    elif t == 67: k['clip|SELECTCLIPPATH mode=%s' % u32(b, 8)] += 1
    elif t in (29, 30): pass
    elif t in (76, 77, 78, 79, 80, 81, 114, 116):
        if t == 81:
            xd, yd = i32(b, 24), i32(b, 28)
            xs, ys, cxs, cys = i32(b, 32), i32(b, 36), i32(b, 40), i32(b, 44)
            ob, cb, obits, cbits = u32(b, 48), u32(b, 52), u32(b, 56), u32(b, 60)
            usage, rop, cxd, cyd = u32(b, 64), u32(b, 68), i32(b, 72), i32(b, 76)
            k['bitmap|STRETCHDIBITS rop=%s' % hx(rop)] += 1
            k['bitmap|STRETCHDIBITS usage=%s' % usage] += 1
            d = dib(b, ob, cb, 'bitmap|STRETCHDIBITS ', k)
            if d:
                w, h = d[0], d[1] and abs(d[1])
                full = (xs == 0 and ys == 0 and cxs == w and cys == h)
                k['bitmap|STRETCHDIBITS source rect %s' % ('= whole bitmap' if full else 'differs from whole bitmap')] += 1
                if xs or ys: k['bitmap|STRETCHDIBITS source origin non-zero'] += 1
                if d[3] == 0 and cbits and w and h:
                    stride = ((w * d[2] + 31) // 32) * 4
                    k['bitmap|STRETCHDIBITS uncompressed bits size %s stride*h' % ('==' if cbits == stride * h else ('>' if cbits > stride * h else '<'))] += 1
            if cxd < 0 or cyd < 0: k['bitmap|STRETCHDIBITS destination flipped (negative extent)'] += 1
            if cxs and cxd and (abs(cxs) != abs(cxd) or abs(cys) != abs(cyd)): k['bitmap|STRETCHDIBITS stretched (dest size != source size)'] += 1
            if cxs < 0 or cys < 0: k['bitmap|STRETCHDIBITS negative source extent'] += 1
        elif t == 80:
            k['bitmap|SETDIBITSTODEVICE usage=%s' % u32(b, 60)] += 1
        else:
            rop = u32(b, 40); k['bitmap|%s rop=%s' % (N, hx(rop))] += 1
            xo = 52
            if t in (76, 77, 114, 116):
                ob, cb = u32(b, 84), u32(b, 88); usage = u32(b, 80)
                xform = struct.unpack_from('<6f', b, 52) if sz >= 76 else None
                if xform and xf_class(xform) != 'identity': k['bitmap|%s source transform %s' % (N, xf_class(xform))] += 1
                k['bitmap|%s source bitmap %s' % (N, 'absent (solid/pattern rop)' if cb == 0 else 'present')] += 1
                if cb:
                    k['bitmap|%s usage=%s' % (N, usage)] += 1
                    d = dib(b, ob, cb, 'bitmap|%s ' % N, k)
                    if d and t == 76 and False: pass
                    if t in (77, 114, 116) and d and sz >= 108:
                        cxs, cys = i32(b, 100), i32(b, 104)
                        k['bitmap|%s source rect %s' % (N, '= whole bitmap' if (i32(b, 44) == 0 and i32(b, 48) == 0 and cxs == d[0] and cys == abs(d[1] or 0)) else 'differs from whole bitmap')] += 1
                if t == 114:
                    bf = b[40:44]
                    k['bitmap|ALPHABLEND op=%d flags=%d srcConstAlpha=%s alphaFormat=%d' % (bf[0], bf[1], bf[2] if bf[2] in (0, 255) else 'mid', bf[3])] += 1
                    # note: for 114 the BLENDFUNCTION sits where dwRop is for 76; the 'rop=' line above is that field
                if t == 116: k['bitmap|TRANSPARENTBLT colorkey present'] += 1
            else:
                k['bitmap|%s: layout not analysed' % N] += 1
    elif t == 118:
        k['gradient|GRADIENTFILL mode=%s vertices=%s triangles/rects=%s' % (u32(b, 32), 'n', 'n')] += 1
    elif t in (85, 86, 87, 88, 89):
        c = u32(b, 24); k['poly|%s points %s' % (N, '0' if c == 0 else ('1' if c == 1 else ('2' if c == 2 else '>2')))] += 1
    elif t == 91 or t == 90:
        k['poly|%s polygons %s' % (N, 'n')] += 1
    elif t in (2, 3, 4, 5, 6, 7, 8, 56, 92):
        k['poly|%s (32-bit or polydraw, not in the 50)' % N] += 1
    elif t == 70:
        dsz = u32(b, 8); idf = b[12:16]
        ident = idf.decode('ascii') if len(idf) == 4 and all(32 <= c < 127 for c in idf) else 'hex ' + idf.hex()
        k['comment|identifier %s' % ident] += 1
        if idf == b'EMF+':
            p = 16; ne = 0
            while p + 12 <= 12 + dsz and p + 12 <= sz:
                rt, fl, rs, ds = struct.unpack_from('<HHII', b, p)
                k['emf+|record type 0x%04X' % rt] += 1
                if rs < 12: break
                p += rs; ne += 1
            k['emf+|records in comment %s' % ('1' if ne == 1 else '>1')] += 1
        if idf == b'GDIC' and sz >= 20: k['comment|GDIC public type %s' % hx(u32(b, 16))] += 1
    elif t == 106: k['escape|EXTESCAPE code=%s' % u32(b, 8)] += 1
    elif t == 105: k['escape|DRAWESCAPE code=%s' % u32(b, 8)] += 1
    elif t == 110: k['escape|NAMEDESCAPE'] += 1
    elif t in (49,): k['palette|CREATEPALETTE entries %s' % ('n' if u32(b, 16) else '0')] += 1
    elif t in (48,): k['palette|SELECTPALETTE index=%s' % hx(u32(b, 8)) if u32(b, 8) & 0x80000000 else 'palette|SELECTPALETTE created palette'] += 1
    elif t in (50, 51, 52): k['palette|%s' % N] += 1
    elif t == 14: k['eof|EOF nPalEntries=%s size=%d' % (u32(b, 8), sz)] += 1
    elif t == 58: k['pen|SETMITERLIMIT %s' % ('10' if u32(b, 8) == 10 else 'other')] += 1
    elif t == 100: k['colorspace|SETCOLORSPACE'] += 1
    elif t in (99, 122, 101, 111, 112, 113, 121): k['colorspace|%s' % N] += 1
    elif t == 109 or t == 119: k['ufi|%s size=%d' % (N, sz)] += 1
    elif t in (94, 93): k['brush|%s usage=%s' % (N, u32(b, 12))] += 1
    elif t in (71, 72, 73, 74): k['region|%s' % N] += 1
    elif t in (96, 97): k['text|%s' % N] += 1
    elif t in (62, 63, 64, 65, 66, 68, 59, 60, 61): pass
    elif t in (1, 24, 25, 26, 27, 28, 31, 32, 33, 37, 40, 41, 42, 43, 44, 45, 46, 47, 53, 54, 55, 15, 23, 102, 103, 104): pass
