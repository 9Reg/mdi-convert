import sys,os,struct,glob
sys.path.insert(0,os.path.dirname(__file__)); sys.path.insert(0,'/s/pylib')
import numpy as np
from PIL import Image
from mdiwalk import pages
from tiles import bands,tiles
from simple import subs
jp=np.asarray(Image.open('/s/out/ref.jpg').convert('L')).astype(float)
sc=jp.shape[1]/3307.0
for pg in pages('/m/reference-34720-1.mdi'):
    o,l=pg['strips'][0]; d=pg['data'][o:o+l]; W=3307; tw=256
    stats={}
    for bi,b in enumerate(bands(d)):
        for ti,t in enumerate(tiles(b)):
            s=subs(t)
            if [x[0] for x in s]!=[16,0,0]: continue
            y0=int(bi*16*sc); y1=int((bi*16+16)*sc)+1; x0=int(ti*tw*sc); x1=int(min(W,(ti+1)*tw)*sc)
            blk=jp[y0:y1,x0:x1]
            k=(s[0][1].hex(), min(W,(ti+1)*tw)-ti*tw)
            stats.setdefault(k,[]).append((blk.mean(),blk.std()) if blk.size else (-1,-1)); print(bi,ti,blk.shape) if not blk.size else None
    for k,v in sorted(stats.items(),key=lambda x:-len(x[1])):
        a=np.array(v); print(len(v),'tilew',k[1],k[0],'jpeg mean %.1f sd-of-means %.1f mean-sd %.1f'%(a[:,0].mean(),a[:,0].std(),a[:,1].mean()))
