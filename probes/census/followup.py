"""Follow-up questions of the census (README.md, "Follow-ups"): grey 34720 pages, 34718 header byte pairs, code 4 profiles.
usage: python3 -I -B followup.py <work> grey|b18|g4      (<work> as census.py: files.tsv; reads one file at a time; prints counts, offsets, sizes only)"""
import os, sys, struct, subprocess
from collections import Counter
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE)
import census as C
def pages(work):
    for i, ri, p in C.load_files(work):
        with open(p, 'rb') as f: d = f.read()
        if d[:4] != C.MAGIC: continue
        R = C.new_R()
        for pn, tags in C.ifds(d, R): yield i, pn, tags, d
def strips(tags, d):
    so, sc = C.tv(tags, 273) or [], C.tv(tags, 279) or []
    return [d[o:o + l] for o, l in zip(so, sc) if o + l <= len(d)]
def grey(work):
    for i, pn, tags, d in pages(work):
        if (C.tv(tags, 259) or [0])[0] != 34720: continue
        for s in strips(tags, d):
            if len(s) < 86 or struct.unpack_from('<H', s, 80)[0] != 1: continue
            rc, out = C.run_c(['34720'], s)
            subs = sorted(l.split()[1] for l in out.splitlines() if l.startswith('sum tile_substreams_') and int(l.split()[2]))
            f = [l for l in out.splitlines() if l.startswith('fail')]
            print('file %d page %d: u16@80 %d @82 %d, SPP %s BPS %s Photometric %s, substreams %s, H %d W %d TW %d, exit %d%s' % (
                i, pn, *struct.unpack_from('<HH', s, 80), (C.tv(tags, 277) or ['-'])[0], C.tv(tags, 258), (C.tv(tags, 262) or ['-'])[0],
                ' '.join(subs), *struct.unpack_from('<II', s, 60), struct.unpack_from('<H', s, 84)[0], rc, ' ' + f[0][:80] if f else ''))
def b18(work):
    pair = {k: Counter() for k in range(0, 40, 2)}; tok = Counter(); n = 0; byb = Counter()
    for i, pn, tags, d in pages(work):
        if (C.tv(tags, 259) or [0])[0] != 34718: continue
        for s in strips(tags, d):
            if len(s) < 40: continue
            n += 1; tok[s[26:30].decode('latin1')] += 1
            for k in pair: pair[k]['%02x%02x' % (s[k], s[k + 1])] += 1
            byb[(s[26:30].decode('latin1'), '%02x%02x' % (s[14], s[15]), '%02x%02x' % (s[16], s[17]), '%02x%02x' % (s[30], s[31]))] += 1
    print('34718 strips', n, dict(tok))
    for k, c in pair.items():
        print('bytes %2d-%2d: %d distinct' % (k, k + 1, len(c)), ' '.join('%s x%d' % kv for kv in c.most_common(8)) if len(c) <= 8 else '(first 3: %s)' % ' '.join('%s x%d' % kv for kv in c.most_common(3)))
    print('token, @14-15, @16-17, @30-31 combinations:')
    for k, v in byb.most_common(20): print('  ', k, v)
def raw_ifd_offsets(d):
    off = struct.unpack_from('<I', d, 4)[0]; out = []; seen = set()
    while off and off not in seen and off + 2 <= len(d):
        seen.add(off); out.append(off); n = struct.unpack_from('<H', d, off)[0]
        if off + 2 + 12 * n + 4 > len(d): break
        off = struct.unpack_from('<I', d, off + 2 + 12 * n)[0]
    return out
def rational(d, ifd, tag):
    n = struct.unpack_from('<H', d, ifd)[0]
    for k in range(n):
        t, ty, c, v = struct.unpack_from('<HHII', d, ifd + 2 + 12 * k)
        if t == tag and ty == 5 and c == 1 and v + 8 <= len(d): return '%d/%d' % struct.unpack_from('<II', d, v)
    return None
def g4(work):
    prof = Counter(); eof = Counter()
    for i, pn, tags, d in pages(work):
        if (C.tv(tags, 259) or [0])[0] != 4: continue
        # re-read tag entries for the offsets of non-inline values
        ifd = raw_ifd_offsets(d)[pn]
        H = (C.tv(tags, 257) or [None])[0]; W = (C.tv(tags, 256) or [None])[0]
        rps = (C.tv(tags, 278) or [None])[0]; ss = strips(tags, d)
        desc = []
        for t in sorted(tags):
            ty, c, v = tags[t]
            if ty == 5: desc.append('%d=%s' % (t, rational(d, ifd, t)))
            elif ty in (3, 4) and v is not None and len(v) <= 3 and t not in (273, 279, 256, 257): desc.append('%d=%s' % (t, ','.join(map(str, v))))
            else: desc.append('%d:type%d x%d' % (t, ty, c))
        prof['rps %s H %s; ' % ('=H' if rps == H else rps, 'ok') + ' '.join(desc)] += 1
        for s in ss:
            bits = ''.join(format(b, '08b') for b in s[-12:]); pat = '000000000001' * 2
            q = bits.rfind(pat)
            if q < 0: eof['no EOFB in the last 12 bytes'] += 1
            else:
                after = len(bits) - (q + 24); eof['EOFB found; bits after it: %d (bytes %d, nonzero tail bits %s)' % (after, after // 8, '1' in bits[q + 24:])] += 1
    for k, v in prof.most_common(): print(v, k)
    for k, v in eof.most_common(): print(v, k)
if __name__ == '__main__':
    {'grey': grey, 'b18': b18, 'g4': g4}[sys.argv[2]](sys.argv[1])
