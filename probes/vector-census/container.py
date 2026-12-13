# Container reader for the census: the IFD chain, every tag, the byte layout of the file, tags 37679/37680/37681.
# Returns Counters of variant keys only; no page text, names or property values leave this module.
import struct, re, zlib
from collections import Counter
TS = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 6: 1, 7: 1, 8: 2, 9: 4, 10: 8, 11: 4, 12: 8, 13: 4, 16: 8, 17: 8, 18: 8}
CAP_VAL = 1 << 20

class Reader:
    def __init__(self, f, size): self.f, self.size = f, size
    def at(self, off, n):
        if off < 0 or n < 0 or off + n > self.size: return None
        self.f.seek(off); b = self.f.read(n)
        return b if len(b) == n else None

def read_ifd(R, off):
    b = R.at(off, 2)
    if b is None: return None
    n = struct.unpack('<H', b)[0]
    e = R.at(off + 2, 12 * n + 4)
    if e is None: return None
    tags = []
    for i in range(n):
        t, ty, c = struct.unpack_from('<HHI', e, 12 * i)
        tags.append((t, ty, c, e[12 * i + 8:12 * i + 12]))
    return tags, struct.unpack_from('<I', e, 12 * n)[0], off + 2 + 12 * n + 4

def tag_loc(ty, c, raw):
    sz = TS.get(ty, 0) * c
    if sz <= 4: return None, sz
    return struct.unpack('<I', raw)[0], sz

def tag_bytes(R, ty, c, raw, cap=CAP_VAL):
    off, sz = tag_loc(ty, c, raw)
    if off is None: return raw[:sz]
    if sz > cap: return None
    return R.at(off, sz)

def ints(bv, ty):
    fmt = {3: 'H', 4: 'I', 8: 'h', 9: 'i'}.get(ty)
    if not fmt or bv is None: return None
    w = struct.calcsize(fmt)
    return list(struct.unpack('<%d%s' % (len(bv) // w, fmt), bv[:len(bv) // w * w]))

def scan(R, K, FK, pages_out):
    """K: file-level Counter (one count per use); pages_out: list of per-page dicts for later work."""
    h = R.at(0, 8)
    ifd0 = struct.unpack_from('<I', h, 4)[0]
    objs = [(0, 8, 'H', -1)]
    off = ifd0; seen = set(); prev_end = 8; pi = 0
    prev_ifd_off = 0; last_ifd_end = 8
    strip_users = {}
    sigs0 = None
    while off:
        if off in seen: FK['container|IFD chain loops'] += 1; break
        if off & 1: FK['container|IFD offset odd'] += 1
        seen.add(off)
        r = read_ifd(R, off)
        if r is None: FK['container|IFD out of file or cut short'] += 1; break
        tags, nxt, iend = r
        P = Counter(); page = {'i': pi, 'comp': None, 'strips': [], 'ifd_off': off}
        ids = [t[0] for t in tags]
        if ids != sorted(ids): P['container|tags not in ascending order'] += 1
        if len(set(ids)) != len(ids): P['container|duplicate tag id'] += 1
        sig = []
        pobjs = [(off, iend, 'I')]; t79b = None
        for (t, ty, c, raw) in tags:
            lo, sz = tag_loc(ty, c, raw)
            if ty not in TS: P['container|tag type unknown %d' % ty] += 1
            masked = c if t in (258, 277, 282, 283, 254, 256, 257, 259, 262, 278, 284, 296, 274, 266, 273, 279) else 'n'
            if t in (273, 279): masked = 1 if c == 1 else 'k>1'
            sig.append('%d:%d:%s' % (t, ty, masked))
            if lo is not None:
                if lo & 1: P['container|tag value at odd offset (tag %d)' % t] += 1
                pobjs.append((lo, lo + sz, 'O' if t == 37680 else 'V%d' % t))
            elif sz < 4 and False: pass
        sigs = ' '.join(sig)
        P['sig|' + sigs] += 1
        if pi == 0: P['sig0|' + sigs] += 1
        tagset = frozenset(ids)
        P['container|tag set (ids only) page %s: %s' % ('first' if pi == 0 else 'later', ','.join(map(str, sorted(tagset))))] += 1
        val = {}
        for (t, ty, c, raw) in tags:
            if t in (254, 256, 257, 259, 262, 266, 274, 277, 278, 284, 296, 273, 279, 258):
                v = ints(tag_bytes(R, ty, c, raw), ty)
                val[t] = v
        def one(t): v = val.get(t); return v[0] if v and len(v) == 1 else None
        comp = one(259); page['comp'] = comp
        P['tag|259 compression=%s' % comp] += 1
        for t in (254, 262, 266, 274, 277, 284, 296): 
            if t in val: P['tag|%d value=%s' % (t, val[t][0] if val[t] and len(val[t]) == 1 else val[t])] += 1
        if 258 in val: P['tag|258 bits per sample=%s' % val[258]] += 1
        w, hgt = one(256), one(257)
        page['w'], page['h'] = w, hgt
        if w: P['size|px %dx%d' % (w, hgt or 0)] += 1
        rps = one(278)
        P['tag|278 rows-per-strip %s height' % ('==' if rps == hgt else '!=')] += 1
        # resolution
        res = []
        for t in (282, 283):
            for (tt, ty, c, raw) in tags:
                if tt == t:
                    bv = tag_bytes(R, ty, c, raw)
                    if bv and len(bv) >= 8 and ty == 5:
                        n_, d_ = struct.unpack_from('<II', bv); res.append(round(n_ / d_, 2) if d_ else None)
        if res: P['size|dpi %s' % res] += 1
        # strips
        so, sc = val.get(273), val.get(279)
        if so and sc and len(so) == len(sc):
            page['strips'] = list(zip(so, sc))
            P['strips|count per page=%d' % len(so)] += 1
            for (a, b_) in page['strips']:
                pobjs.append((a, a + b_, 'S'))
                if a + b_ > R.size: P['container|strip extends past end of file'] += 1
                if a & 1: P['container|strip at odd offset'] += 1
                strip_users.setdefault((a, b_), []).append(pi)
            if all(a + b_ <= off for a, b_ in page['strips']): P['layout|strip lies before its IFD'] += 1
            else: P['layout|strip NOT before its IFD'] += 1
        else: P['container|no usable strip offsets/counts'] += 1
        # ascii tags
        for (t, ty, c, raw) in tags:
            if t == 306:
                bv = tag_bytes(R, ty, c, raw)
                ok = bool(bv and re.fullmatch(rb'\d{4}:\d\d:\d\d \d\d:\d\d:\d\d\0?', bv))
                P['tag|306 DateTime matches YYYY:MM:DD HH:MM:SS %s' % ok] += 1
            if t == 305:
                bv = tag_bytes(R, ty, c, raw) or b''
                P['tag|305 length=%d' % len(bv)] += 1
                P['sw|%s' % __import__('hashlib').sha1(bv).hexdigest()[:8]] += 1
                page['sw'] = bv
            if t in (37677, 37678, 37679, 37680, 37681, 37686): P['tagpresent|kind %s: tag %d' % (comp, t)] += 1
            if t in (37679, 37681, 37686):
                if t == 37679: t79b = tag_bytes(R, ty, c, raw); Q = t37679(t79b, c)
                elif t == 37681: Q = t37681(tag_bytes(R, ty, c, raw), c, t79b, res)
                else: Q = t37686(tag_bytes(R, ty, c, raw, cap=1 << 24), ty, c)
                for k, v in Q.items(): P[k] += v; P['kind %s|%s' % (comp, k)] += v
            if t == 37680:
                bv = tag_bytes(R, ty, c, raw, cap=1 << 24)
                P['tag|37680 present on page %s' % ('first' if pi == 0 else 'later')] += 1
                P['tag|37680 type=%d size=%s' % (ty, c)] += 1
                lo, sz = tag_loc(ty, c, raw)
                if lo is not None: P['layout|37680 value ends at end of file %s' % (lo + sz == R.size)] += 1
                P.update(ole2(bv))
        P['pairing|kind %s: text 37679 %s, positions 37681 %s, marks 37686 %s' % (comp, 37679 in tagset, 37681 in tagset, 37686 in tagset)] += 1
        # layout order for this page
        pobjs.sort()
        ole_objs = [o for o in pobjs if o[2] == 'O']; pobjs = [o for o in pobjs if o[2] != 'O']
        runs = []
        for (a, b_, k) in pobjs:
            k = k[0] if k[0] != 'V' else 'V'
            if not runs or runs[-1] != k: runs.append(k)
        P['layout|object order on page: ' + ''.join(runs)] += 1
        first = pobjs[0][0] if pobjs else None
        gap = (first - last_ifd_end) if first is not None else None
        if gap is not None:
            P['layout|gap between previous IFD end (or header) and this page\'s first object: %s' % (gap if 0 <= gap <= 4 else ('negative' if gap < 0 else '>4'))] += 1
        # internal gaps/overlaps among this page's objects
        e = pobjs[0][0] if pobjs else 0
        for (a, b_, k) in pobjs:
            if a < e and k != 'S': P['layout|object overlaps previous (%s)' % k[0]] += 1
            elif a > e and e != pobjs[0][0]:
                P['layout|gap inside page of %s bytes' % (a - e if a - e <= 4 else '>4')] += 1
            e = max(e, b_)
        last_ifd_end = max(last_ifd_end, iend, e)
        if nxt and nxt <= off: P['container|next-IFD offset not increasing'] += 1
        if nxt and nxt != last_ifd_end: P['layout|next IFD starts %s after this page ends' % ('right' if nxt == last_ifd_end else ('at +%d' % (nxt - last_ifd_end) if 0 < nxt - last_ifd_end <= 4 else 'elsewhere'))] += 1
        objs += [(a, b_, k, pi) for (a, b_, k) in pobjs + ole_objs]
        pages_out.append((page, P))
        pi += 1; off = nxt
        if pi > 10000: FK['container|more than 10000 IFDs (stopped)'] += 1; break
    shared = sum(1 for v in strip_users.values() if len(v) > 1)
    if shared: FK['container|a strip shared by several IFDs (%d)' % shared] += 1
    tail = R.size - max([o[1] for o in objs] + [0])
    FK['layout|bytes after the last known object: %s' % (tail if tail <= 8 else ('>8')) if tail >= 0 else 'layout|objects extend past end of file'] += 1
    # global coverage: bytes not covered by any object (padding/unknown)
    cov = sorted((a, b_) for a, b_, k, p in objs)
    e = 0; holes = Counter()
    for a, b_ in cov:
        if a > e: holes[a - e if a - e <= 4 else '>4'] += 1
        e = max(e, b_)
    for g, c in holes.items(): FK['layout|uncovered hole of %s bytes (file-wide, count)' % g] += c
    FK['container|pages=%s' % ('1' if pi == 1 else ('2-10' if pi <= 10 else '>10'))] += 1
    return pi

def t37679(bv, c):
    P = Counter()
    if bv is None: P['t37679|unreadable'] += 1; return P
    P['t37679|size class %s' % ('0' if not bv else ('<6' if len(bv) < 6 else 'ok'))] += 1
    if len(bv) >= 6:
        ver, ln = struct.unpack_from('<HI', bv)
        P['t37679|u16 version=%d' % ver] += 1
        P['t37679|u32 length %s total-6' % ('==' if ln == len(bv) - 6 else ('<' if ln < len(bv) - 6 else '>'))] += 1
        body = bv[6:6 + ln]
        P['t37679|text bytes: %s' % ('all ASCII' if all(x < 128 for x in body) else 'non-ASCII present')] += 1
        if any(x == 0 for x in body): P['t37679|NUL inside text'] += 1
        if bv[-1:] == b'\0': P['t37679|ends with NUL'] += 1
        P['t37679|line break style %s' % ('CRLF' if b'\r\n' in body else ('LF' if b'\n' in body else ('CR' if b'\r' in body else 'none')))] += 1
    return P

CONST_IDX = (0, 1, 2, 3, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 19, 20, 22, 23, 28)

def t37681(bv, c, text=None, dpi=None):
    """Outer 20 bytes (five u32) + zlib stream; inflated: a 64-byte-led header of u32s then a body (not decoded)."""
    P = Counter()
    if bv is None: P['t37681|unreadable'] += 1; return P
    P['t37681|size %% 4 = %d' % (len(bv) % 4)] += 1
    if len(bv) < 22: P['t37681|shorter than outer header + zlib'] += 1; return P
    o = struct.unpack_from('<5I', bv)
    for i in (0, 2, 3, 4): P['t37681|outer u32[%d]=%s' % (i, hex(o[i]) if o[i] > 255 else o[i])] += 1
    P['t37681|zlib header bytes %s' % bv[20:22].hex()] += 1
    d = zlib.decompressobj()
    try: x = d.decompress(bv[20:], 1 << 24)
    except zlib.error: P['t37681|zlib FAILS'] += 1; return P
    P['t37681|zlib complete (eof) %s' % d.eof] += 1
    if d.unused_data: P['t37681|bytes after the zlib stream'] += 1
    P['t37681|outer u32[1] %s inflated length' % ('==' if o[1] == len(x) else '!=')] += 1
    if len(x) < 120: P['t37681|inflated shorter than 120 bytes'] += 1; return P
    if x[120:]:
        wc = struct.unpack_from('<I', x, 84)[0]; body = len(x) - 120
        P['t37681|body bytes after the 120-byte head / dword[21] (words): %s' % ('no words' if not wc else (body // wc if body % wc == 0 and body // wc < 1000 else 'not a whole number'))] += 1
    w = struct.unpack_from('<30I', x)
    for i in CONST_IDX: P['t37681|inflated dword[%d]=%s' % (i, hex(w[i]) if w[i] > 4096 else w[i])] += 1
    P['t37681|inflated length %% 4 = %d' % (len(x) % 4)] += 1
    if text is not None:
        body = text[6:].rstrip(b'\0')
        P['t37681|dword[21] %s word count of 37679' % ('==' if w[21] == len(body.split()) else '!=')] += 1
        P['t37681|dword[24] %s LF count of 37679' % ('==' if w[24] == body.count(b'\n') else '!=')] += 1
        P['t37681|dword[18] %s non-space characters of 37679' % ('==' if w[18] == len(__import__('re').sub(rb'\s', b'', body)) else '!=')] += 1
    if dpi: P['t37681|dword[9],[10] %s TIFF dpi' % ('==' if [float(w[9]), float(w[10])] == dpi else '!=')] += 1
    P['t37681|rect dwords[4..7] ordered (x0<x1, y0<y1) %s' % (w[4] <= w[6] and w[5] <= w[7])] += 1
    return P

def t37686(bv, ty, c):
    """Marks: outer 5 u32 + zlib -> OLE2 with one InkStream: 8-byte prefix, FILETIME, 8 bytes, u32 XML length, XML, tail.
    Counts of structure only; the XML text, base64 and numbers are never kept."""
    P = Counter(); p = 'm86|'
    P[p + 'tag type=%d' % ty] += 1
    if bv is None: P[p + 'unreadable or over 16 MiB'] += 1; return P
    if len(bv) < 22: P[p + 'shorter than outer header + zlib'] += 1; return P
    o = struct.unpack_from('<5I', bv)
    for i in (0, 2, 3, 4): P[p + 'outer u32[%d]=%s' % (i, hex(o[i]) if o[i] > 255 else o[i])] += 1
    P[p + 'zlib header bytes %s' % bv[20:22].hex()] += 1
    d = zlib.decompressobj()
    try: x = d.decompress(bv[20:], 1 << 26)
    except zlib.error: P[p + 'zlib FAILS'] += 1; return P
    P[p + 'zlib complete (eof) %s' % d.eof] += 1
    if d.unused_data: P[p + 'bytes after the zlib stream'] += 1
    P[p + 'outer u32[1] %s inflated length' % ('==' if o[1] == len(x) else '!=')] += 1
    grab = []
    for k, v in ole2(x, grab, 'm86ole2|').items(): P[k] += v
    P[p + 'InkStream streams found=%d' % len(grab)] += 1
    if len(grab) != 1: return P
    g = grab[0]
    if len(g) < 28: P[p + 'InkStream shorter than 28'] += 1; return P
    P[p + 'bytes 0-7 %s the known prefix' % ('==' if g[:8] == bytes.fromhex('0040000000000050') else '!=')] += 1
    P[p + 'bytes 16-23 %s the known marker' % ('==' if g[16:24] == bytes.fromhex('0120010078563412') else '!=')] += 1
    n = struct.unpack_from('<I', g, 24)[0]
    P[p + 'XML length %s bytes left after 28 minus the 5-byte tail' % ('==' if n == len(g) - 33 else ('<' if n < len(g) - 33 else '>'))] += 1
    if n > len(g) - 28: return P
    xml = g[28:28 + n]; tail = g[28 + n:]
    P[p + 'tail after the XML %s' % ('00 00 00 ff ff' if tail == bytes.fromhex('000000ffff') else 'other (len %d)' % len(tail))] += 1
    P[p + 'XML bytes %s' % ('all ASCII' if all(b < 128 for b in xml) else 'non-ASCII present')] += 1
    for pat, nm_ in ((b'<?xml', 'declaration'), (b'<!ENTITY', 'entity'), (b'<!--', 'comment'), (b'<![CDATA[', 'CDATA')):
        if pat in xml: P[p + 'XML has a %s' % nm_] += 1
    m = re.match(rb'<InkSegment\b([^>]*)>', xml)
    if not m: P[p + 'XML root is not InkSegment'] += 1; return P
    for a in (b'Version', b'LanguageID', b'EmusPerHostUnit', b'SegmentLineHeight'):   # child elements of the root
        mm = re.search(b'<' + a + rb'>([0-9.]{1,8})</' + a + b'>', xml)
        P[p + 'root %s=%s' % (a.decode(), mm.group(1).decode() if mm else 'absent')] += 1
    names = Counter(re.findall(rb'<([A-Za-z][A-Za-z0-9]*)', xml))
    known = (b'Version', b'LanguageID', b'EmusPerHostUnit', b'SegmentWidth', b'SegmentHeight', b'SegmentLineHeight', b'Mat1', b'Mat2', b'Mat3', b'Mat4', b'Mat5', b'Mat6', b'Mat7', b'Mat8', b'Mat9', b'X', b'Y', b'Width', b'Height', b'InkSegment', b'Content', b'HostedNode', b'BoundingRect', b'ScalarTransform', b'Guid', b'HostedBoundingRect', b'HostedContent', b'InkStroke', b'Text', b'Image')
    for k, v in names.items(): P[p + 'element %s' % (k.decode() if k in known else 'other(len %d)' % len(k))] += v
    nodes = names.get(b'HostedNode', 0)
    P[p + 'HostedNode per page=%s' % (nodes if nodes <= 20 else '>20')] += 1
    for g_ in re.findall(rb'<Guid>([^<]{0,60})</Guid>', xml):
        P[p + 'node Guid %s' % (g_.decode() if re.fullmatch(rb'\{[0-9A-F-]{36}\}', g_) else 'other shape') if g_ in (b'{ABD96A7B-942D-41F2-9402-8B6728324524}', b'{29C4CC4F-5A37-4D53-9FE4-F74731B2D444}', b'{A201ECB0-0C0A-4C81-84E4-D82614E2ACBA}') else p + 'node Guid unknown'] += 1
    for kind in (b'InkStroke', b'Text', b'Image'):
        for v in re.findall(b'<' + kind + rb'>(base64:)?', xml): P[p + '%s content starts %s' % (kind.decode(), 'base64:' if v else 'otherwise')] += 1
    return P

def ole2(bv, grab=None, pre='ole2|'):
    """grab: a list; the bytes of every stream named InkStream are appended to it. pre: the key prefix."""
    P = Counter()
    if not bv: P[pre + 'empty/unreadable'] += 1; return P
    if bv[:8] != bytes.fromhex('D0CF11E0A1B11AE1'): P[pre + 'bad signature'] += 1; return P
    if len(bv) < 512: P[pre + 'shorter than header'] += 1; return P
    sh, msh = struct.unpack_from('<HH', bv, 30)
    P[pre + 'sector shift=%d mini=%d, total size=%d' % (sh, msh, len(bv))] += 1
    if sh not in (9, 12): P[pre + 'odd sector size'] += 1; return P
    ss = 1 << sh
    nfat = struct.unpack_from('<I', bv, 44)[0]; dir0 = struct.unpack_from('<I', bv, 48)[0]; cutoff = struct.unpack_from('<I', bv, 56)[0]
    mf0, nmf, df0, ndf = struct.unpack_from('<IIII', bv, 60)
    def sect(i):
        o = (i + 1) * ss
        return bv[o:o + ss] if o + ss <= len(bv) else None
    if ss == 4096: P[pre + '4096-byte sectors (header padded)'] += 1
    fatids = list(struct.unpack_from('<109I', bv, 76))
    fatids = [x for x in fatids if x < 0xFFFFFFFA][:nfat]
    if ndf: P[pre + 'uses DIFAT sectors'] += 1
    fat = []
    for i in fatids:
        s = sect(i)
        if s is None: P[pre + 'FAT sector beyond data'] += 1; break
        fat += list(struct.unpack('<%dI' % (ss // 4), s))
    def chain(st, limit=4096):
        out = []; seen = set()
        while st < 0xFFFFFFFA and st not in seen and len(out) < limit and st < len(fat):
            seen.add(st); out.append(st); st = fat[st]
        return out
    ch = chain(dir0); data = b''
    for s in ch:
        x = sect(s)
        if x is None: P[pre + 'directory sector beyond data'] += 1; break
        data += x
    ents = []
    for i in range(len(data) // 128):
        e = data[128 * i:128 * i + 128]
        ln = struct.unpack_from('<H', e, 64)[0]
        nme = e[:max(0, ln - 2)].decode('utf-16le', 'replace') if e[66] else ''
        ents.append((nme, e[66], struct.unpack_from('<I', e, 116)[0], struct.unpack_from('<Q', e, 120)[0],
                     struct.unpack_from('<III', e, 68)))
    P[pre + 'directory entries in use=%d' % sum(1 for e in ents if e[1])] += 1
    paths = {}
    def visit(i, path, depth=0):
        if i >= len(ents) or i in paths or depth > 64 or not ents[i][1]: return
        l, r, c = ents[i][4]
        nm0 = ents[i][0]
        paths[i] = path + [nm0]
        visit(l, path, depth + 1); visit(r, path, depth + 1)
        if ents[i][1] in (1, 5): visit(c, paths[i], depth + 1)
    visit(0, [])
    if len([1 for e in ents if e[1]]) != len(paths): P[pre + 'directory tree does not reach every entry'] += 1
    # mini stream
    root = next((e for e in ents if e[1] == 5), None)  # entry 0
    ministream = b''
    if root:
        for s in chain(root[2]):
            x = sect(s)
            if x is None: break
            ministream += x
    minifat = []
    for s in chain(mf0):
        x = sect(s)
        if x is None: break
        minifat += list(struct.unpack('<%dI' % (ss // 4), x))
    def stream(e):
        size = e[3]
        if size > 1 << 24: return None
        if size < cutoff:
            out = b''; st = e[2]; seen = set()
            while st < 0xFFFFFFFA and st not in seen and st < len(minifat) and len(out) < size + 64:
                seen.add(st); out += ministream[st * (1 << msh):(st + 1) * (1 << msh)]; st = minifat[st]
            return out[:size]
        out = b''
        for s in chain(e[2]):
            x = sect(s)
            if x is None: return None
            out += x
        return out[:size]
    import re as _re
    def lab(x):
        # Names are shown only when they match a format-defined shape; anything else is shown as its length class.
        x = x.replace('\x00', '')
        if x in ('Root Entry', 'CONTENTS', '\x05SummaryInformation', '\x05DocumentSummaryInformation'): return x.replace('\x05', '\\x05')
        if _re.fullmatch(r'prop\d{1,3}', x): return 'prop<n>'
        if _re.fullmatch(r'\x05[A-Za-z0-9]{20,30}', x): return '\\x05<encoded FMTID>'
        return 'other-name(len %d)' % len(x)
    for i, e in sorted(paths.items()):
        pass
    for i in sorted(paths):
        e = ents[i]; path = paths[i]
        ptxt = '/'.join(lab(x) for x in path[1:]) if len(path) > 1 else lab(path[0])
        kind = {1: 'storage', 2: 'stream', 5: 'root'}.get(e[1], 'type%d' % e[1])
        P[pre + '%s "%s"' % (kind, ptxt)] += 1
        if e[1] == 2 and grab is not None and path[-1].replace('\x00', '') == 'InkStream':
            sd = stream(e)
            if sd is not None: grab.append(sd)
        if e[1] == 2:
            P[pre + 'stream "%s" size class %s' % (ptxt, 'mini' if e[3] < cutoff else 'regular')] += 1
            s = stream(e) if e[3] >= 48 else None
            if s and len(s) >= 48 and struct.unpack_from('<H', s, 0)[0] == 0xFFFE:
                nsets = struct.unpack_from('<I', s, 24)[0]
                if nsets > 8: P[pre + 'property stream with >8 sets'] += 1; continue
                for j in range(nsets):
                    if 28 + 20 * (j + 1) > len(s): break
                    fm = s[28 + 20 * j:28 + 20 * j + 16]; o = struct.unpack_from('<I', s, 28 + 20 * j + 16)[0]
                    guid = '%08X-%04X-%04X-%s-%s' % (struct.unpack_from('<IHH', fm) + (fm[8:10].hex().upper(), fm[10:].hex().upper()))
                    if o + 8 > len(s): continue
                    np_ = struct.unpack_from('<I', s, o + 4)[0]
                    P[pre + 'property set %s in "%s": properties=%s' % (guid, ptxt, np_ if np_ <= 40 else '>40')] += 1
                    for q in range(min(np_, 64)):
                        if o + 8 + 8 * (q + 1) > len(s): break
                        pid, po = struct.unpack_from('<II', s, o + 8 + 8 * q)
                        ty = struct.unpack_from('<H', s, o + po)[0] if o + po + 2 <= len(s) else None
                        P[pre + 'prop %s id=0x%X type=%s' % (guid[:8], pid, hex(ty) if ty is not None else '?')] += 1
    return P
