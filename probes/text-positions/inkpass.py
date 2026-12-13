# usage: inkpass.py run.json [second run.json]. Pages passing in either run: A = words more than twice as dark as the gaps; B = over half of all
# box edges have the first ink within 2 pixels. Counts, then the pages passing neither as list index, page, words.
import json, sys, collections
ok = collections.defaultdict(lambda: [0, 0, 0])
for f in sys.argv[1:]:
    for r in json.load(open(f)):
        q = {l.split()[0]: list(map(int, l.split()[1:])) for l in r['out'].splitlines() if l[:3] in ('cat', 'edg')}
        if 'cat0' not in q: continue
        n, a, d, e = q['cat0']; g = q.get('cat1', [0, 1, 0, 0]); k = ok[r['f'], r['p']]; k[2] = n
        k[0] |= d / a > 2 * g[2] / max(1, g[1]); k[1] |= sum(sum(q['edge%d' % i][4:9]) for i in range(4)) / 4 / n > .5
print(sorted(collections.Counter((('A' if v[0] else '-') + ('B' if v[1] else '-')) for v in ok.values()).items()), len(ok))
bad = sorted([k + (v[2],) for k, v in ok.items() if not v[0] and not v[1]], key=lambda t: -t[2]); print('neither', len(bad), [b[2] for b in bad][:40])
print('largest', bad[:6])
