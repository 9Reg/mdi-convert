"""Which decoded-white, key-black pixels are explained by (local pattern, position mod m): flips at even x, y only. Docker; reads out/*.raw
(blc1 scratch) and decoded pages from blc DUMP (coord scratch). usage: cell.py <page>..."""
import sys,struct; sys.path[:0]=['/s/blc1/pylib']
import numpy as np
from collections import Counter
def load(p):
    r=open(f"/s/blc1/out/{p}.raw","rb").read(); W,H,l=struct.unpack("<III",r[:12])
    return np.frombuffer(r[12+l:],np.uint8).reshape(H,W),np.frombuffer(open(f"/s/coord/{p}.im","rb").read(),np.uint8).reshape(H,W)
for m in (2,4,8):
  for rad in ((1,1),(1,2),(2,1),(2,2),(2,3),(3,3)):
    F=Counter();N=Counter()
    for p in sys.argv[1:]:
        key,im=load(p);H,W=im.shape;a,b=rad;P=np.pad(im,((a,a),(b,b)))
        code=np.zeros((H,W),np.uint64)
        for dy in range(-a,a+1):
            for dx in range(-b,b+1): code=code*2+P[a+dy:a+dy+H,b+dx:b+dx+W]
        yy,xx=np.mgrid[0:H:2,0:W:2]
        c=code[::2,::2]; i=im[::2,::2];k=key[::2,::2]
        cell=((yy%m)*m+xx%m)
        sel=(i==0)&(c!=0); c=c[sel]; cell=cell[sel]; k=k[sel]
        u,inv=np.unique(np.stack([c,cell.astype(np.uint64)]),axis=1,return_inverse=True); inv=inv.ravel()
        n=np.bincount(inv); f=np.bincount(inv,weights=k)
        for q in np.nonzero(f)[0]: 
            key_=(int(u[0,q]),int(u[1,q]));F[key_]+=int(f[q])
        for q in range(len(n)): N[(int(u[0,q]),int(u[1,q]))]+=int(n[q])
    tot=sum(F.values());occ=sum(N[k] for k in F);pure=sum(F[k] for k in F if F[k]==N[k])
    print("mod",m,"rad",rad,"flips",tot,"patterns",len(F),"occ",occ,"pure flips",pure)
    if rad==(1,1):
        for (c,ce),v in F.most_common(16):
            s=format(c,'09b').replace('0','.').replace('1','#'); print("   ",s[:3],s[3:6],s[6:],"y%d x%d"%divmod(ce,m),v,N[(c,ce)])
