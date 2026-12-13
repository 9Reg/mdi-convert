import sys,os,struct,glob
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
from tiles import bands,tiles
seen=set()
for fi,p in enumerate(sorted(glob.glob('/m/*.mdi'))):
  for pg in pages(p):
    if pg['tags'].get(259,[0])[0]!=34720: continue
    o,l=pg['strips'][0]; d=pg['data'][o:o+l]
    H,W=struct.unpack_from('<II',d,60); B=bands(d)
    tp=set(); bad=0; f3=set()
    for b in B:
        t=tiles(b); tp.add(len(t)); bad+=sum(isinstance(x,tuple) for x in t)
    key=(H,W,len(B),tuple(sorted(tp)))
    q=struct.unpack_from('<I',d,48)[0]; dpm=struct.unpack_from('<I',d,68)[0]
    print('file%d p%d H%d W%d bands%d tiles/band%s bad%d f48=%x dpm=%d H/bands=%.3f W/tiles=%.2f'%(fi,pg['index'],H,W,len(B),sorted(tp),bad,q,dpm,H/len(B),W/max(tp)))
