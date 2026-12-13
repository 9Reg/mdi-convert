import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from ink import *; from isf import *
for f in sys.argv[2:]:
    for r,b in strokes(nodes(blob(open(f,'rb').read())[2]['InkStream'])[1]):
        for s in parse(b)['strokes']:
            if s['raw'][0]==int(sys.argv[1],16): print(s['n'],s['raw'][1:].hex())
