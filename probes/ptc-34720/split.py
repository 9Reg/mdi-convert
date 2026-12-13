import sys,os,struct
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
from tiles import bands,tiles
p=sys.argv[1]; idx=int(sys.argv[2]); sel=[tuple(map(int,x.split(':'))) for x in sys.argv[3].split(',')]
for pg in pages(p):
    if pg['index']!=idx: continue
    o,l=pg['strips'][0]; d=pg['data'][o:o+l]; B=bands(d)
    for bk,tk in sel:
        t=tiles(B[bk])[tk]; L,b,c=struct.unpack_from('<3H',t)
        print('b%d t%d L=%d b=%d c=%d'%(bk,tk,L,b,c)); print('  [6:b]',t[6:b].hex(' ')[:400]); print('  [b:]',t[b:].hex(' '))
