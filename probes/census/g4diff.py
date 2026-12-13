"""Code 4 sample pages against Microsoft's converter: prepare the pages for g4diff.c, run it, and the fault control. Counts only; python3 -I -B, stdlib.
  g4diff.py <work> <test-media>            -> page facts (marks tag, code words in use, coded again), then g4diff shape, thr, loo
  g4diff.py <work> <test-media> fault N    -> N faults a page: one V0 code misread as VR1, the decode going on
REFUSALS_BIN and G4DIFF_BIN name the two programs. The key is <test-media>/mdi2tif/<sample>.tif; its code 4 strips are decoded by refusals.c too.
The decoded pages are private: they stay in <work>, which the caller removes."""
import os, sys, random, subprocess
from collections import Counter
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import refusals as rf
G4D = os.environ.get('G4DIFF_BIN', os.path.join(rf.HERE, 'g4diff'))
work, media = sys.argv[1], sys.argv[2]
os.makedirs(work, exist_ok=True)


def run(args, data):
    q = subprocess.run([rf.BIN] + args, input=data, capture_output=True)
    return q.returncode, q.stdout.decode()


def sample_pages():
    for n in (1, 2):
        s = 'sample-mdi-4+34720-%d' % n
        d = open(os.path.join(media, s + '.mdi'), 'rb').read()
        t = open(os.path.join(media, 'mdi2tif', s + '.tif'), 'rb').read()
        kp = rf.tiff_pages(t)
        for i, p in enumerate(rf.parse(d, rf.Result())):
            tm = rf.tagmap(p['entries'])
            if rf.vals1(d, tm, 259)[0] != 4:
                continue
            so, sc = rf.vals1(d, tm, 273)[0], rf.vals1(d, tm, 279)[0]
            k = kp[i]
            assert k[259] == (4,) and k[262] == (0,)
            yield n, i, rf.vals1(d, tm, 256)[0], rf.vals1(d, tm, 257)[0], d[so:so + sc], b''.join(t[a:a + c] for a, c in zip(k[273], k[279])), tm


if sys.argv[3:4] == ['fault']:
    F, wrong = Counter(), []
    random.seed(5)
    for n, i, W, H, z, kz, tm in sample_pages():
        base = os.path.join(work, 'm')
        assert run(['g4img', str(W), str(H), base], z)[0] == 0
        b0 = open(base, 'rb').read()
        for _ in range(int(sys.argv[4])):
            f = os.path.join(work, 'f')
            rc, o = run(['g4fault', str(W), str(H), f, str(random.randrange(H // 10, H * 9 // 10)), str(random.randrange(12))], z)
            if rc or 'g4_fault_made 1' not in o:
                F['page refused' if rc else 'no such code on the row'] += 1
                continue
            b1 = open(f, 'rb').read()
            rows = [(y, sum(u != v for u, v in zip(b0[y * W:y * W + W], b1[y * W:y * W + W]))) for y in range(H) if b0[y * W:y * W + W] != b1[y * W:y * W + W]]
            F['page not refused, pixels wrong'] += 1
            F['  coded again equals the strip'] += 'g4_coded_again_equals_the_strip 1' in o
            F['  the wrong rows are consecutive'] += rows[-1][0] - rows[0][0] + 1 == len(rows)
            wrong.append((sum(c for _, c in rows), len(rows)))
    wrong.sort()
    print(dict(F))
    print('wrong pixels, rows: least %s, median %s, most %s' % (wrong[0], wrong[len(wrong) // 2], wrong[-1]))
else:
    args, C = [], Counter()
    for n, i, W, H, z, kz, tm in sample_pages():
        m, k = os.path.join(work, 'm%d-%d' % (n, i)), os.path.join(work, 'k%d-%d' % (n, i))
        for out, data, who in ((m, z, 'page'), (k, kz, 'key')):
            rc, o = run(['g4img', str(W), str(H), out], data)
            C['%s decodes to EOFB' % who] += rc == 0
            C['%s coded again equals its strip' % who] += 'g4_coded_again_equals_the_strip 1' in o
        C['page with tag 37686 (marks)'] += 37686 in tm
        C['page strip equals key strip'] += z == kz
        C['pages'] += 1
        args += [m, k, str(W), str(H)]
    print(dict(C))
    for mode in (['shape'], ['thr', '1'], ['thr', '2'], ['thr', '3'], ['loo', '2', '0'], ['loo', '3', '0'], ['loo', '2', '1']):
        print('\n-- g4diff ' + ' '.join(mode), flush=True)
        subprocess.run([G4D] + mode + args)
