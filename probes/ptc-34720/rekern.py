"""Render track 2: the 1-D kernels of the plane's low edge (pixels 0..15), no edge model: the other axis is transformed exactly (rctl.py), then every pixel is
regressed on level 2's 8 coefficients (first two macroblocks) and level 1's 20 (first five blocks). Env AX 1 left (default) / 0 bottom.
usage: rekern.py <base>:<pg> ...   (Docker)"""
import sys; sys.path[:0]=['/p','/s']
import os
import numpy as np, rbase, rctl
AX=int(os.environ.get('AX','1'))
XT=[];YT=[]
for s in sys.argv[1:]:
    b,p=s.rsplit(':',1); d=rbase.load(b,int(p)); ok=d['nine']&d['grey']&~np.isnan(d['key']); h=int(d['hdr']); q=np.floor(h*.16+.5)
    A=d['A']; nb,mw,_=A.shape; D=np.empty((4*nb,4*mw))
    for i in range(16): D[i//4::4,i%4::4]=A[:,:,i]
    P=d['HPP'].astype(float); key=d['key']
    if AX==0: D,P,key,ok=D.T,P.T,key.T,ok.T
    D=rctl.f1(D*q,0,.5,1.25,.5)            # level 2 across
    P=P*h; P[::4,::4]=0
    V=rctl.f1(P[:,:20],0,.5,1.25,.5)       # level 1 across, HP part
    U=np.zeros((P.shape[0],8)); U[::4]=D[:,:8]; U=rctl.f1(U,0,.5,1.25,.5)   # level 2 coefs -> rows
    sel=ok[:,:16].all(1)&((key[:,:16]>0)&(key[:,:16]<255)).all(1); sel[:48]=False
    act=(V!=0).any(1)|(U[:,1:]!=U[:,:1]).any(1)&(U[:,[1,2,3,5,6,7]]!=0).any(1); sel&=act
    XT.append(np.concatenate([U[sel],V[sel]],1)/32768); YT.append((key[:,:16][sel]-128+.5)); print(d['name'],sel.sum())
X=np.concatenate(XT);Y=np.concatenate(YT); X=np.concatenate([X,np.ones((len(X),1))],1)
w,_,rk,sv=np.linalg.lstsq(X,Y,rcond=1e-9); r=Y-X@w
print('n',len(X),'rank',rk,'rms per x',r.std(0).round(3)); np.set_printoptions(precision=4,suppress=True,linewidth=220)
cov=np.sqrt(np.diag(np.linalg.pinv(X.T@X)))*.29
print('se',cov)
W=w.T   # x by coef
print('level-2 coefs MB0 c0..c3, MB1 c0..c3'); print(W[:,:8])
print('level-1 blocks 0..4 (k0 only HP part)')
for b in range(3): print('block',b); print(W[:,8+4*b:12+4*b])
