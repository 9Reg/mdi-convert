# Phase 1: list every MDI file under the given roots (magic 45 50 2A 00 in .mdi/.tif/.tiff). ONE folder listing at a time,
# one file open at a time (a parallel walk hung the SMB mount). Resumable: a checkpoint is written after every folder.
# Usage: python3 -I walk.py <state-prefix> <root> [<root> ...]
#   <state-prefix>.state   lines "S<TAB>folder" (discovered) and "D<TAB>folder" (finished), appended as it goes
#   <state-prefix>.found   one path per MDI found, appended as it goes
#   <state-prefix>.list    written at the end: the found paths, sorted; the walk counter of later steps is the line number
# Rerun with the same arguments to resume. A folder that fails is retried 3 times, then once more at the end.
# Paths go only to those files; stdout/stderr hold counts (folders done, pending, found, seconds).
import os, sys, time
pre, roots = sys.argv[1], sys.argv[2:]
EXT = ('.mdi', '.tif', '.tiff')
def skip(n): return n.startswith('.') or n.lower() in ('#recycle', '@eadir', '#snapshot')
disc, done, found = [], set(), []
if os.path.exists(pre + '.state'):
    for l in open(pre + '.state'):
        k, _, p = l.rstrip('\n').partition('\t')
        if k == 'S': disc.append(p)
        elif k == 'D': done.add(p)
if os.path.exists(pre + '.found'): found = [l.rstrip('\n') for l in open(pre + '.found') if l.strip()]
st = open(pre + '.state', 'a'); fo = open(pre + '.found', 'a')
if not disc:
    for r in roots: disc.append(r); st.write('S\t%s\n' % r)
    st.flush()
seen_found = set(found)
pending = sorted((p for p in set(disc) if p not in done), reverse=True)  # pop() takes the smallest first
t0 = time.time(); failed = []; ndone = 0
def listdir(d):
    for attempt in range(3):
        try:
            with os.scandir(d) as it: return [(e.name, e.path, e.is_dir(follow_symlinks=False)) for e in it]
        except OSError:
            time.sleep(5)
    return None
def process(d):
    global ndone
    r = listdir(d)
    if r is None: return False
    subs = []
    for n, p, isd in sorted(r):
        if isd:
            if not skip(n): subs.append(p)
        elif not n.startswith('._') and n.lower().endswith(EXT):
            try:
                with open(p, 'rb') as f: ok = f.read(4) == b'EP*\0'
            except OSError: ok = False; failed.append(p)
            if ok and p not in seen_found:
                seen_found.add(p); found.append(p); fo.write(p + '\n'); fo.flush()
    for p in sorted(subs, reverse=True):
        st.write('S\t%s\n' % p); pending.append(p)
    st.write('D\t%s\n' % d); st.flush(); done.add(d); ndone += 1
    if ndone % 20 == 0:
        print('folders done %d (+%d from earlier), pending %d, mdi found %d, %d s' % (ndone, len(done) - ndone, len(pending), len(found), time.time() - t0), file=sys.stderr, flush=True)
    return True
def drain():
    while pending:
        d = pending.pop()
        if d not in done and not process(d): failed.append(d)
drain()
retry = [d for d in failed if os.path.isdir(d)]
for d in retry:
    time.sleep(5); process(d)
    drain()  # the subfolders a retried folder added
print('folders done %d, mdi found %d, folders that failed twice %d, files unreadable %d, %d s' % (len(done), len(found), sum(1 for d in retry if d not in done), len([x for x in failed if x not in retry]), time.time() - t0), file=sys.stderr, flush=True)
with open(pre + '.list', 'w') as o: o.write('\n'.join(sorted(set(found))) + '\n')
print('mdi', len(set(found)))
