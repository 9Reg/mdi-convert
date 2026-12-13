# Copy the files of a list (mklist.py's all.list) one at a time to <dest>/<index>.mdi (index = line, 0-based, 3 digits),
# so every census reads local copies and the share is read once. 9Reg's go, 2026-11-24. Usage:
#   python3 -I -B copyshare.py <all.list> <vector.list> <dest> <lists-out>
# One reader, no folder listing, originals opened read only. Resumable: a finished copy is skipped. A read over 60 s stops
# the run (exit 4); rerun to resume. A file that cannot be read is counted by errno and left out (exit 3). When all are
# there, writes <lists-out>/local-all.list, local-vector.list and local-raster.list (local paths). Prints counts only.
import sys, os, threading, time
from collections import Counter
LIMIT = 60
now = [None, 0]

def dog():
    while True:
        time.sleep(1)
        t = now[0]
        if t is not None and time.time() - t > LIMIT:
            print('STOP: a read of file index %d took over %d s' % (now[1], LIMIT), flush=True)
            os._exit(4)

def timed(i, f):
    now[1] = i; now[0] = time.time()
    try: return f()
    finally: now[0] = None

def copy(i, src, dst):
    part = dst + '.part'
    f = timed(i, lambda: open(src, 'rb'))
    try:
        size = timed(i, lambda: os.fstat(f.fileno()).st_size); n = 0
        with open(part, 'wb') as o:
            while True:
                b = timed(i, lambda: f.read(1 << 20))
                if not b: break
                o.write(b); n += len(b)
    finally: f.close()
    if n != size: raise OSError(0, 'short')
    os.rename(part, dst)
    return n

def main():
    allp, vecp, dest, lists = sys.argv[1:5]
    rows = lambda p: [l.rstrip('\n') for l in open(p, encoding='utf-8') if l.strip()]
    src, vec = rows(allp), set(rows(vecp))
    os.makedirs(dest, exist_ok=True)
    threading.Thread(target=dog, daemon=True).start()
    bad = Counter(); done = new = total = 0
    for i, p in enumerate(src):
        d = os.path.join(dest, '%03d.mdi' % i)
        if not os.path.exists(d):
            try: copy(i, p, d); new += 1
            except OSError as e: bad['errno %s' % e.errno] += 1; continue
        done += 1; total += os.path.getsize(d)
        if done % 25 == 0: print('done', done, 'of', len(src), 'MB', total >> 20, flush=True)
    print('copied now', new, 'present', done, 'of', len(src), 'bytes', total, 'bad', dict(bad), flush=True)
    if done != len(src): sys.exit(3)
    os.makedirs(lists, exist_ok=True)
    out = {'local-all.list': lambda p: True, 'local-vector.list': lambda p: p in vec, 'local-raster.list': lambda p: p not in vec}
    for name, keep in out.items():
        with open(os.path.join(lists, name), 'w') as f:
            f.write(''.join(os.path.join(dest, '%03d.mdi\n' % i) for i, p in enumerate(src) if keep(p)))
        print(name, sum(map(keep, src)))

main()
