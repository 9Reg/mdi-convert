"""Scan a mounted share (read-only) for 34720 pages whose flat areas tell the two DC formulas apart (NOTES step 12):
(A) floor(128 + d x header x 7/9 / 65536 + 0.5)   (B) floor(128 + d x header / 65536 / 1.28).
A flat area is a macroblock whose 3x3 neighbourhood lies in DC-only tiles (Y count <= 16, chroma counts 0) with one DC d.
usage: darkscan.py <root> <workdir>     walk and scan; resumable; run again to retry what stalled
       darkscan.py --dir <folder>       (child) list one folder     darkscan.py --one <file> (child) scan one file
       darkscan.py --report <workdir>   totals: counts and file indices only, no names
Every listing and file read is a child process with a timeout, because SMB can hang. <workdir> holds real names
(dirs.tsv, files.tsv): keep it in a scratchpad, never in the repo. Files are only opened for reading."""
import json, os, struct, subprocess, sys
from collections import Counter
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
TDIR, TFILE = 90, 300
MAXFILE = 1 << 29
SKIP = {'#recycle', '@eadir', '#snapshot', '.trashes', '.spotlight-v100', '.fseventsd', '.ts'}
def level(h, d):
    x = d * h / 65536
    c = lambda v: max(0, min(255, int(v // 1)))
    return c(128 + x * 7 / 9 + 0.5), c(128 + x / 1.28)
def list_dir(p):
    D, F = [], []
    with os.scandir(p) as it:
        for e in it:
            if e.name.startswith('._') or e.name.lower() in SKIP: continue
            if e.is_dir(follow_symlinks=False): D.append(e.path)
            elif e.name.lower().endswith('.mdi') and e.is_file(follow_symlinks=False): F.append(e.path)
    return {'d': sorted(D), 'f': sorted(F)}
def scan_page(d):
    """-> (header value, {d: number of flat macroblocks}) or an error string."""
    import coder
    from tiles import bands, tiles
    if len(d) < 90 or d[:8] != b'PTC+MSHM': return 'magic'
    h = struct.unpack_from('<I', d, 48)[0]; H, W = struct.unpack_from('<II', d, 60); tw = struct.unpack_from('<H', d, 84)[0]
    if not (0 < H <= 1 << 16 and 0 < W <= 1 << 16 and 16 <= tw <= 4096 and tw % 16 == 0): return 'geometry'
    n = tw // 16; nt = -(-W // tw); cache = {}; rows = []
    for b in bands(d):
        row = [None] * (nt * n)
        for t, s in enumerate(tiles(b)[:nt]):
            if isinstance(s, tuple): break
            if s not in cache: cache[s] = tile_dc(s, n, coder)
            v = cache[s]
            if v: row[t * n:(t + 1) * n] = v
        rows.append(row)
    out = Counter()
    for r in range(1, len(rows) - 1):
        for m in range(1, nt * n - 1):
            v = rows[r][m]
            if v is not None and all(rows[y][x] == v for y in (r - 1, r, r + 1) for x in (m - 1, m, m + 1)): out[v] += 1
    return h, out
def tile_dc(s, n, coder):
    """The tile's macroblock DCs if it is DC-only and grey, else None. s = u16 length, then 3 x (u16 length, u16 count, bits)."""
    i = 2; parts = []
    for _ in range(3):
        if i + 4 > len(s): return None
        l, c = struct.unpack_from('<HH', s, i)
        if l < 4 or i + l > len(s): return None
        parts.append((c, s[i + 4:i + l])); i += l
    if parts[1][0] or parts[2][0] or parts[0][0] > min(16, n): return None
    c, data = parts[0]
    if c == 0: return [0] * n
    try: v, _ = coder.decode(data, c)
    except ValueError: return None
    o = []; a = 0
    for x in v: a += x; o.append(a)
    return o + [0] * (n - c)      # count = last nonzero DC + 1 (coder track 4)
def scan_file(p):
    from mdiwalk import pages
    if os.path.getsize(p) > MAXFILE: return {'err': 'too big'}
    out = []; codes = Counter()
    try:
        for pg in pages(p):
            z = (pg['tags'].get(259) or [0])[0]; codes[z] += 1
            if z != 34720 or not pg['strips']: continue
            o, l = pg['strips'][0]; r = scan_page(pg['data'][o:o + l])
            out.append([pg['index'], r] if isinstance(r, str) else [pg['index'], r[0], sorted(r[1].items())])
    except ValueError as e: return {'err': str(e)}
    return {'codes': sorted(codes.items()), 'pg': out}
def child(mode, p, t):
    try: r = subprocess.run([sys.executable, __file__, mode, p], capture_output=True, text=True, timeout=t)
    except subprocess.TimeoutExpired: return None
    if r.returncode: return {'err': r.stderr.strip().split('\n')[-1][:200]}
    return json.loads(r.stdout)
def load(w, name):
    f = os.path.join(w, name)
    return [json.loads(x) for x in open(f)] if os.path.exists(f) else []
def walk(root, w):
    os.makedirs(w, exist_ok=True)
    D = {r['p']: r for r in load(w, 'dirs.tsv')}; F = {r['p']: r for r in load(w, 'files.tsv')}
    fd = open(os.path.join(w, 'dirs.tsv'), 'a', buffering=1); ff = open(os.path.join(w, 'files.tsv'), 'a', buffering=1)
    todo = [root]; stall = nd = 0
    while todo:
        p = todo.pop(); r = D.get(p)
        if r is None:
            x = child('--dir', p, TDIR)
            if x is None or 'err' in x:
                stall += 1; print('listing failed', stall, 'timeout' if x is None else x['err'].split(':')[0], flush=True); continue
            r = dict(p=p, **x); fd.write(json.dumps(r) + '\n')
        nd += 1
        if nd % 500 == 0: print('folders', nd, 'files', len(F), flush=True)
        todo.extend(reversed(r['d']))
        for f in r['f']:
            if f in F: continue
            x = child('--one', f, TFILE)
            if x is None: stall += 1; print('file timeout', flush=True); continue
            F[f] = dict(p=f, i=len(F), **x); ff.write(json.dumps(F[f]) + '\n')
    print('done: folders', nd, 'files', len(F), 'stalled or failed', stall, flush=True)
def report(w):
    F = load(w, 'files.tsv'); heads = Counter(); tot = {}; cand = []; codes = Counter(); errs = Counter()
    for f in F:
        if 'err' in f: errs[f['err'].split(':')[0]] += 1; continue
        for z, c in f['codes']: codes[z] += c
        for pg in f['pg']:
            if len(pg) == 2: errs[pg[1]] += 1; continue
            i, h, fl = pg; heads[h] += 1; c = tot.setdefault(h, Counter()); s = 0; ds = []
            for d, k in fl:
                c[d] += k; a, b = level(h, d)
                if a != b: s += k; ds.append('%d:%d' % (d, k))
            if s: cand.append((h, s, f['i'], i, ds))
    print('files', len(F), 'codes', dict(codes), 'errors', dict(errs))
    for h, c in heads.most_common():
        print('header 0x%x pages %d flat d: %s' % (h, c, ' '.join('%d:%d%s' % (d, k, '*' if level(h, d)[0] != level(h, d)[1] else '') for d, k in sorted(tot[h].items()))))
    for h, s, f, i, ds in sorted(cand, key=lambda x: (x[0], -x[1]))[:60]: print('0x%x F%d p%d discriminating MBs %d | %s' % (h, f, i, s, ' '.join(ds[:20])))
if __name__ == '__main__':
    a = sys.argv
    if a[1] == '--dir': print(json.dumps(list_dir(a[2])))
    elif a[1] == '--one': print(json.dumps(scan_file(a[2])))
    elif a[1] == '--report': report(a[2])
    else: walk(a[1], a[2])
