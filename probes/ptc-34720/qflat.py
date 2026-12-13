"""Which DC dequantiser Q (DC*Q rounded) and output rounding rnd reproduce the measured flat levels
(dclevel.py: DC 22..34 -> grey) through the OVERLAP_MODE 2 transform? Prints the passing ranges."""
import numpy as np
import local
L = {22: 210, 23: 214, 24: 218, 25: 221, 26: 225, 31: 244, 32: 248, 33: 251}
for rnd in range(8):
    ok = []
    for qi in range(21000, 23500):
        q = qi / 100
        if all(np.unique(local.reg(np.full((3, 6), v), q, rnd)).tolist() == [g] for v, g in L.items()): ok.append(q)
    if ok: print('rnd', rnd, 'Q pass', len(ok), 'from', ok[0], 'to', ok[-1], 'integers', [x for x in ok if x == int(x)])
