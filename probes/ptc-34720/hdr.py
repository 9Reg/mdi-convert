import sys,struct,glob,os
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
for p in sorted(glob.glob('/m/*.mdi')):
    for pg in pages(p):
        t=pg['tags']
        if t.get(259,[0])[0]!=34720: continue
        for o,l in pg['strips']:
            d=pg['data'][o:o+l]
            w=list(struct.unpack_from('<24I',d,8)) if l>=104 else None
            print(os.path.basename(p)[11:], pg['index'], 'W%d H%d'%(t[256][0],t[257][0]), 'dpi', t.get(282,[0])[0]//max(1,t.get(282,[0,1])[1]), 'len',l, d[:8], ' '.join('%x'%x for x in w))
