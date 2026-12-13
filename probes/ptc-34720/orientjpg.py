import sys,os
sys.path.insert(0,os.path.dirname(__file__)); sys.path.insert(0,'/s/pylib')
import numpy as np
from PIL import Image
from mdiwalk import pages
from tiles import bands,tiles
from simple import subs
jp=np.asarray(Image.open('/s/out/ref.jpg').convert('L').resize((3307,4676),Image.BILINEAR)).astype(float)
for pg in pages('/m/reference-34720-1.mdi'):
    o,l=pg['strips'][0]; d=pg['data'][o:o+l]
    m=np.log1p(np.array([[len(subs(t)[0][1]) for t in tiles(b)] for b in bands(d)],float))
H=4676; nb,nt=m.shape
for fv in (0,1):
  for top in ([0] if not fv else [-16,-8,0,8,12,16,24,28]):
    s=np.zeros((nb,nt))
    for bi in range(nb):
        r0=bi*16 if not fv else H+top-16*(bi+1)
        for ti in range(nt):
            blk=jp[max(0,r0):max(0,min(H,r0+16)),ti*256:(ti+1)*256]; s[bi,ti]=blk.std() if blk.size>256 else 0
    print('bottom-up' if fv else 'top-down', top, 'corr %.3f'%np.corrcoef(m.ravel(),s.ravel())[0,1])
