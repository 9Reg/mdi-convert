# usage: consume.py pages.pkl . Counts only: every page decoded, its length used to the last byte, counts against the text.
import sys, os, pickle, collections, struct
sys.path.insert(0, os.path.dirname(os.path.abspath(sys.argv[0])))
import decode as D
c = collections.Counter()
for p in pickle.load(open(sys.argv[1], 'rb')):
    try: t = D.text(p['t679']); P = D.decode(p['x'], t)
    except D.Bad as e: c['BAD', str(e), p['kind']] += 1; continue
    k = '%08x font0=%s' % (P['ver'], P['fonts'][0] if P['n'] else None)
    c['ok', p['kind']] += 1
    c[k, 'tail', P['tail'], 'left', P['left'], 'end', (len(P['end']), P['end'].hex()) if P['tail'] else ''] += 1
    c['ffs==Q', P['ffs'] == P['Q']] += 1; c['z1,z2', set(P['z1'] + P['z2'])=={1} or not P['K']] += 1
    c['zrot==rot', all(b == P['rot'] & 255 for b in P['zrot'])] += 1; c['l4 zero', not any(P['l4'])] += 1
    c['cfont<n', not P['C'] or max(P['cfont']) < P['n']] += 1
    need = P['bounds']
    if P['W']:
        bb = lambda B: (min(b[0] for b in B), min(b[1] for b in B), max(b[2] for b in B), max(b[3] for b in B))
        c['bounds==', 'zones', bb(P['zones']) == need, 'lines', bb(P['lines']) == need, 'words', bb(P['boxes']) == need, 'ver', k] += 1
    if P['tail']:
        c['w16 col3', tuple(sorted({w[3] for w in P['w16']}))[:4]] += 1
        c['w16 col1', tuple(sorted({w[1] for w in P['w16']}))[:3]] += 1
        c['w16 col2', tuple(sorted({w[2] for w in P['w16']}))[:3]] += 1
        c['w16 col0 == font of a char of the word', 0] += 0
        c['A', min(len(P['A']), 3)] += 1; c['pics', min(len(P['pics']), 3)] += 1; c['tables', min(len(P['tables']), 3)] += 1
for a in sorted(c, key=str): print(a, c[a])
