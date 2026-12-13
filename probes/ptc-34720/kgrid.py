"""Exhaustive k-rule grid against the exact parses (kseq.kseqs: parses left after the kr rule), numpy over
all constant sets at once. Rule: kp += UQ (zero at k = 0), += UP (full run, k > 0), -= DQ (nonzero, k = 0),
-= DN (nonzero, k > 0); kp clamped to [CL, 80]; k = max(0, kp) >> 4; kp starts at kp0 (k = 1 for the DC).
A tile counts when any of its k sequences is reproduced. usage: kgrid.py <dct.pkl> <CL> [max seqs per tile]"""
import sys, pickle, itertools
import numpy as np
import kseq
L = pickle.load(open(sys.argv[1], 'rb')); CL = int(sys.argv[2]); MS = int(sys.argv[3]) if len(sys.argv) > 3 else 8
A = np.array(list(itertools.product(range(16, 32), range(0, 21), range(0, 25), range(0, 25), range(0, 33))), np.int16)
kp0, UQ, UP, DQ, DN = (A[:, i] for i in range(5))
print('constant sets', len(A), flush=True)
score = np.zeros(len(A), np.int32); used = 0
for d, tg in L:
    K = kseq.kseqs(d, tg)
    if not K or len(K) > MS: continue
    used += 1; hit = np.zeros(len(A), bool)
    for s in K:
        kp = kp0.copy(); ok = np.ones(len(A), bool)
        for ev, x, k in s:
            ok &= (np.maximum(kp, 0) >> 4) == k
            if ev == 'z': kp = kp + (UQ if k == 0 else UP)
            else: kp = kp - (DQ if k == 0 else DN)
            kp = np.clip(kp, CL, 80)
        hit |= ok
    score += hit
o = np.argsort(-score)[:25]
print('tiles used', used)
for i in o: print(int(score[i]), 'kp0 %d UQ %d UP %d DQ %d DN %d' % tuple(int(v) for v in A[i]))
