import sys,os
sys.path.insert(0,os.path.dirname(__file__)); sys.path.insert(0,'/s/pylib')
import numpy as np
from PIL import Image
from mdiwalk import pages
from tiles import bands,tiles
from simple import subs
import rlgr
jp=np.asarray(Image.open('/s/out/ref.jpg').convert('L').resize((3307,4676),Image.BILINEAR)).astype(float)
for pg in pages('/m/reference-34720-1.mdi'):
    o,l=pg['strips'][0]; d=pg['data'][o:o+l]; B=bands(d)
H=4676
for kr0 in (1,2):
    rlgr.P.update(LS=3,k0=1,kr0=kr0,UP=2,DN=6,UQ=2,DQ=3)
    dc=[]; mean=[]
    for bi,b in enumerate(B):
        r0=H-16*(bi+1)
        for ti,t in enumerate(tiles(b)):
            c,data=subs(t)[0]
            v,_=rlgr.rlgr1(data,1,maxun=400)
            blk=jp[max(0,r0):max(0,r0+16),ti*256:(ti+1)*256]
            if blk.size>256: dc.append(v[0]); mean.append(blk.mean())
    dc=np.array(dc,float); mean=np.array(mean)
    print('kr0',kr0,'tiles',len(dc),'DC range',dc.min(),dc.max(),'corr(DC, JPEG tile mean) %.3f'%np.corrcoef(dc,mean)[0,1])
    a,b0=np.polyfit(dc,mean,1); print('  fit mean = %.2f*DC + %.1f'%(a,b0))
    if kr0==1:
        nt=13; img=np.zeros((len(B),nt))
        for bi,b in enumerate(B):
            for ti,t in enumerate(tiles(b)): img[len(B)-1-bi,ti]=rlgr.rlgr1(subs(t)[0][1],1,maxun=400)[0][0]
        g=np.clip(a*img+b0,0,255).astype(np.uint8)
        Image.fromarray(g).resize((nt*16,len(B)*1),Image.NEAREST).save('/s/out/ref_dc_tiles.png')
