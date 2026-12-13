"""Refusals census (README.md, "Refusals against the share"): how many raster pages of the share meet each refusal of the specs.
Counts, sizes and offsets only; no name, text or pixel is printed or stored. Python 3 stdlib; run as python3 -I -B.
  refusals.py scan   <work> <list> [--only A-B] [--fresh]   one file at a time (for a slow share), resumable; one result file per file in <work>/res. For a local
                                                             disk, several runs at once with different --only. The last tab column of a line is the path (a plain list: the line).
                                                             Exit 0: every file has a result; 3: some could not be read (no result written, a rerun takes them up); 4: one read took over 60 s.
  refusals.py report <work> [--files]                       totals; --files: pages and files that meet each refusal only
  refusals.py samples <work> <dir-of-sample-mdi> <dir-of-keys>  code 4 pages of the local sample MDI files against their key TIFFs (tiffutil -none output, in <dir-of-keys>/k<N>.tif)
The C half is refusals.c (CC -O2), found as ./refusals or $REFUSALS_BIN. File index = line order of the list, 0-based."""
import os, sys, json, struct, subprocess, threading, time
from collections import Counter

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.environ.get('REFUSALS_BIN', os.path.join(HERE, 'refusals'))
MAGIC = b'EP*\0'
ROW = {'4': {(1, 1, 0)}, '34718': {(1, 1, 1)}, '34720': {(8, 3, 2), (8, 1, 1)}, '34719': {(8, 3, 2)}}   # MDI-FORMAT 1: (258, 277, 262) by kind
READS = {256: 1, 257: 1, 258: 0, 259: 1, 262: 1, 273: 1, 277: 1, 278: 1, 279: 1, 296: 1}   # the integer tags a decoder reads: type 3 or 4, this count (258: as tag 277)
OTHER = {282: 5, 283: 5, 306: 2, 37679: 7, 37680: 7, 37681: 7, 37686: 7}                  # the rest it reads: this type (count 1 for 282, 283)
TYPES = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 6: 1, 7: 1, 8: 2, 9: 4, 10: 8, 11: 4, 12: 8, 13: 4, 16: 8, 17: 8, 18: 8}
FIXED = {256, 257, 258, 259, 262, 266, 273, 277, 278, 279, 282, 283, 284, 293, 296, 317, 322, 323, 324, 325, 254, 330}   # exact count recorded; others bucketed
LONGTAGS = {272, 305, 306, 315, 37679, 37680, 37681, 37686, 37677, 37678}


class Result(dict):
    def __missing__(self, k):
        self[k] = Counter()
        return self[k]


def run_c(args, data):
    try:
        r = subprocess.run([BIN] + args, input=data, capture_output=True, timeout=900)
    except subprocess.TimeoutExpired:
        return -9, 'fail timeout'
    return r.returncode, r.stdout.decode('latin1')


def merge_c(R, out, cat):
    """'sum' lines add, 'max' lines take the largest; -> the 'fail' lines (they hold sizes and offsets, never content)"""
    fails = []
    for line in out.splitlines():
        p = line.split(' ', 2)
        if p[0] == 'sum':
            R[cat][p[1]] += int(p[2])
        elif p[0] == 'max':
            m = R['max_' + cat]
            m[p[1]] = max(m.get(p[1], -1), int(p[2]))
        elif p[0] == 'fail':
            fails.append(line[5:])
    return fails


def put_max(R, cat, key, v):
    m = R['max_' + cat]
    m[key] = max(m.get(key, -1), v)


# ---------------------------------------------------------------- the container
def parse(d, R):
    """Hostile walk of the IFD chain, raw: -> pages [dict(off, n, entries [(tag, type, count, raw value, loc, size)], end)]; counts into R"""
    u16 = lambda o: struct.unpack_from('<H', d, o)[0]
    u32 = lambda o: struct.unpack_from('<I', d, o)[0]
    pages = []
    seen = set()
    off = u32(4)
    R['ifd_order']['first IFD offset %s' % ('word-aligned' if off % 2 == 0 else 'odd')] += 1
    while off:
        if off in seen:
            R['chain']['cycle'] += 1
            break
        if len(pages) >= 10000:
            R['chain']['over 10000 pages'] += 1
            break
        if off + 2 > len(d):
            R['chain']['IFD offset past the end'] += 1
            break
        n = u16(off)
        if off + 2 + 12 * n + 4 > len(d):
            R['chain']['IFD cut short'] += 1
            break
        entries = []
        for i in range(n):
            tag, ty, cnt, val = struct.unpack_from('<HHII', d, off + 2 + 12 * i)
            size = TYPES.get(ty, 0) * cnt
            loc = off + 2 + 12 * i + 8 if size <= 4 else val
            entries.append((tag, ty, cnt, val, loc, size))
        nxt = u32(off + 2 + 12 * n)
        pages.append(dict(off=off, n=n, entries=entries, end=off + 2 + 12 * n + 4, next=nxt))
        seen.add(off)
        R['ifd_order']['IFD offset %s' % ('word-aligned' if off % 2 == 0 else 'odd')] += 1
        if nxt:
            R['ifd_order']['next IFD offset %s' % ('above this one' if nxt > off else 'below this one')] += 1
        off = nxt
    put_max(R, 'misc', 'pages in a file', len(pages))
    return pages


def values(d, e):
    """the values of a SHORT, LONG or RATIONAL entry as a list (RATIONAL as (num, den)), or None"""
    tag, ty, cnt, val, loc, size = e
    if ty not in (3, 4, 5) or cnt > 1 << 20 or loc + size > len(d):
        return None
    if ty == 3:
        return list(struct.unpack_from('<%dH' % cnt, d, loc))
    if ty == 4:
        return list(struct.unpack_from('<%dI' % cnt, d, loc))
    return [struct.unpack_from('<II', d, loc + 8 * i) for i in range(cnt)]


def tagmap(entries):
    m = {}
    for e in entries:
        m.setdefault(e[0], e)
    return m


def vals1(d, tm, t):
    e = tm.get(t)
    v = values(d, e) if e else None
    return v


def overlaps(rngs, R):
    """rngs [(start, end, kind, page)]; counts overlapping pairs by kinds, and strips shared by two pages"""
    rs = sorted(r for r in rngs if r[1] > r[0])
    active = []
    for r in rs:
        active = [a for a in active if a[1] > r[0]]
        for a in active:
            k = '~'.join(sorted((a[2], r[2])))
            R['overlap']['%s (%s)' % (k, 'same page' if a[3] == r[3] else 'different pages')] += 1
            if a[0] == r[0] and a[1] == r[1] and a[2] == r[2] == 'strip':
                R['overlap']['strip shared whole by two pages'] += 1
        active.append(r)
    R['overlap']['ranges examined'] += len(rs)


def container(d, pages, R):
    """The order and sharing questions of §1; -> nothing (counts only)"""
    rngs = [(0, 8, 'header', -1)]
    prev_ifd_end = 0
    prev_strip = -1
    for pi, p in enumerate(pages):
        tm = tagmap(p['entries'])
        put_max(R, 'misc', 'IFD entries', p['n'])
        tags = [e[0] for e in p['entries']]
        if len(set(tags)) != len(tags):
            R['dup_tags']['page with a duplicate tag'] += 1
            for t, c in Counter(tags).items():
                if c > 1:
                    R['dup_tags']['tag %d twice or more' % t] += 1
        R['tag_order']['tags ascending' if tags == sorted(tags) else 'tags NOT ascending'] += 1
        rngs.append((p['off'], p['end'], 'ifd', pi))
        for e in p['entries']:
            tag, ty, cnt, val, loc, size = e
            if size > 4:
                rngs.append((loc, loc + size, 'val', pi))
                R['ifd_order']['out-of-line value at %s offset' % ('even' if loc % 2 == 0 else 'odd')] += 1
                if loc + size > len(d):
                    R['chain']['value outside the file'] += 1
        so, sc = vals1(d, tm, 273), vals1(d, tm, 279)
        if so is None or sc is None or len(so) != len(sc):
            R['strips']['page without 273/279 as numbers of equal count'] += 1
            continue
        R['strips']['strips on a page: %d' % len(so)] += 1
        for o, l in zip(so, sc):
            rngs.append((o, o + l, 'strip', pi))
            if o + l > len(d):
                R['strips']['strip outside the file'] += 1
            R['strips']['strip before its own IFD' if o + l <= p['off'] else 'strip NOT before its own IFD'] += 1
            R['strips']['strip starts after the previous IFD ended' if o >= prev_ifd_end else 'strip starts before the previous IFD ended'] += 1
            R['strips']['strip above the previous page\'s' if o > prev_strip else 'strip NOT above the previous page\'s'] += 1
            prev_strip = max(prev_strip, o)
            R['strips']['strip offset %s' % ('even' if o % 2 == 0 else 'odd')] += 1
        prev_ifd_end = p['end']
        # SubIFDs (330): one level, their own entries, values and strips
        for v in (vals1(d, tm, 330) or []):
            if v + 2 > len(d):
                R['chain']['SubIFD offset past the end'] += 1
                continue
            n = struct.unpack_from('<H', d, v)[0]
            if v + 2 + 12 * n + 4 > len(d):
                R['chain']['SubIFD cut short'] += 1
                continue
            rngs.append((v, v + 2 + 12 * n + 4, 'subifd', pi))
            sm = {}
            for i in range(n):
                tag, ty, cnt, val = struct.unpack_from('<HHII', d, v + 2 + 12 * i)
                size = TYPES.get(ty, 0) * cnt
                loc = v + 2 + 12 * i + 8 if size <= 4 else val
                sm.setdefault(tag, (tag, ty, cnt, val, loc, size))
                if size > 4:
                    rngs.append((loc, loc + size, 'subval', pi))
            put_max(R, 'misc', 'SubIFD entries', n)
            sso, ssc = vals1(d, sm, 273), vals1(d, sm, 279)
            for o, l in zip(sso or [], ssc or []):
                rngs.append((o, o + l, 'substrip', pi))
    overlaps(rngs, R)


# ---------------------------------------------------------------- every page, whatever its kind
def page_rules(d, p, code, R):
    """tags 278, 258/277/262 and the types and counts of every tag a decoder reads, against MDI-FORMAT 1"""
    tm = tagmap(p['entries'])
    one = lambda t: (vals1(d, tm, t) or [None])[0]
    H, rps = one(257), one(278)
    R['tag278'][code + ': ' + ('absent' if 278 not in tm else 'unreadable' if rps is None or H is None else 'equal to the height' if rps == H else 'under the height' if rps < H else 'over the height')] += 1
    b = vals1(d, tm, 258)
    R['row_tags'][code + ': ' + ('258/277/262 as the row says' if b and len(set(b)) == 1 and len(b) == one(277) and (b[0], one(277), one(262)) in ROW.get(code, ()) else '258/277/262 NOT the row')] += 1
    R['row_tags'][code + ': tag 259 not one of the four'] += code not in ROW
    for e in p['entries']:
        tag, ty, cnt = e[:3]
        if tag in READS:
            want = READS[tag] or (one(277) or 1)
            R['tag_fault']['tag read, type and count as MDI-FORMAT 1'] += ty in (3, 4) and cnt == want
            R['tag_fault']['%s: tag %d type %d count %d' % (code, tag, ty, cnt)] += not (ty in (3, 4) and cnt == want)
        elif tag in OTHER:
            ok = ty == OTHER[tag] and (tag not in (282, 283) or cnt == 1)
            R['tag_fault']['tag read, type and count as MDI-FORMAT 1'] += ok
            R['tag_fault']['%s: tag %d type %d count %s' % (code, tag, ty, cnt if tag in (282, 283) else 'any')] += not ok
    for t in (266, 274, 292, 293, 317, 322, 324):
        R['tag_present']['%s: tag %d present' % (code, t)] += t in tm


def file_totals(d, pages, R):
    """sums over one file (spec 0001 8), and tag values named by two pages"""
    px = st = 0
    by = Counter()
    off = {37679: Counter(), 37681: Counter(), 37686: Counter()}
    for p in pages:
        tm = tagmap(p['entries'])
        one = lambda t: (vals1(d, tm, t) or [None])[0]
        if one(259) in (34718, 34720, 4):
            px += (one(256) or 0) * (one(257) or 0)
            st += sum(vals1(d, tm, 279) or [])
        for e in p['entries']:
            if e[0] in off and e[5] > 4:
                by[e[0]] += e[5]
                off[e[0]][e[4]] += 1
                if e[0] == 37686:
                    R['marks']['pages with tag 37686'] += 1
                    if e[4] + 8 <= len(d) and e[5] >= 8:
                        put_max(R, 'marks', 'inflated size the header names, largest', struct.unpack_from('<I', d, e[4] + 4)[0])
    put_max(R, 'file_totals', 'pixels of all picture pages', px)
    put_max(R, 'file_totals', 'strip bytes of all picture pages', st)
    put_max(R, 'file_totals', 'bytes of tag 37686', by[37686])
    put_max(R, 'file_totals', 'bytes of tags 37679, 37681 and 37686', sum(by.values()))
    R['file_caps']['file: pixels over 20,000,000,000'] += px > 20000000000
    R['file_caps']['file: tags 37679, 37681, 37686 sum over the file size'] += sum(by.values()) > len(d)
    R['file_caps']['file: over 2 GiB'] += len(d) > 2 << 30
    for t, c in off.items():
        R['shared_values']['tag %d: pages naming a value another page names' % t] += sum(v for v in c.values() if v > 1)
        R['shared_values']['tag %d: values named' % t] += len(c)


# ---------------------------------------------------------------- one page
def dpi_of(r):
    return None if r is None or r[1] == 0 else r[0] / r[1]


def page_tags(d, p, code, R):
    """(a): tags 282, 283, 296 and the page size in points; -> (W, H, xres, yres, unit)"""
    tm = tagmap(p['entries'])
    W = (vals1(d, tm, 256) or [None])[0]
    H = (vals1(d, tm, 257) or [None])[0]
    desc = []
    res = {}
    for t in (282, 283):
        e = tm.get(t)
        if e is None:
            desc.append('%d absent' % t)
            res[t] = None
            continue
        v = values(d, e)
        if e[1] != 5 or e[2] != 1 or v is None:
            desc.append('%d type %d count %d' % (t, e[1], e[2]))
            res[t] = None
            continue
        res[t] = v[0]
        desc.append('%d=(RATIONAL %d/%d)' % (t, v[0][0], v[0][1]))
    e = tm.get(296)
    if e is None:
        desc.append('296 absent')
        unit = None
    else:
        v = values(d, e)
        desc.append('296=(type %d count %d value %s)' % (e[1], e[2], v[0] if v else '?'))
        unit = v[0] if v and e[2] == 1 else None
    R['res_' + code][' '.join(desc)] += 1
    x, y = dpi_of(res[282]), dpi_of(res[283])
    if x is None or y is None:
        R['page_size'][code + ': tags 282/283 do not give a resolution'] += 1
        return W, H, x, y, unit
    R['dpi_' + code]['%g x %g' % (x, y)] += 1
    R['page_size'][code + ': 282 and 283 differ'] += x != y
    if not (50 <= x <= 2400 and 50 <= y <= 2400):
        R['page_size'][code + ': dpi outside 50..2400'] += 1
    if unit != 2:
        R['page_size'][code + ': unit not 2'] += 1
    if W and H:
        pw, ph = W / x * 72, H / y * 72
        R['page_size'][code + ': width under 3 pt' if pw < 3 else code + ': width not under 3 pt'] += 1
        R['page_size'][code + ': height under 3 pt' if ph < 3 else code + ': height not under 3 pt'] += 1
        R['page_size'][code + ': a side over 14400 pt' if max(pw, ph) > 14400 else code + ': no side over 14400 pt'] += 1
        put_max(R, 'size_pt', code + ' max side', int(max(pw, ph)))
        m = R['min_size_pt']
        m[code + ' min side'] = min(m.get(code + ' min side', 1e9), min(pw, ph))
    return W, H, x, y, unit


def check34720_header(s, W, H, tags, R):
    """the constants of §10's table: counts of every departure"""
    if len(s) < 86:
        R['hdr34720']['strip under 86 bytes'] += 1
        return
    u32 = lambda o: struct.unpack_from('<I', s, o)[0]
    u16 = lambda o: struct.unpack_from('<H', s, o)[0]
    if s[:8] != b'PTC+MSHM':
        R['hdr34720']['no PTC+MSHM'] += 1
    for o, v, nm in ((8, 0x14, 'u32@8 != 0x14'), (24, 1, 'u32@24 != 1'), (76, 8, 'u32@76 != 8')):
        if u32(o) != v:
            R['hdr34720'][nm] += 1
    for a, b, nm in ((12, 20, 'bytes 12-19 not all 0'), (28, 40, 'bytes 28-39 not all 0'), (56, 60, 'bytes 56-59 not all 0')):
        if any(s[a:b]):
            R['hdr34720'][nm] += 1
    if u32(20) != len(s) - 86 or u32(40) != len(s) - 86:
        R['hdr34720']['u32@20 or @40 != strip length - 86'] += 1
    if u16(44) != 2 or u16(46) != 1:
        R['hdr34720']['u16@44/46 != 2, 1'] += 1
    if u32(48) != u32(52) or u32(48) not in (0xd567, 0x4cd36, 0x8ed91):
        R['hdr34720']['48 != 52 or not one of the three'] += 1
    if u32(68) != u32(72):
        R['hdr34720']['68 != 72'] += 1
    if (u32(60), u32(64)) != (H, W):
        R['hdr34720']['height/width differ from tags 257/256'] += 1
    c = u16(80)
    if u16(80) != u16(82) or c not in (1, 3):
        R['hdr34720']['(80, 82) not (3, 3) or (1, 1)'] += 1
    spp = tags.get(277)
    if spp is not None and spp != c:
        R['hdr34720']['(80, 82) differs from tag 277'] += 1
    R['hdr34720']['checked'] += 1


def check34718_header(s, W, H, R):
    if len(s) < 40:
        R['hdr34718']['strip under 40 bytes'] += 1
        return
    k = bytes([0x18, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff])
    if s[:14] != k:
        R['hdr34718']['bytes 0-13 differ'] += 1
    if s[16:24] != bytes([0xff] * 4 + [0] * 4):
        R['hdr34718']['bytes 16-23 differ'] += 1
    if s[24:26] != b'\x96\x00':
        R['hdr34718']['bytes 24-25 differ'] += 1
    if s[26:30] not in (b'BLCR', b'BLCT'):
        R['hdr34718']['token not BLCR/BLCT'] += 1
    h, w = struct.unpack_from('<II', s, 32)
    if (h, w) != (H, W):
        R['hdr34718']['height/width differ from tags 257/256'] += 1
    R['hdr34718']['checked'] += 1


# ---------------------------------------------------------------- BLCT
def bpgr(B, n, d):
    """one BPGR stream (MDI-FORMAT 12): -> (values, used bits, non-zero pad bits); ValueError if the data runs out or a run points past the last zero value"""
    sb = [(c >> (7 - i)) & 1 for c in d for i in range(8)]
    pos = [0]
    padnz = 0

    def take(k):
        if pos[0] + k > len(sb):
            raise ValueError('short')
        r = 0
        for _ in range(k):
            r = 2 * r + sb[pos[0]]
            pos[0] += 1
        return r
    v = [0] * n
    sg = [0] * n
    for _ in range(B):
        sig = [i for i in range(n) if v[i]]
        idx = [i for i in range(n) if not v[i]]
        for i in sig:
            v[i] = 2 * v[i] + take(1)
        c = 8
        i = 0
        while i < len(idx):
            k = c >> 2
            if not take(1):
                i += 1 << k
                c += 3 if k else 2
            else:
                s = take(1)
                i += take(k)
                if i >= len(idx):
                    raise ValueError('run past the last zero value')
                v[idx[i]] = 1
                sg[idx[i]] = s
                i += 1
                c = max(c - (5 if k else 0), 0)
        while pos[0] % 8:
            padnz += take(1)
    return [-a if s else a for a, s in zip(v, sg)], pos[0], padnz


def u32b(b, q):
    return struct.unpack_from('<I', b, q)[0]


def blct(s, R):
    """(d): sections, BITV / PTRS counts and spare bits, POSI and its four BPGR streams, the sizes of RESI and PAGE; counts only"""
    import zlib
    try:
        n = u32b(s, 68)
        off = [u32b(s, 72 + 4 * i) for i in range(n)] + [len(s) - 24]
    except struct.error:
        R['blct']['header too short'] += 1
        return
    S = {}
    if any(x > y or y > len(s) - 24 for x, y in zip(off, off[1:])) or n != 5:
        R['blct']['section offsets or count not as seen'] += 1
        return
    for i in range(n):
        S[s[24 + off[i]:28 + off[i]].decode('latin1')] = s[24 + off[i]:24 + off[i + 1]]
    R['blct']['sections: ' + ' '.join(S)] += 1
    for k, v in S.items():
        put_max(R, 'blct', 'section %s bytes' % k, len(v))
    b = S.get('BITV')
    if b and len(b) >= 12:
        N = u32b(b, 8)
        put_max(R, 'blct', 'marks N (BITV)', N)
        nb = (N + 7) // 8
        sp = [(b[12 + nb - 1] >> j) & 1 for j in range(0, (8 * nb - N))] if nb and len(b) >= 12 + nb else []
        R['blct']['BITV spare bits examined'] += len(sp)
        R['blct']['BITV spare bits nonzero'] += sum(sp)
        R['blct']['BITV length == 12 + ceil(N/8)'] += len(b) == 12 + nb
        ones = sum(((b[12 + i // 8] >> (7 - i % 8)) & 1) for i in range(N)) if len(b) >= 12 + nb else -1
    else:
        N = ones = None
    pt = S.get('PTRS')
    if pt and len(pt) >= 13:
        zc = u32b(pt, 8)
        fl = pt[12]
        oc = u32b(pt, 13) if fl else 0
        R['blct']['PTRS flag %d' % fl] += 1
        q = 17 if fl else 13
        blocks = []
        try:
            while q + 8 <= len(pt):
                raw, c = struct.unpack_from('<II', pt, q + 0)
                z = zlib.decompress(pt[q + 8:q + 8 + c])
                q += 8 + c
                idx = []
                i = 0
                while i < len(z):
                    if z[i] < 255:
                        idx.append(z[i])
                        i += 1
                    else:
                        idx.append(255 + z[i + 1] * 256 + z[i + 2])
                        i += 3
                blocks.append((raw == len(z), idx))
        except Exception:
            R['blct']['PTRS zlib error'] += 1
        R['blct']['PTRS blocks = 1 + flag: %s' % (len(blocks) == 1 + fl)] += 1
        R['blct']['PTRS block raw sizes right'] += all(x[0] for x in blocks)
        if blocks:
            R['blct']['PTRS block 1 has the count of 0 bits: %s' % (len(blocks[0][1]) == zc)] += 1
            put_max(R, 'blct', 'DICT index max (block 1)', max(blocks[0][1] or [0]))
            put_max(R, 'blct', 'zero marks (DICT shapes drawn)', zc)
        if fl and len(blocks) > 1:
            R['blct']['PTRS block 2 has the count of 1 bits: %s' % (len(blocks[1][1]) == oc)] += 1
            put_max(R, 'blct', 'PAGE index max (block 2)', max(blocks[1][1] or [0]))
        if N is not None and ones is not None:
            R['blct']['BITV ones == N - PTRS zeros: %s' % (ones == N - zc)] += 1
    for k in ('RESI', 'PAGE'):
        v = S.get(k)
        if v is None:
            continue
        q = v.find(b'\x96\x00BLC', 0, 24)
        if q < 0:
            R['blct']['no BLC image header in ' + k] += 1
            continue
        rc, out = run_c(['blc', str(q)], v)
        for line in out.splitlines():
            p = line.split(' ', 2)
            if p[0] == 'sum':
                R['c:blct_' + k][p[1]] += int(p[2])
            elif p[0] == 'max':
                put_max(R, 'c:blct_' + k, p[1], int(p[2]))
        if k == 'PAGE':
            m = R['max_c:blct_PAGE']
            put_max(R, 'blct', 'PAGE atlas shapes (the smaller colour of the last row)', min(m.get('blcimg_lastrow_ones', 0), m.get('blcimg_lastrow_zeros', 0)))
    po = S.get('POSI')
    if po and len(po) >= 24:
        x, y, nn, L, nbits = struct.unpack_from('<HHIII', po, 8)
        R['blct']['POSI N == BITV N: %s' % (nn == N)] += 1
        R['blct']['POSI line-bit count == N: %s' % (nbits == nn)] += 1
        put_max(R, 'blct', 'POSI lines L', L)
        nbytes = (nbits + 7) // 8
        lb = po[24:24 + nbytes]
        ones_l = sum((lb[i // 8] >> (7 - i % 8)) & 1 for i in range(min(nbits, 8 * len(lb))))
        R['blct']['POSI L == ones of the line bits: %s' % (ones_l == L)] += 1
        R['blct']['POSI first line bit is 1: %s' % bool(lb and lb[0] >> 7)] += 1
        sp = [(lb[-1] >> j) & 1 for j in range(0, 8 * nbytes - nbits)] if lb else []
        R['blct']['POSI line bits: spare bits examined'] += len(sp)
        R['blct']['POSI line bits: spare bits nonzero'] += sum(sp)
        q = 24 + nbytes
        for si in range(4):
            if q + 21 > len(po):
                R['blct']['BPGR stream %d missing' % si] += 1
                break
            a, ver = struct.unpack_from('<HH', po, q)
            if (a, ver, po[q + 4:q + 8]) != (20, 110, b'BPGR'):
                R['blct']['BPGR stream %d header differs' % si] += 1
                break
            two, B, cnt = struct.unpack_from('<III', po, q + 8)
            R['blct']['BPGR constants 20 110 2: %s' % (two == 2)] += 1
            R['blct']['BPGR first data byte == B: %s' % (po[q + 20] == B)] += 1
            put_max(R, 'blct', 'BPGR B', B)
            put_max(R, 'blct', 'BPGR values n', cnt)
            R['blct']['BPGR n == %s: %s' % ('N' if si < 2 else 'L - 1', cnt == (nn if si < 2 else L - 1))] += 1
            try:
                if B > 16 or cnt > 1 << 20:
                    raise ValueError('cap')
                vals, used, padnz = bpgr(B, cnt, po[q + 21:])
            except ValueError as e:
                R['blct']['BPGR stream decode error: ' + str(e)] += 1
                break
            R['blct']['BPGR pad bits nonzero (all planes, 4 streams)'] += padnz
            q = q + 21 + used // 8
        else:
            R['blct']['BPGR: the four streams end exactly at the end of POSI: %s' % (q == len(po))] += 1


# ---------------------------------------------------------------- one file
def scan_file(idx, path, watchdog):
    R = Result()
    t0 = time.time()
    watchdog(idx, True)
    with open(path, 'rb') as f:
        d = f.read()
    watchdog(idx, False)
    put_max(R, 'misc', 'file bytes', len(d))
    put_max(R, 'misc', 'read ms', int((time.time() - t0) * 1000))
    if d[:4] != MAGIC or len(d) < 8:
        R['files']['no MDI magic'] += 1
        return R, []
    pages = parse(d, R)
    container(d, pages, R)
    file_totals(d, pages, R)
    R['files']['read'] += 1
    notes = []
    for pn, p in enumerate(pages):
        tm = tagmap(p['entries'])
        comp = (vals1(d, tm, 259) or [None])[0]
        code = str(comp)
        page_rules(d, p, code, R)
        R['kinds'][code] += 1
        for e in p['entries']:
            tag, ty, cnt, val, loc, size = e
            if code in ('34718', '34720', '4'):
                c = ('n=%d' % cnt if tag in FIXED else ('n>1 (text/bytes)' if tag in LONGTAGS and cnt > 1 else 'n=%d' % cnt))
                R['tagtype_' + code]['tag %d type %d %s' % (tag, ty, c)] += 1
                R['tagloc_' + code]['tag %d %s' % (tag, 'inside the entry' if size <= 4 else 'outside')] += 1
            if tag in (37679, 37680, 37681, 37686, 37677, 37678):
                put_max(R, 'tagbytes', 'tag %d bytes' % tag, size)
        if comp not in (34718, 34720, 4):
            continue
        so, sc = vals1(d, tm, 273) or [], vals1(d, tm, 279) or []
        W, H, x, y, unit = page_tags(d, p, code, R)
        R['pages']['raster pages ' + code] += 1
        if len(so) != 1 or len(sc) != 1 or so[0] + sc[0] > len(d) or W is None or H is None:
            R['pages']['page without one whole strip or size (not examined)'] += 1
            continue
        s = d[so[0]:so[0] + sc[0]]
        put_max(R, 'geometry_' + code, 'W', W)
        put_max(R, 'geometry_' + code, 'H', H)
        put_max(R, 'geometry_' + code, 'pixels', W * H)
        put_max(R, 'geometry_' + code, 'strip bytes', len(s))
        m = R['min_geometry_' + code]
        m['W'] = min(m.get('W', 1 << 40), W)
        m['H'] = min(m.get('H', 1 << 40), H)
        R['caps']['%s: a side over 20000 px' % code] += (W > 20000 or H > 20000)
        R['caps']['%s: pixels over 120,000,000' % code] += (W * H > 120000000)
        R['caps']['%s: strip over 256 MiB' % code] += (len(s) > 256 << 20)
        if code == '34720':
            tagv = {t: (vals1(d, tm, t) or [None])[0] for t in (277,)}
            check34720_header(s, W, H, tagv, R)
            rc, out = run_c(['34720'], s)
            fl = merge_c(R, out, 'c34720')
            if len(s) >= 72:
                hv = struct.unpack_from('<I', s, 68)[0]
                R['hdr_res_vs_tags']['header %d, tags %s x %s' % (hv, ('%g' % x) if x else '-', ('%g' % y) if y else '-')] += 1
                if hv == 0:
                    R['hdr_res_zero']['header 0, tags %s x %s dpi' % (('%g' % x) if x else '-', ('%g' % y) if y else '-')] += 1
                else:
                    exp = round(x * 39.3701) if x else None
                    R['hdr_res_agree']['header agrees with tag 282 (pixels per metre within 1)' if exp is not None and abs(exp - hv) <= 1 else 'header nonzero and differs from the tags'] += 1
        elif code == '34718':
            check34718_header(s, W, H, R)
            rc, out = run_c(['34718'], s)
            fl = merge_c(R, out, 'c34718')
            if rc == 0 and s[26:30] == b'BLCT':
                blct(s, R)
        else:
            rc, out = run_c(['g4', str(W), str(H)], s)
            fl = merge_c(R, out, 'c4')
            R['g4_size']['W %d H %d%s' % (W, H, ', W multiple of 8' if W % 8 == 0 else '')] += 1
        if rc not in (0, 1):
            fl.append('C program exit %d' % rc)
        if rc:
            notes.append(dict(file=idx, page=pn, code=code, rc=rc, fails=fl[:4]))
    return R, notes


def load_list(path):
    return [l.rstrip('\r\n').split('\t')[-1] for l in open(path) if l.strip()]


def cmd_scan(work, lst, fresh, only):
    files = load_list(lst)
    os.makedirs(os.path.join(work, 'res'), exist_ok=True)
    idxs = list(range(len(files)))
    if only:
        idxs = [i for i in idxs if only[0] <= i <= only[1]]
    state = {'i': None, 't': 0}

    def watchdog(i, start):
        state['i'], state['t'] = (i, time.time()) if start else (None, 0)

    def dog():
        while True:
            time.sleep(2)
            if state['i'] is not None and time.time() - state['t'] > 60:
                print('STOP: reading file index %d took over 60 s' % state['i'], flush=True)
                os._exit(4)
    threading.Thread(target=dog, daemon=True).start()
    t0 = time.time()
    done = missed = 0
    for i in idxs:
        out = os.path.join(work, 'res', '%d.json' % i)
        if os.path.exists(out) and not fresh:
            continue
        try:
            R, notes = scan_file(i, files[i], watchdog)
        except OSError as e:            # the file could not be read: no result, so a rerun takes it up
            watchdog(i, False)
            missed += 1
            print('file %d not read (%s)' % (i, type(e).__name__), flush=True)
            continue
        except Exception as e:
            R, notes = Result(), [dict(file=i, page=-1, code='?', rc=-1, fails=['exception %s' % type(e).__name__])]
        json.dump(dict(r=R, notes=notes), open(out + '.tmp', 'w'))
        os.replace(out + '.tmp', out)
        done += 1
        print('file %d done (%d in this run, %.0f s)' % (i, done, time.time() - t0), flush=True)
    print('scan finished, %d not read' % missed, flush=True)
    return 3 if missed else 0


def merged(work):
    A = Result()
    notes = []
    nf = 0
    for fn in os.listdir(os.path.join(work, 'res')):
        if not fn.endswith('.json'):
            continue
        nf += 1
        x = json.load(open(os.path.join(work, 'res', fn)))
        notes += x['notes']
        for cat, c in x['r'].items():
            if cat.startswith('max_'):
                for k, v in c.items():
                    A[cat][k] = max(A[cat].get(k, -1), v)
            elif cat.startswith('min_'):
                for k, v in c.items():
                    A[cat][k] = min(A[cat].get(k, 1e18), v)
            else:
                for k, v in c.items():
                    A[cat][k] += v
    return A, notes, nf


def cmd_report(work):
    A, notes, nf = merged(work)
    print('files: %d' % nf)
    for cat in sorted(A):
        c = A[cat]
        print('\n-- %s' % cat)
        for k, v in sorted(c.items(), key=lambda kv: (-kv[1] if not cat.startswith(('max_', 'min_')) else 0, kv[0]))[:150]:
            if v or cat.startswith(('max_', 'min_')):
                print('  %-100s %s' % (k, v))
    print('\n-- pages with a non-zero exit (file index, page, code)')
    for n in sorted(notes, key=lambda n: (n['file'], n['page'])):
        print('  file %d page %d code %s exit %s: %s' % (n['file'], n['page'], n['code'], n['rc'], '; '.join(n['fails'])[:200]))


# what each refusal is read from: (category, part of the key); a file meets it when any of its counts is over 0
REFUSALS = [
    ('bad-container: no MDI magic', [('files', 'no MDI magic')]),
    ('bad-container: IFD chain broken (past the end, cut short, cycle, value or SubIFD outside)', [('chain', '')]),
    ('bad-container: next IFD offset not above', [('ifd_order', 'below this one')]),
    ('bad-container: not exactly one strip', [('strips', 'strips on a page: 1$not'), ('strips', 'without 273/279')]),
    ('bad-container: strip outside the file', [('strips', 'strip outside')]),
    ('bad-container: strip overlaps a strip, an IFD or the header', [('overlap', 'strip~strip'), ('overlap', 'ifd~strip'), ('overlap', 'header~strip'), ('overlap', 'header~ifd'), ('overlap', 'ifd~ifd'), ('overlap', 'shared whole')]),
    ('(not a refusal: any other overlap)', [('overlap', '~val'), ('overlap', 'sub')]),
    ('bad-container: 258, 262, 277 not the row; 259 not one of four', [('row_tags', 'NOT'), ('row_tags', 'not one of')]),
    ('bad-container: 278 under the height', [('tag278', 'under')]),
    ('(not a refusal: 278 absent)', [('tag278', 'absent')]),
    ('bad-container: a tag it reads twice', [('dup_tags', 'page with')]),
    ('bad-container: a tag it reads of another type or count', [('tag_fault', ': tag')]),
    ('page-size: 282, 283 give no resolution, 296 not 2, dpi outside 50..2400, side outside 3..14400 pt', [('page_size', 'do not give'), ('page_size', 'unit not 2'), ('page_size', 'dpi outside'), ('page_size', 'width under'), ('page_size', 'height under'), ('page_size', 'a side over')]),
    ('too-large: side, pixels, strip', [('caps', '')]),
    ('too-large: the file', [('file_caps', '')]),
    ('ptc-layout: header constant', [('hdr34720', '!'), ('hdr34720', 'differ'), ('hdr34720', 'not'), ('hdr34720', 'no PTC'), ('hdr34720', 'under 86')]),
    ('ptc-layout: band, tile, substream', [('c34720', k) for k in ('page_nomagic', 'page_geometry', 'band_table_short', 'band_offsets_bad', 'band0_offset', 'band_bounds', 'tile_bad', 'band_tiles', 'tile_subs_bad', 'sub_empty_with_data', 'tile_width_rule_broken', 'page_W_is_1')]),
    ('ptc-layout: count over the full count (luma 256 M, chroma 128 M)', [('c34720', 'count_over_full')]),
    ('ptc-coder: 1 run to the segment end', [('c34720', 'substreams_with_run1')]),
    ('ptc-coder: seam pad bit', [('c34720', 'seam_pad_bits')]),
    ('ptc-coder: negative zero, unary over 4095, magnitude over 2^22', [('c34720', 'negative_zero'), ('c34720', 'unary_over_4095'), ('c34720', 'magnitude_over')]),
    ('ptc-coder: read past the end or end test', [('c34720', 'page_fail'), ('c34720', 'stream_err')]),
    ('34718: header constant', [('hdr34718', 'differ'), ('hdr34718', 'not'), ('hdr34718', 'under 40')]),
    ('34718: BLCR page does not end on its last byte', [('c34718', 'blcr_page_fail'), ('c34718', 'token_other'), ('c34718', 'blc_short')]),
    ('34718: BLCT structure', [('blct', 'nonzero'), ('blct', 'False'), ('blct', 'error'), ('blct', 'differs'), ('blct', 'missing'), ('blct', 'not as seen'), ('blct', 'too short'), ('blct', 'no BLC')]),
    ('code 4: tag 266, 293 present', [('tag_present', '4: tag 266'), ('tag_present', '4: tag 293')]),
    ('g4-coder: page refused', [('c4', 'g4_page_fail'), ('c4', 'g4_size_refused')]),
    ('(no refusal in the spec: code 4 page coded again differs from its strip)', [('c4', 'coded_again_differs')]),
    ('(tag value named by two pages)', [('shared_values', 'another page')]),
    ('C program failed or timed out, or an exception', [('notes', '')]),
]


def cmd_refused(work):
    """the count (pages, or what the counter counts) and the files that meet each refusal"""
    tot, nf, seen = [0] * len(REFUSALS), [0] * len(REFUSALS), [Counter() for _ in REFUSALS]
    n = 0
    for fn in os.listdir(os.path.join(work, 'res')):
        if not fn.endswith('.json'):
            continue
        n += 1
        x = json.load(open(os.path.join(work, 'res', fn)))
        x['r']['notes'] = {'%s' % q['code']: 1 for q in x['notes'] if q['rc'] not in (0, 1)}
        for j, (_, keys) in enumerate(REFUSALS):
            c = {}
            for cat, part in keys:
                for k, v in x['r'].get(cat, {}).items():
                    if v and (k != part[:-4] if part.endswith('$not') and k.startswith('strips on') else part in k and not part.endswith('$not')):
                        c[cat + '/' + k] = v
            seen[j].update(c)
            nf[j] += bool(c)
    print('refusal: files of %d, and each counter that is not 0' % n)
    for j, (name, _) in enumerate(REFUSALS):
        print('  %-100s files %d %s' % (name, nf[j], dict(seen[j].most_common(8)) or ''))


# ---------------------------------------------------------------- the key TIFFs of the code 4 samples
def tiff_pages(t):
    e = '<' if t[:2] == b'II' else '>'
    o = struct.unpack_from(e + 'I', t, 4)[0]
    out = []
    while o:
        n = struct.unpack_from(e + 'H', t, o)[0]
        T = {}
        for i in range(n):
            g, ty, c, v = struct.unpack_from(e + 'HHII', t, o + 2 + 12 * i)
            sz = {1: 1, 3: 2, 4: 4}.get(ty)
            if sz is None:
                continue
            a = o + 10 + 12 * i if sz * c <= 4 else v
            T[g] = struct.unpack_from(e + '%d%s' % (c, {1: 'B', 3: 'H', 4: 'I'}[ty]), t, a)
        out.append(T)
        o = struct.unpack_from(e + 'I', t, o + 2 + 12 * n)[0]
    return out


def cmd_samples(work, mdidir, keydir):
    os.makedirs(os.path.join(work, 'tmp'), exist_ok=True)
    R = Result()
    for name in sorted(os.listdir(mdidir)):
        if not name.startswith('sample-mdi-4+34720-') or not name.endswith('.mdi'):
            continue
        n = name[len('sample-mdi-4+34720-'):-4]
        d = open(os.path.join(mdidir, name), 'rb').read()
        kt = open(os.path.join(keydir, 'k%s.tif' % n), 'rb').read()
        kp = tiff_pages(kt)
        pages = parse(d, R)
        for pn, p in enumerate(pages):
            tm = tagmap(p['entries'])
            if (vals1(d, tm, 259) or [None])[0] != 4:
                continue
            W, H = vals1(d, tm, 256)[0], vals1(d, tm, 257)[0]
            so, sc = vals1(d, tm, 273)[0], vals1(d, tm, 279)[0]
            K = kp[pn]
            kW, kH = K[256][0], K[257][0]
            R['samples']['page size equals the key page\'s: %s' % ((W, H) == (kW, kH))] += 1
            R['samples']['key: compression %s, bits %s, photometric %s, orientation %s, strips %d' % (K.get(259, ['-'])[0], K.get(258, ['-'])[0], K.get(262, ['-'])[0], K.get(274, ['-'])[0], len(K[273]))] += 1
            if (W, H) != (kW, kH) or K[259][0] != 1 or K[258][0] not in (1, 8) or K.get(277, [1])[0] != 1:
                continue
            raw = b''.join(kt[a:a + c] for a, c in zip(K[273], K[279]))
            ph = K[262][0]
            if K[258][0] == 8:     # tiffutil -none writes 8 bits a pixel: black is the dark end (255 when Photometric is 0)
                if len(raw) != W * H:
                    R['samples']['key raw size differs'] += 1
                    continue
                st = (W + 7) // 8
                pk = bytearray(st * H)
                for y in range(H):
                    row = raw[y * W:(y + 1) * W]
                    for x in range(W):
                        if (row[x] >= 128) == (ph == 0):
                            pk[y * st + x // 8] |= 0x80 >> (x % 8)
                raw = bytes(pk)
                pol = 1
            else:
                pol = 1 if ph == 0 else 0
            kf = os.path.join(work, 'tmp', 'key-%s-%d.raw' % (n, pn))
            open(kf, 'wb').write(raw)
            rc, out = run_c(['g4', str(W), str(H), kf, str(pol)], d[so:so + sc])
            fl = merge_c(R, out, 'c4')
            os.remove(kf)
            print('sample %s page %d: %d x %d, exit %d' % (n, pn, W, H, rc))
            for l in out.splitlines():
                if l.split(' ')[1].startswith('g4_key') or l.startswith('fail'):
                    print('   ', l)
    for cat in ('samples', 'c4', 'max_c4'):
        print('\n-- ' + cat)
        for k, v in sorted(R[cat].items()):
            print('  %-90s %s' % (k, v))


if __name__ == '__main__':
    a = sys.argv[1:]
    if len(a) >= 3 and a[0] == 'scan':
        only = tuple(int(x) for x in a[a.index('--only') + 1].split('-')) if '--only' in a else None
        sys.exit(cmd_scan(a[1], a[2], '--fresh' in a, only))
    elif len(a) in (2, 3) and a[0] == 'report':
        cmd_refused(a[1])
        if '--files' not in a:
            cmd_report(a[1])
    elif len(a) == 4 and a[0] == 'samples':
        cmd_samples(a[1], a[2], a[3])
    else:
        print(__doc__)
