# Phase 3: copy files that show an odd structure into test-media/ as sample-vector-N.mdi, and print their
# walk counter and first 8 hex digits of SHA-256. Usage: python3 -I samples.py <list-file> <dest-dir> <start-N> <idx> [<idx> ...]
# idx = the file's position in the list (the "walk counter"). Reads the originals only; never overwrites.
import sys, os, shutil, hashlib
lst, dest, n0 = sys.argv[1], sys.argv[2], int(sys.argv[3])
paths = [l.rstrip('\n') for l in open(lst) if l.strip()]
for j, i in enumerate(map(int, sys.argv[4:])):
    h = hashlib.sha256(); p = paths[i]
    with open(p, 'rb') as f:
        for blk in iter(lambda: f.read(1 << 20), b''): h.update(blk)
    out = os.path.join(dest, 'sample-vector-%d.mdi' % (n0 + j))
    if os.path.exists(out): print('exists, skipped', n0 + j); continue
    shutil.copyfile(p, out)
    print('sample-vector-%d: walk counter %d, sha256 %s, %d bytes' % (n0 + j, i, h.hexdigest()[:8], os.path.getsize(p)))
