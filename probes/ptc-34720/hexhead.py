import sys,os
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
p=sys.argv[1]; n=int(sys.argv[2]) if len(sys.argv)>2 else 200
for pg in pages(p):
    if pg['tags'].get(259,[0])[0]!=34720: continue
    o,l=pg['strips'][0]; d=pg['data'][o:o+l]
    print('page',pg['index'],'len',l)
    for i in range(0,min(n,l),16): print('%5d '%i+' '.join('%02x'%b for b in d[i:i+16]))
    print('tail:',' '.join('%02x'%b for b in d[-32:]))
