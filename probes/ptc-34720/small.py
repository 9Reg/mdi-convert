import sys,os,struct
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
from tiles import bands,tiles
for p in sys.argv[1:]:
  for pg in pages(p):
    for o,l in pg['strips']:
        d=pg['data'][o:o+l]; H,W=struct.unpack_from('<II',d,60)
        B=bands(d); print(os.path.basename(p),'H',H,'W',W,'tw',struct.unpack_from('<H',d,84)[0],'nb',len(B),'sizes',[len(b) for b in B][:12])
        for k in (0,1,len(B)-1):
            for t in tiles(B[k]): print('  b%d len %d u16 %s'%(k,len(t),struct.unpack_from('<3H',t)), t[6:].hex())
  # subifd
