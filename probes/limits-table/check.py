#!/usr/bin/env python3
"""Reads the tick list and the sums of specs/0001-mdi-to-pdf.md section 8. `python3 -I -B check.py [SPEC]`; exit 1 on a fault.
Faults: a tick row without six filled cells or without a [line] of the sum in its Memory cell; a line of the sum that no row
names; a sum that is not its column's; a sum line or working case that is not its own parts'; a case over the working line;
render's sum."""
import os, re, sys
P = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../specs/0001-mdi-to-pdf.md')
s = open(P, encoding='utf-8').read(); L = s.split('\n'); bad = []
def fault(*a): bad.append(' '.join(map(str, a)))
def rows(i):
    while L[i].strip().startswith('|'):
        yield [c.strip() for c in L[i].strip()[1:-1].split(' | ')]; i += 1
def find(x): return next(i for i, l in enumerate(L) if l.strip().startswith(x))
mib = lambda c: int(re.match(r'(?:\*\*)?(?:under )?(\d+) MiB', c)[1])
# the one sum
S = {}; total = None
for c in rows(find('| Held | At most |') + 2):
    if '**sum**' in c[0]: total = mib(c[1]); continue
    k = re.match(r'\[(\w+)\]', c[0]); S[k[1] if k else fault('no name', c[0][:30])] = (mib(c[1]), c[0])
if total != sum(v[0] for v in S.values()): fault('sum', total, 'is not', sum(v[0] for v in S.values()))
parts = dict(pdf=r'chunks (\d+).*them (\d+)', fonts=r"document's (\d+).*`--font-dir` (\d+).*names (\d+); the blank fonts (\d+) and their map (\d+), faces asked for (\d+)")
for k, x in parts.items():
    v = sum(map(int, re.search(x, S[k][1]).groups()))
    if v != S[k][0]: fault(k, S[k][0], 'is not', v)
# the tick list
seen = set(); n = 0; H = ['Path', 'Limit on one', 'Total over the file', 'Memory', 'Past it', "Share's maximum"]
i = find('| Path | Limit on one')
if next(rows(i)) != H: fault('head')
for c in rows(i + 2):
    n += 1
    if len(c) != 6: fault('cells', len(c), c[0][:40]); continue
    for h, x in zip(H, c):
        if not x: fault('empty', h, c[0][:40])
    t = re.findall(r'\[(\w+)\]', c[3])
    if not t: fault('no line named', c[0][:40])
    for k in t:
        if k != 'none' and k not in S: fault('unknown line', k, c[0][:40])
    seen |= set(t)
for k in S:
    if k not in seen: fault('no row names', k)
# the working cases
j = find('| Working memory, never two'); m = 0
for c in rows(j + 2):
    m += 1; v = mib(c[1])
    over = re.search(r'(\d+) with a picture, the (\d+) over being of \[pixels\]', c[1])
    if v > S['working'][0] and not over: fault('case over the line', c[0][:30])
    if c[0].startswith('a vector page'):
        g = [int(re.search(x, c[0])[1]) for x in (r'EMF (\d+)', r'list (\d+)', r'proof document (\d+)', r'content (\d+)', r'saves (\d+)', r'the rest (\d+)')]
        if sum(g) != v: fault('vector page', v, 'is not', sum(g))
        pic = sum(int(re.search(x, c[0])[1]) for x in (r'decoded (\d+)', r'stream.*? (\d+), and its', r'window (\d+)'))
        w = sum(g) - g[2] + max(pic, g[2])
        if not over or w != int(over[1]) or w - v != int(over[2]) or w - S['working'][0] > S['pixels'][0]: fault('picture case', w, 'is not', c[1])
    if c[0].startswith('marks'):
        g = 4 * 7 + sum(int(re.search(x, c[0])[1]) for x in (r'JPEG (\d+)', r"text (\d+),", r'content (\d+)', r'list of marks (\d+)', r'built marks (\d+)', r'built runs (\d+)', r'draw room (\d+)')) + 24
        if g != v: fault('marks', v, 'is not', g)
    if c[0].startswith('the text layer'):
        g = sum(int(re.search(x, c[0])[1]) for x in (r'37679 (\d+)', r'37681 (\d+)', r'bytes (\d+)', r'content (\d+)', r'kept to draw (\d+)'))
        if g != v: fault('layer', v, 'is not', g)
r = re.search(r'× 4 bytes (\d+), one mask and its temporary (\d+) each, the working memory of one page (\d+)(?: \([^)]*\))?, the fonts.*? (\d+): (\d+) MiB', s)
if not r: fault('render', 'line not found')
elif int(r[1]) + 2 * int(r[2]) + int(r[3]) + int(r[4]) != int(r[5]): fault('render', r[5], 'is not', int(r[1]) + 2 * int(r[2]) + int(r[3]) + int(r[4]))
for b in bad: print('FAULT', b)
print('rows %d, lines of the sum %d, sum %d MiB, working cases %d, render %s MiB, faults %d' % (n, len(S), total, m, r[5] if r else '?', len(bad)))
sys.exit(bool(bad))
