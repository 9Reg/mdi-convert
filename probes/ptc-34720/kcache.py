"""Cache, per DC target tile, every k-event sequence left after the kr rule (kseq.kseqs) so k-rule families
can be scored fast. Event = (ev, x, k): ev 'z' (x = zeros covered) or 'nz' (x = run bits value r), k = k used.
usage: kcache.py <dct.pkl> <out.pkl>   (plain python3)"""
import sys, pickle
import kseq
L = pickle.load(open(sys.argv[1], 'rb'))
C = [sorted(kseq.kseqs(d, tg)) for d, tg in L]
pickle.dump(C, open(sys.argv[2], 'wb'))
print('tiles', len(C), 'empty', sum(1 for c in C if not c), 'max seqs', max(map(len, C)))
