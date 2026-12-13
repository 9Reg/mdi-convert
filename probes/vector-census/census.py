# Phase 2: the census (python3 -I -B). Two commands:
#   census.py scan  <work> <list-file> [--workers 1] [--only A-B] [--fresh]
#       reads each MDI of the list (read only), one result file per file in <work>/res/<index>.json, written when the
#       file is done: a rerun skips what is done (resumable). One worker by default (the share is slow). A watchdog
#       stops the whole run, exit 4, when one read takes over 60 s (a hung mount); rerun to resume. A file that fails
#       is recorded with the error type only, and the run goes on. Index = line order of the list, 0-based.
#   census.py merge <work> <out.json>
#       {key: [occurrences, pages, files, [up to 3 file indexes]]} and "files": [index, size, pages] per file.
# Never prints or stores a file name, folder name, page text, font name or property value.
import sys, os, json, struct, zlib, threading, time, argparse
from multiprocessing.pool import ThreadPool
from collections import Counter
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import container, emf

SPEC50 = {1,9,10,11,12,13,14,17,18,19,20,21,22,24,25,27,28,30,33,34,36,37,39,40,43,48,54,58,59,60,61,62,64,67,75,76,81,82,84,85,86,87,88,89,91,95,98,100,119,123}
EXPECT = (2, 123, None, 3, 0, 0xFFFFFFFF, 0)
CAP_STRIP = 64 << 20
CAP_EMF = 256 << 20

def page34719(R, page, K, why):
    st = page['strips']
    if len(st) != 1: K['strip34719|strips per page=%d' % len(st)] += 1; why.add('bad-container (strips != 1)'); return
    off, n = st[0]
    if n > CAP_STRIP or n < 29:
        K['strip34719|strip size outside 29..64MiB'] += 1; why.add('strip-header (too short)' if n < 29 else 'too-large (strip)'); return
    b = R.at(off, n)
    if b is None: why.add('bad-container (strip outside file)'); return
    hdr = struct.unpack_from('<7I', b)
    for i, v in enumerate(hdr):
        if i == 2: continue
        K['strip34719|field%d=%s' % (i + 1, hex(v) if v > 4096 else v)] += 1
    ok = all(hdr[i] == EXPECT[i] for i in range(7) if i != 2)
    if not ok: why.add('strip-header (a field differs from spec 2)')
    K['strip34719|tuple (fields 1,2,4,5,6,7) %s the spec' % ('==' if ok else '!=')] += 1
    K['strip34719|zlib header bytes %s' % b[28:30].hex()] += 1
    d = zlib.decompressobj()
    try: x = d.decompress(b[28:], CAP_EMF)
    except zlib.error as e: K['strip34719|zlib error'] += 1; why.add('zlib (error)'); return
    if not d.eof: K['strip34719|zlib stream incomplete/over cap'] += 1; why.add('zlib (cut short)'); return
    K['strip34719|zlib complete'] += 1
    if d.unused_data:
        K['strip34719|bytes after the zlib stream in the strip (%s)' % ('zeros only' if not any(d.unused_data) else 'non-zero data')] += 1
        K['strip34719|trailing bytes count class %s' % (len(d.unused_data) if len(d.unused_data) <= 4 else '>4')] += 1
    K['strip34719|field3 %s inflated length' % ('==' if hdr[2] == len(x) else '!=')] += 1
    if hdr[2] != len(x): why.add('zlib (length != field 3)')
    K['strip34719|inflated stream %s the bytes EMF+ anywhere' % ('contains' if b'EMF+' in x else 'does not contain')] += 1
    pk = Counter()
    S = emf.walk(x, pk, 2_000_000)
    if not S.get('walk_ok'): why.add('not-emf (walk failed)')
    for k, v in pk.items(): K['emf|' + k] += v
    page['emf'] = S
    page['inflated'] = len(x)
    if 'hist' in S:
        for t in S['hist']:
            if t not in SPEC50: K['unsup|record type %s not in the spec 50' % ('%d(%s)' % (t, emf.nm(t)))] += 1
        if any(t not in SPEC50 for t in S['hist']): why.add('unsupported record(s) (reported, not refused)')
        K['emf|records per page class %s' % ('<100' if S['records'] < 100 else ('<1000' if S['records'] < 1000 else ('<10000' if S['records'] < 10000 else '>=10000')))] += 1
        K['emf|inflated size class %s' % ('<10K' if len(x) < 10_000 else ('<100K' if len(x) < 100_000 else ('<1M' if len(x) < 1_000_000 else ('<10M' if len(x) < 10_000_000 else '>=10M'))))] += 1
    # frame vs TIFF page size
    if S.get('frame') and page.get('w') and page.get('dpi'):
        fw = (S['frame'][2] - S['frame'][0]) / 100.0 / 25.4 * page['dpi'][0]
        fh = (S['frame'][3] - S['frame'][1]) / 100.0 / 25.4 * page['dpi'][1]
        r1, r2 = fw / page['w'], fh / page['h']
        K['emf|frame in TIFF pixels / TIFF size: %s' % ('within 1%' if abs(r1 - 1) < .01 and abs(r2 - 1) < .01 else 'differs')] += 1

def work_file(idx, f, size):
    FK = Counter(); allp = Counter(); pages_cnt = Counter(); comps = set(); why_file = {}
    R = container.Reader(f, size)
    pages = []
    FK['container|file size class %s' % ('<64K' if size < 65536 else ('<1M' if size < (1 << 20) else ('<16M' if size < (16 << 20) else '>=16M')))] += 1
    n = container.scan(R, FK, FK, pages)
    refuse_pages = 0
    for page, P in pages:
        dpi = None
        for k in P:
            if k.startswith('size|dpi '):
                dpi = eval(k[9:]) if False else None
        try:
            import ast
            for k in P:
                if k.startswith('size|dpi '): page['dpi'] = ast.literal_eval(k[9:])
        except Exception: pass
        why = set()
        c = page['comp']
        comps.add(c)
        if c == 34719:
            page34719(R, page, P, why)
        else:
            why.add('compression (%s)' % c)
        for w in why: P['refuse|page: ' + w] += 1
        hard = [w for w in why if not w.startswith('unsupported')]
        if hard: P['refuse|page refused today (any cause)'] += 1; refuse_pages += 1
        if c == 34719 and not hard: P['refuse|34719 page converts today'] += 1
        if any(w.startswith('unsupported') for w in why): P['unsup|page has record types outside the spec 50'] += 1
        for k, v in P.items():
            allp[k] += v; pages_cnt[k] += 1
            if k.startswith('refuse|page:'): why_file[k] = 1
    if refuse_pages: FK['refuse|file refused today (a page is refused)'] += 1
    if any(k.startswith('refuse|page: compression') for k in why_file) and not any(k.startswith('refuse|page:') and 'compression' not in k and 'unsupported' not in k for k in why_file):
        FK['refuse|file refused today only for compression'] += 1
    codes = sorted(set(str(c) for c in comps))
    FK['files|page compressions in file: %s' % '+'.join(codes)] += 1
    out = {}
    for k, v in allp.items(): out[k] = [v, pages_cnt[k]]
    for k, v in FK.items(): out[k] = [out.get(k, [0, 0])[0] + v, 1]
    return {'idx': idx, 'size': size, 'pages': n, 'out': out}

WATCH = {}   # thread id -> (file index, start of the current read)
LIMIT = int(os.environ.get('CENSUS_LIMIT', 60))   # seconds; the variable is for testing the watchdog

def dog():
    while True:
        time.sleep(2)
        now = time.time()
        for i, t in list(WATCH.values()):
            if now - t > LIMIT:
                print('STOP: a read of file index %d took over %d s' % (i, LIMIT), file=sys.stderr, flush=True)
                os._exit(4)

class WatchedFile:
    """a file object whose seek/read/open are timed by the watchdog"""
    def __init__(self, path, idx):
        self.key = threading.get_ident(); self.idx = idx
        WATCH[self.key] = (idx, time.time())
        try: self.f = open(path, 'rb')
        finally: WATCH.pop(self.key, None)
    def seek(self, o):
        WATCH[self.key] = (self.idx, time.time())
        try: return self.f.seek(o)
        finally: WATCH.pop(self.key, None)
    def read(self, n):
        WATCH[self.key] = (self.idx, time.time())
        try: return self.f.read(n)
        finally: WATCH.pop(self.key, None)
    def close(self): self.f.close()

def scan_one(arg):
    idx, path, out = arg
    t0 = time.time()
    try:
        WATCH[threading.get_ident()] = (idx, time.time())
        try: size = os.path.getsize(path)
        finally: WATCH.pop(threading.get_ident(), None)
        f = WatchedFile(path, idx)
        try: r = work_file(idx, f, size)
        finally: f.close()
    except Exception as e:
        if os.environ.get('CENSUS_DEBUG'): raise
        r = {'idx': idx, 'size': None, 'pages': 0, 'out': {'error|' + type(e).__name__: [1, 1]}}
    json.dump(r, open(out + '.tmp', 'w')); os.replace(out + '.tmp', out)
    return idx, r

def cmd_scan(a):
    paths = [l.rstrip('\n') for l in open(a.list, encoding='utf-8') if l.strip()]
    res = os.path.join(a.work, 'res'); os.makedirs(res, exist_ok=True)
    lo, hi = (0, len(paths) - 1)
    if a.only: lo, hi = map(int, a.only.split('-'))
    todo = []
    for i in range(max(lo, 0), min(hi, len(paths) - 1) + 1):
        out = os.path.join(res, '%d.json' % i)
        if a.fresh or not os.path.exists(out): todo.append((i, paths[i], out))
    print('list %d files, to do %d' % (len(paths), len(todo)), file=sys.stderr, flush=True)
    threading.Thread(target=dog, daemon=True).start()
    done = errs = 0; t0 = time.time()
    it = map(scan_one, todo) if a.workers <= 1 else ThreadPool(a.workers).imap_unordered(scan_one, todo)
    for idx, r in it:
        done += 1; errs += any(k.startswith('error|') for k in r['out'])
        if done % 10 == 0 or done == len(todo):
            print('done %d of %d, errors %d, %d s' % (done, len(todo), errs, time.time() - t0), file=sys.stderr, flush=True)
    print('scan finished: %d files this run, %d errors' % (done, errs))

def cmd_merge(a):
    res = os.path.join(a.work, 'res'); agg = {}; files = []
    for fn in sorted(os.listdir(res), key=lambda x: (len(x), x)):
        if not fn.endswith('.json'): continue
        r = json.load(open(os.path.join(res, fn)))
        files.append((r['idx'], r['size'], r['pages']))
        for k, (occ, pg) in r['out'].items():
            x = agg.setdefault(k, [0, 0, 0, []])
            x[0] += occ; x[1] += pg; x[2] += 1
            if len(x[3]) < 3: x[3].append(r['idx'])
    json.dump({'n_files': len(files), 'agg': agg, 'files': sorted(files)}, open(a.out, 'w'))
    print('files', len(files), 'pages', sum(f[2] for f in files), 'keys', len(agg))

def main():
    ap = argparse.ArgumentParser(); sp = ap.add_subparsers(dest='cmd', required=True)
    s = sp.add_parser('scan'); s.add_argument('work'); s.add_argument('list')
    s.add_argument('--workers', type=int, default=1); s.add_argument('--only'); s.add_argument('--fresh', action='store_true')
    m = sp.add_parser('merge'); m.add_argument('work'); m.add_argument('out')
    a = ap.parse_args()
    {'scan': cmd_scan, 'merge': cmd_merge}[a.cmd](a)

if __name__ == '__main__':
    main()
