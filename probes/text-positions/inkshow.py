# usage: inkshow.py out.json. The sums of ink.py, by page kind, rotation and matrix.
import sys, json, collections
R = json.load(open(sys.argv[1])); S = collections.defaultdict(lambda: collections.defaultdict(lambda: [0] * 14)); bad = collections.Counter(); per = collections.defaultdict(list)
for r in R:
    k = (r['kind'], 'rot %d' % r['rot'], 'identity' if r['ident'] else 'matrix')
    if not r['out'].startswith('page'):
        if r['n'] or r['rot'] < 0: bad[r['kind'], r['out'].split('\n')[0][:30]] += 1
        continue
    S[k]['pages'][0] += 1; q = {}
    for l in r['out'].splitlines():
        a = l.split(); v = list(map(int, a[1:])); q[a[0]] = v
        for i, x in enumerate(v): S[k][a[0]][i] += x
    if 'cat0' in q and q['cat0'][1]:
        d = q['cat0'][2] / q['cat0'][1]; c = q.get('cat2', [0, 1, 0])[2] / max(1, q.get('cat2', [0, 1, 0])[1]); g = q.get('cat1', [0, 1, 0]); gd = g[2] / max(1, g[1])
        per[k].append((d, c, gd, d > 2 * gd, q['page'][2] / max(1, q['page'][1]), r['f'], r['p']))
print('not scored', dict(bad))
for k in sorted(S):
    s = S[k]; pg = s['page']
    f = lambda c: '%d boxes, dark %.4f, without ink %d' % (s[c][0], s[c][2] / max(1, s[c][1]), s[c][3]) if s[c][0] else '-'
    print(k, 'pages', s['pages'][0], '| page dark %.4f, of it inside words %.3f' % (pg[1] / pg[0], pg[2] / max(1, pg[1])))
    for c, n in (('cat0', 'words'), ('cat1', 'gaps'), ('cat2', 'mirrored words'), ('cat3', 'mirrored gaps'), ('cat4', 'words without matrix')): print('   ', n, f(c))
    for i, e in enumerate('left right top bottom'.split()):
        v = s['edge%d' % i]; t = sum(v) or 1; print('    %-6s' % e, ' '.join('%.3f' % (x / t) for x in v))
    p = per[k]; print('    pages with words more than twice as dark as gaps: %d of %d; words darker than the mirrored: %d; median dark of words %.3f' % (sum(x[3] for x in p), len(p), sum(x[0] > x[1] for x in p), sorted(x[0] for x in p)[len(p) // 2] if p else 0))
