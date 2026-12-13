"""Per page: wrong pixels by direction and how many sit at even x and even y. Docker, as cell.py."""
import sys,struct,glob,os; sys.path[:0]=['/s/blc1/pylib']
import numpy as np
for f in sorted(glob.glob('/s/blc1/out/*.raw')):
    p=os.path.basename(f)[:-4]; r=open(f,"rb").read(); W,H,l=struct.unpack("<III",r[:12])
    key=np.frombuffer(r[12+l:],np.uint8).reshape(H,W); im=np.frombuffer(open(f"/s/coord/{p}.im","rb").read()[:W*H],np.uint8).reshape(H,W)
    d=im!=key; y,x=np.nonzero(d&(key==1)); y2,x2=np.nonzero(d&(key==0))
    ev=((x%2==0)&(y%2==0)).sum()
    print(p,"w->b",len(x),"even/even",int(ev),"| b->w",len(x2), np.unique(np.stack([y2%2,x2%2]),axis=1,return_counts=True)[1].tolist() if len(x2) else "", ("rows",int(y2.min()),int(y2.max()),"cols",int(x2.min()),int(x2.max())) if len(x2) else "")
