# Build the two path lists of the share run from the NAS lists. Usage:
#   python3 -I -B mklist.py <out-dir> [--root /Volumes/SHARE] [--nas LIST] [--raster TSV]
# Reads the NAS list (one path a line; the part after the first "/SHARE/" is kept, NFC-normalised, deduplicated)
# and the raster list (tab separated; the last column is the path). Writes in <out-dir>:
#   all.list      <root>/<rest>, one a line, sorted: every MDI file of the share (expected 448)
#   vector.list   the ones not in the raster list (expected 136)
# Prints counts only; exits 2 unless they are 448 / 312 (raster, on the share) / 136. No path is printed.
import sys, os, argparse, unicodedata
MARK = '/SHARE/'
HERE = os.path.dirname(os.path.abspath(__file__))
TM = os.path.expanduser('~/Dev/mdi-convert/test-media')   # gitignored: lives in the main checkout, not in worktrees

def rest(p):
    i = p.find(MARK)
    return unicodedata.normalize('NFC', p[i + len(MARK):]) if i >= 0 else None

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('out'); ap.add_argument('--root', default='/Volumes/SHARE')
    ap.add_argument('--nas', default=os.path.join(TM, 'nas-mdi-list.txt'))
    ap.add_argument('--raster', default=os.path.join(TM, 'raster-mdi-list.tsv'))
    a = ap.parse_args()
    nas = [l.rstrip('\n') for l in open(a.nas, encoding='utf-8') if l.strip()]
    allr = sorted({r for r in map(rest, nas) if r})
    ras = {r for r in (rest(l.rstrip('\n').split('\t')[-1]) for l in open(a.raster, encoding='utf-8') if l.strip()) if r}
    vec = [r for r in allr if r not in ras]
    inter = len(ras & set(allr))
    print('nas lines', len(nas), 'unique files', len(allr), 'raster', len(ras), 'raster found among files', inter, 'vector', len(vec))
    if (len(allr), len(ras), inter, len(vec)) != (448, 312, 312, 136):
        print('FAIL: expected 448 files, 312 raster (all among them), 136 vector', file=sys.stderr); sys.exit(2)
    os.makedirs(a.out, exist_ok=True)
    root = a.root.rstrip('/')
    for name, rows in (('all.list', allr), ('vector.list', vec)):
        with open(os.path.join(a.out, name), 'w', encoding='utf-8') as f:
            f.write(''.join('%s/%s\n' % (root, r) for r in rows))
    print('written all.list', len(allr), 'vector.list', len(vec))

try:
    main()
except OSError as e:   # no path in the message
    print('FAIL: cannot read or write a file (errno %s)' % e.errno, file=sys.stderr); sys.exit(3)
