import sys; sys.path[:0]=['/s/pylib']
import numpy as np, os
from PIL import Image
Image.MAX_IMAGE_PIXELS=1<<30
L={'sample-mdi-34718+34720-5':range(1,8),'sample-mdi-34718+34720-6':range(0,3),'sample-mdi-34718-1':[0],'reference-34718-1':[1],'sample-mdi-34718+34720-1':[1],'sample-mdi-34718+34720-2':[1],'sample-mdi-34718+34720-4':[3,4,9,10],'sample-mdi-34718+34720-3':[1,2]+list(range(4,21))}
for b in L:
    im=Image.open('/m/mdi2tif/%s.tif'%b)
    for i in L[b]:
        im.seek(i); ph=im.tag_v2.get(262); co=im.tag_v2.get(259); fo=im.tag_v2.get(266)
        if im.mode!='1': print(b,i,im.mode,im.size,'photometric',ph,co); a=None; 
        a=np.asarray(im.convert('RGB')); 
        g=(a.min(axis=2)<128) if im.mode!='1' else (a[:,:,0]==0)
        np.save('/s/out/%s-p%d.npy'%(b,i), np.packbits(g,axis=1))
        s=''
        for r in (0,1,2):
            c=np.flatnonzero(np.diff(g[r].astype(int)))+1; s+=' r%d[%d]%s'%(r,g[r,0],c[:6].tolist())
        rows=np.flatnonzero(g.any(axis=1))
        print(b[-9:],i,im.mode,im.size,'ph',ph,'co',co,'fo',fo,'black %.3f'%g.mean(),'first black row',rows[0] if len(rows) else None,s)
