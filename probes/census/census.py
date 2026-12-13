"""Census of the two raster coders over a collection of MDI files (README.md). Python 3 stdlib only; run as python3 -I.
  census.py walk  <work> <root>...      list the MDI files under the roots (folders and files read only), write <work>/files.tsv
  census.py scan  <work> [-j 6] [--fresh] [--only A-B]   run census (the C program) on every raster strip, resumable, one result file per MDI
  census.py report <work>               totals: counts, no names; failing pages as (file index, page, strip SHA-256 prefix) with the tile and position
  census.py collect <work> <dest>       copy the MDI files that hold a failing page to <dest>/sample-census-N.mdi (N = file index), never overwriting
<work> holds real paths (files.tsv, res/): keep it in a scratch folder, never in the repo. Nothing is written under the roots.
Skips #recycle, @eaDir, #snapshot and dot-folders (any case) and ._ files; takes *.mdi, and *.tif / *.tiff only when they start with 45 50 2A 00."""
import os, sys, json, struct, hashlib, subprocess, zlib, time, threading
from collections import Counter
from concurrent.futures import ThreadPoolExecutor, wait, FIRST_COMPLETED
HERE = os.path.dirname(os.path.abspath(__file__))
CENSUS = os.environ.get('CENSUS_BIN', os.path.join(HERE, 'census'))
SKIPDIRS = {'#recycle', '@eadir', '#snapshot', '.@__thumb'}
MAGIC = b'EP*\0'
TYPES = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 6: 1, 7: 1, 8: 2, 9: 4, 10: 8, 11: 4, 12: 8, 16: 8}
TAGNAMES = {254: 'NewSubfileType', 258: 'BitsPerSample', 259: 'Compression', 262: 'Photometric', 266: 'FillOrder', 274: 'Orientation',
            277: 'SamplesPerPixel', 284: 'PlanarConfig', 292: 'T4Options', 293: 'T6Options', 296: 'ResolutionUnit', 317: 'Predictor',
            320: 'ColorMap', 322: 'TileWidth', 323: 'TileLength', 324: 'TileOffsets', 325: 'TileByteCounts', 338: 'ExtraSamples', 339: 'SampleFormat'}
# ---------------------------------------------------------------- walking
def list_dir(p):
    D, F = [], []
    with os.scandir(p) as it:
        for e in it:
            n = e.name
            if n.startswith('._'): continue
            try:
                if e.is_dir(follow_symlinks=False):
                    if n.startswith('.') or n.lower() in SKIPDIRS: continue
                    D.append(e.path)
                elif e.is_file(follow_symlinks=False) and n.lower().endswith(('.mdi', '.tif', '.tiff')): F.append(e.path)
            except OSError: pass
    return sorted(D), sorted(F)
def walk(roots, J=int(os.environ.get('WALKJ', '32')), stall=300):
    """Depth-first order, folders listed by a pool with a time limit; -> (candidates [(root index, path)], folders, stalled folders)"""
    out, folders, stalled = [], 0, []; last = [0]
    for ri, root in enumerate(roots):
        order = {}; pend = {}; res = {}
        pool = ThreadPoolExecutor(J)
        def submit(p): pend[pool.submit(list_dir, p)] = (p, time.time())
        submit(root)
        while pend:
            done, _ = wait(list(pend), timeout=30, return_when=FIRST_COMPLETED)
            for f in done:
                p, _t = pend.pop(f)
                try: res[p] = f.result()
                except OSError: res[p] = ([], []); order.setdefault('unreadable', []).append(p)
                for d in res[p][0]: submit(d)
            for f in list(pend):
                if time.time() - pend[f][1] > stall: stalled.append(pend.pop(f)[0])
            folders = folders + len(done)
            if time.time() - last[0] > 30:
                last[0] = time.time(); print('walk %d folders listed, %d waiting, oldest wait %.0f s' % (folders, len(pend), max([time.time() - v[1] for v in pend.values()] or [0])), file=sys.stderr, flush=True)
        # depth-first emit in sorted order
        st = [root]
        while st:
            p = st.pop()
            if p not in res: continue
            for f in res[p][1]: out.append((ri, f))
            st.extend(reversed(res[p][0]))
        pool.shutdown(wait=False, cancel_futures=True)
    return out, folders, stalled
def cmd_walk(work, roots):
    os.makedirs(work, exist_ok=True)
    cand, folders, stalled = walk(roots)
    def magic(rp):
        try:
            with open(rp[1], 'rb') as f: return f.read(4) == MAGIC
        except OSError: return None
    with ThreadPoolExecutor(6) as ex: ms = list(ex.map(magic, cand))
    notes = Counter(); rows = []
    for (ri, p), m in zip(cand, ms):
        ext = 'mdi' if p.lower().endswith('.mdi') else 'tif'
        if m is None: notes['unreadable_' + ext] += 1
        elif m: rows.append((ri, p)); notes['mdi_named_' + ext] += 1
        else: notes['not_mdi_' + ext] += 1
    with open(os.path.join(work, 'files.tsv'), 'w') as f:
        for i, (ri, p) in enumerate(rows): f.write('%d\t%d\t%s\n' % (i, ri, p))
    json.dump({'folders': folders, 'stalled': len(stalled), 'notes': notes, 'mdi_files': len(rows)}, open(os.path.join(work, 'walk.json'), 'w'))
    print('folders listed', folders, 'stalled', len(stalled), 'MDI files', len(rows), dict(notes))
    sys.stdout.flush(); sys.stderr.flush(); os._exit(0)
# ---------------------------------------------------------------- one file
def ifds(d, R):
    """Hostile walk of the IFD chain: yields (index, tags {tag: (type, count, values or None)}) ; reasons for stopping into R."""
    off = struct.unpack_from('<I', d, 4)[0]; seen = set(); n = 0
    while off:
        if off in seen: R['chain']['cycle'] += 1; break
        if n >= 10000: R['chain']['over 10000 pages'] += 1; break
        if off + 2 > len(d): R['chain']['IFD past end'] += 1; break
        seen.add(off); cnt = struct.unpack_from('<H', d, off)[0]
        if cnt > 500 or off + 2 + 12 * cnt + 4 > len(d): R['chain']['IFD cut short or over 500 tags'] += 1; break
        tags = {}
        for i in range(cnt):
            t, ty, c, v = struct.unpack_from('<HHII', d, off + 2 + 12 * i)
            sz = TYPES.get(ty, 0) * c; vals = None
            if not sz: R['chain']['unknown tag type %d' % ty] += 1
            elif ty in (3, 4):
                p = off + 2 + 12 * i + 8 if sz <= 4 else v
                if p + sz <= len(d) and c <= 1 << 20: vals = list(struct.unpack_from('<%d%s' % (c, 'H' if ty == 3 else 'I'), d, p))
                else: R['chain']['tag value outside file'] += 1
            tags[t] = (ty, c, vals)
        yield n, tags
        n += 1; off = struct.unpack_from('<I', d, off + 2 + 12 * cnt)[0]
def tv(tags, t):
    x = tags.get(t)
    return x[2] if x and x[2] is not None else None
def hdr_dist(R, key, d, n, skip):
    for i in range(n):
        if i not in skip and i < len(d): R['bytes_' + key]['%02d=%02x' % (i, d[i])] += 1
KNOWN34720 = {8: {0x14}, 24: {1}, 48: {0xd567, 0x4cd36, 0x8ed91}, 68: {11811, 15748, 2835, 315, 0}, 76: {8}}
def check34720(d, R):
    """Header fields: every value seen; -> list of unknown things (empty when all are the documented values)"""
    unk = []
    if len(d) < 86: return ['short']
    hdr_dist(R, '34720', d, 86, set(range(20, 24)) | set(range(40, 44)) | set(range(48, 56)) | set(range(60, 76)))
    u = lambda o: struct.unpack_from('<I', d, o)[0]; h = lambda o: struct.unpack_from('<H', d, o)[0]
    for o, nm in ((8, 'u32@8'), (24, 'u32@24'), (48, 'u32@48'), (52, 'u32@52'), (68, 'u32@68'), (72, 'u32@72'), (76, 'u32@76')):
        R['field_34720'][nm + '=' + hex(u(o))] += 1
    for o in (80, 82, 84, 44, 46): R['field_34720']['u16@%d=%d' % (o, h(o))] += 1
    if u(48) != u(52): unk.append('48 != 52')
    if u(68) != u(72): unk.append('68 != 72')
    for o, ok in KNOWN34720.items():
        if o == 68: continue      # resolution: any value (recorded in field_34720)
        if u(o) not in ok: unk.append('u32@%d=%#x' % (o, u(o)))
    if h(44) != 2 or h(46) != 1: unk.append('u16@44/46')
    if h(80) != h(82) or h(80) not in (1, 3): unk.append('components %d/%d' % (h(80), h(82)))
    R['components'][h(80)] += 1
    for lo in (20, 40):
        R['hdr_len_matches']['u32@%d == strip length - 86: %s' % (lo, u(lo) == len(d) - 86)] += 1
        if u(lo) != len(d) - 86: unk.append('len@%d' % lo)
    W, H, TW = u(64), u(60), h(84)
    R['tile_width_rule']['TW == min(256, W rounded up to 64): %s' % (TW == min(256, -(-W // 64) * 64))] += 1
    R['tile_width']['%d' % TW] += 1
    if TW != min(256, -(-W // 64) * 64): unk.append('tile width %d for W %d' % (TW, W))
    for o in list(range(12, 20)) + list(range(28, 40)) + [56, 57, 58, 59]: pass
    return unk
def check34718(d, R):
    unk = []
    if len(d) < 40: return ['short']
    hdr_dist(R, '34718', d, 40, set(range(32, 40)))
    if d[24:26] != b'\x96\x00': unk.append('bytes 24-25')
    if d[26:30] not in (b'BLCR', b'BLCT'): unk.append('token')
    return unk
def blct(d, R, run):
    """BLCT sections (blct.py's walk): names, lengths, PTRS zlib, RESI and PAGE as BLC images."""
    s = d[24:]; u = lambda b, q: struct.unpack_from('<I', b, q)[0]; bad = []
    if len(s) < 52: return ['short']
    n = u(s, 44); R['blct']['sections %d' % n] += 1
    if n != 5 or 48 + 4 * n > len(s): return ['sections != 5']
    o = [u(s, 48 + 4 * i) for i in range(n)] + [len(s)]
    if any(a > b or b > len(s) for a, b in zip(o, o[1:])): return ['section offsets']
    S = {s[o[i]:o[i] + 4].decode('latin1'): s[o[i]:o[i + 1]] for i in range(n)}
    R['blct']['names ' + ' '.join(S)] += 1
    for k, v in S.items():
        if len(v) < 8 or u(v, 4) + 8 + 4 * (k == 'BITV') != len(v): R['blct']['bad length ' + k] += 1; bad.append('length ' + k)
    if 'BITV' in S and len(S['BITV']) >= 12:
        N = u(S['BITV'], 8); R['blct']['BITV bytes == 12 + ceil(N/8): %s' % (len(S['BITV']) == 12 + (N + 7) // 8)] += 1
    if 'PTRS' in S and len(S['PTRS']) >= 13:
        v = S['PTRS']; q = 13 + (4 if v[12] else 0)
        try:
            while q + 8 <= len(v):
                c = u(v, q + 4); zlib.decompress(v[q + 8:q + 8 + c]); q += 8 + c
            R['blct']['PTRS zlib blocks end on section end: %s' % (q == len(v))] += 1
            if q != len(v): bad.append('PTRS end')
        except Exception: R['blct']['PTRS zlib error'] += 1; bad.append('PTRS zlib')
    for k in ('RESI', 'PAGE'):
        v = S.get(k)
        if v is None: bad.append('missing ' + k); continue
        q = v.find(b'\x96\x00BLC', 0, 24)
        if q < 0: R['blct']['no BLC header in ' + k] += 1; bad.append('header ' + k); continue
        R['blct']['%s image header at section byte %d, token %s' % (k, q, v[q + 2:q + 6].decode('latin1'))] += 1
        rc, out = run(['blc', str(q)], v)
        for line in out.splitlines():
            p = line.split(' ', 2)
            if p[0] in ('sum', 'max'): R['c:' + k.lower()][p[1]] += int(p[2])
            elif p[0] == 'fail': bad.append(k + ' ' + line[5:])
        if rc: bad.append(k + ' end')
    return bad
def run_c(args, data):
    try: r = subprocess.run([CENSUS] + args, input=data, capture_output=True, timeout=600)
    except subprocess.TimeoutExpired: return -9, 'fail timeout'
    return r.returncode, r.stdout.decode('latin1')
def merge_c(R, out, cat):
    fails = []
    for line in out.splitlines():
        p = line.split(' ', 2)
        if p[0] == 'sum': R[cat][p[1]] += int(p[2])
        elif p[0] == 'max': R['max_' + cat][p[1]] = max(R['max_' + cat].get(p[1], -1), int(p[2]))
        elif p[0] == 'fail': fails.append(line[5:])
    return fails
def new_R():
    class D(dict):
        def __missing__(s, k): s[k] = Counter(); return s[k]
    return D()
def scan_file(idx, path):
    R = new_R(); F = []; t0 = time.time()
    with open(path, 'rb') as f: d = f.read()
    R['files']['read'] += 1; R['bytes']['file bytes'] += len(d)
    if d[:4] != MAGIC or len(d) < 8: R['files']['no magic'] += 1; return dict(R), F
    for pn, tags in ifds(d, R):
        comp = (tv(tags, 259) or [None])[0]; code = str(comp); R['pages']['all'] += 1; R['pages_by_code'][code] += 1
        for t in sorted(tags): R['tagset_' + code][t] += 0
        R['tagsets'][code + ': ' + ','.join(str(t) for t in sorted(tags))] += 1
        for t, name in TAGNAMES.items():
            if t in tags:
                v = tv(tags, t); R['tag_' + code][name + '=' + ('n=%d' % tags[t][1] if v is None or len(v) > 4 else ','.join(map(str, v)))] += 1
        so, sc = tv(tags, 273) or [], tv(tags, 279) or []; H = (tv(tags, 257) or [None])[0]; W = (tv(tags, 256) or [None])[0]
        rps = (tv(tags, 278) or [None])[0]
        rel = 'absent' if rps is None else '=H' if rps == H else '>H' if H is not None and rps > H else '<H'
        spp = (tv(tags, 277) or [None])[0]; bps = tuple(tv(tags, 258) or [])
        ns = len(so); R['strips_per_page'][code + ': %d' % ns] += 1
        if len(so) != len(sc): R['unusual']['%s: strip offsets/counts differ in number' % code] += 1
        if ns and any(o + l > len(d) for o, l in zip(so, sc)): R['unusual']['%s: a strip lies outside the file' % code] += 1
        for t in (322, 323, 324, 325):
            if t in tags: R['unusual']['%s: tile tag %d present' % (code, t)] += 1
        R['profile_' + code]['spp %s bps %s photo %s fill %s planar %s rps %s strips %d t6 %s' % (
            spp, bps, (tv(tags, 262) or ['-'])[0], (tv(tags, 266) or ['-'])[0], (tv(tags, 284) or ['-'])[0], rel, ns, (tv(tags, 293) or ['-'])[0])] += 1
        if comp not in (34718, 34720): continue
        if ns != 1: R['unusual']['%s: %d strips' % (code, ns)] += 1
        for si, (o, l) in enumerate(zip(so, sc)):
            if o + l > len(d): continue
            s = d[o:o + l]; sha = hashlib.sha256(s).hexdigest()[:8]; why = []
            R['raster_strips'][code] += 1; R['raster_bytes'][code] += l
            if comp == 34720:
                unk = check34720(s, R); hw = struct.unpack_from('<II', s, 60) if len(s) >= 68 else (None, None)
                if (hw[1], hw[0]) != (W, H): unk.append('size differs from tags 256/257'); R['unusual']['34720: header size differs from tags'] += 1
                rc, out = run_c(['34720'], s); fl = merge_c(R, out, 'c34720')
            else:
                unk = check34718(s, R); hw = struct.unpack_from('<II', s, 32) if len(s) >= 40 else (None, None)
                if (hw[1], hw[0]) != (W, H): unk.append('size differs from tags 256/257'); R['unusual']['34718: header size differs from tags'] += 1
                rc, out = run_c(['34718'], s); fl = merge_c(R, out, 'c34718')
                if rc == 0 and s[26:30] == b'BLCT': fl += ['BLCT ' + x for x in blct(s, R, run_c)]
            if rc not in (0, 1): fl.append('C program exit %d' % rc)
            if unk: R['unknown_header'][code + ': ' + '; '.join(unk)[:200]] += 1
            if fl or unk:
                R['pages']['failing'] += 1
                F.append(dict(file=idx, page=pn, strip=si, code=code, sha=sha, unknown=unk, fails=fl[:6], nfails=len(fl)))
            else: R['pages']['raster_ok'] += 1
    R['time']['seconds x100'] += int((time.time() - t0) * 100)
    return dict(R), F
# ---------------------------------------------------------------- scan, merge, report
def load_files(work):
    return [(int(a), int(b), p) for a, b, p in (l.rstrip('\n').split('\t', 2) for l in open(os.path.join(work, 'files.tsv')))]
def cmd_scan(work, J, fresh, only):
    files = load_files(work); os.makedirs(os.path.join(work, 'res'), exist_ok=True)
    if only: a, b = only; files = [f for f in files if a <= f[0] <= b]
    todo = [f for f in files if fresh or not os.path.exists(os.path.join(work, 'res', '%d.json' % f[0]))]
    print('files %d, to scan %d' % (len(files), len(todo)), flush=True); done = [0]; lock = threading.Lock(); t0 = time.time()
    def job(f):
        i, ri, p = f
        try: r, F = scan_file(i, p)
        except Exception as e:
            r, F = {}, [dict(file=i, page=-1, strip=-1, code='?', sha='', unknown=[], fails=['exception %s' % type(e).__name__], nfails=1)]
        json.dump(dict(r=r, F=F, root=ri), open(os.path.join(work, 'res', '%d.json.tmp' % i), 'w'))
        os.replace(os.path.join(work, 'res', '%d.json.tmp' % i), os.path.join(work, 'res', '%d.json' % i))
        with lock:
            done[0] += 1; print('%d/%d files, %.0f s' % (done[0], len(todo), time.time() - t0), flush=True)
    with ThreadPoolExecutor(J) as ex: list(ex.map(job, todo))
    print('scan finished', flush=True)
def merged(work, roots=None):
    A = new_R(); F = []; nf = 0
    for fn in sorted(os.listdir(os.path.join(work, 'res'))):
        if not fn.endswith('.json'): continue
        x = json.load(open(os.path.join(work, 'res', fn)))
        if roots is not None and x['root'] not in roots: continue
        nf += 1
        for cat, c in x['r'].items():
            if cat.startswith('max_'):
                for k, v in c.items(): A[cat][k] = max(A[cat].get(k, -1), v)
            else:
                for k, v in c.items(): A[cat][k] += v
        F += x['F']
    return A, F, nf
def show(A, cat, title=None, limit=40, skipzero=True):
    c = A.get(cat)
    if not c: return
    print('\n-- %s' % (title or cat))
    items = sorted(c.items(), key=lambda kv: (-kv[1], kv[0]))
    for k, v in items[:limit]:
        if v or not skipzero: print('  %-90s %d' % (k, v))
    if len(items) > limit: print('  ... %d more distinct' % (len(items) - limit))
def byte_table(A, cat, title):
    c = A.get(cat)
    if not c: return
    pos = {}
    for k, v in c.items(): p, val = k.split('='); pos.setdefault(int(p), {})[val] = v
    print('\n-- %s (byte position: value x count; positions with more than 8 values: count of values)' % title)
    for p in sorted(pos):
        vs = pos[p]
        print('  %2d  %s' % (p, ' '.join('%s x%d' % (k, v) for k, v in sorted(vs.items(), key=lambda kv: -kv[1])) if len(vs) <= 8 else '%d distinct values' % len(vs)))
def cmd_report(work, roots):
    A, F, nf = merged(work, roots)
    print('MDI files scanned: %d' % nf)
    for cat in ('files', 'bytes', 'chain', 'pages', 'pages_by_code', 'raster_strips', 'raster_bytes', 'strips_per_page', 'unusual'): show(A, cat)
    for cat in sorted(A):
        if cat.startswith('profile_') or cat.startswith('tag_'): show(A, cat, limit=30)
    show(A, 'tagsets', 'tag sets per compression (tag numbers)', 40)
    for cat in sorted(A):
        if cat in ('c34720', 'c34718', 'c:resi', 'c:page') or cat.startswith('max_c'): show(A, cat, limit=200, skipzero=False)
    show(A, 'field_34720', 'header fields 34720, whole values', 60); show(A, 'components'); show(A, 'tile_width'); show(A, 'tile_width_rule'); show(A, 'hdr_len_matches')
    byte_table(A, 'bytes_34720', 'header bytes 0-85 of 34720 strips (varying length/size/quantiser fields left out)')
    byte_table(A, 'bytes_34718', 'header bytes 0-39 of 34718 strips (dimensions left out)')
    show(A, 'blct', 'BLCT sections'); show(A, 'unknown_header', 'unknown header values')
    print('\n-- failing or unknown pages: %d' % len(F))
    for x in sorted(F, key=lambda x: (x['file'], x['page'], x['strip'])):
        print('  file #%d page %d strip %d code %s sha %s%s' % (x['file'], x['page'], x['strip'], x['code'], x['sha'], ' unknown: ' + '; '.join(x['unknown']) if x['unknown'] else ''))
        for l in x['fails']: print('      ' + l)
        if x['nfails'] > len(x['fails']): print('      (%d more)' % (x['nfails'] - len(x['fails'])))
def cmd_collect(work, dest):
    A, F, nf = merged(work); os.makedirs(dest, exist_ok=True); files = {i: p for i, _, p in load_files(work)}; n = 0
    for i in sorted({x['file'] for x in F}):
        out = os.path.join(dest, 'sample-census-%d.mdi' % i)
        if os.path.exists(out): continue
        with open(files[i], 'rb') as a, open(out, 'xb') as b: b.write(a.read())
        n += 1
    print('copied', n, 'files of', len({x['file'] for x in F}), 'with a failing page')
if __name__ == '__main__':
    a = sys.argv[1:]
    if len(a) >= 2 and a[0] == 'walk': cmd_walk(a[1], a[2:])
    elif len(a) >= 2 and a[0] == 'scan':
        J = int(a[a.index('-j') + 1]) if '-j' in a else 6
        only = tuple(int(x) for x in a[a.index('--only') + 1].split('-')) if '--only' in a else None
        cmd_scan(a[1], J, '--fresh' in a, only)
    elif len(a) >= 2 and a[0] == 'report': cmd_report(a[1], {int(x) for x in a[a.index('--roots') + 1].split(',')} if '--roots' in a else None)
    elif len(a) == 3 and a[0] == 'collect': cmd_collect(a[1], a[2])
    else: print(__doc__)
