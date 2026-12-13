"""Render track 2: which rounding of level 2's samples S explains the near-decision pixels (classes 0 and 1 of rcases.py's csB, level 1 left exact): wrong counts with S raised or
lowered near one half, S fractions in 1/16, the up share by the remaining distance; writes the cases with no S near one half (/s/out/l1.bin). usage: rsamp.py <header>   (Docker)"""
import sys; sys.path[:0]=['/p']
import numpy as np
z=np.load('/s/out/csB.npz'); A=z['A'];t=z['t']
HD=int(sys.argv[1]); q=np.floor(HD*.16+.5)
m=np.flatnonzero((z['cls']<=1)&(z['hdr']==HD)&(abs(t)<4)); A=A[m].astype(float)
n=len(m); D=np.zeros((n,12,12))
for k in range(16): D[:,k//4::4,k%4::4]=A[:,:,:,k]*q
def f1(P,ax):
    P=np.moveaxis(P,ax,0); c0,c1,c2,c3=(P[k::4] for k in range(4)); o1,o3=c1+c3/2,c3-c1/2
    L,R=(c0-o1)[:-1],(c0+o1)[1:]; l,r=(c2-o3)[:-1],(c2+o3)[1:]; X0,X1,X2,X3=(R+L)*1.25,R-L,r+l,r-l; a,b=X0+X2,X0-X2; c,d=X1+X3/2,X1/2-X3
    o=np.zeros_like(P)
    for k,y in zip((2,3,4,5),(a-c,b-d,b+d,a+c)): o[k::4][:len(y)]=y/2
    return np.moveaxis(o,0,ax)
S=f1(f1(D,2),1); y,x=z['y'][m],z['x'][m]; N=z['n'][m]; up=z['up'][m]; T=t[m]
def l1(S):
    P=np.zeros((n,48,48)); P[:,::4,::4]=S; return f1(f1(P,2),1)[np.arange(n),16+y,16+x]+64+128*32768-N*32768
R=np.floor(S+.5); t2=l1(R); fr=(S-np.floor(S))*16
by=y//4+np.where(y%4>=2,0,-1); bx=x//4+np.where(x%4>=2,0,-1); oy=(y%4-2)%4; ox=(x%4-2)%4
k=np.arange(n); F4=np.stack([fr[k,4+by+a,4+bx+b] for a in(0,1) for b in (0,1)],1); pos=np.stack([((by+a)%4)*4+(bx+b)%4 for a in(0,1) for b in (0,1)],1)
W=np.array([[.9,.1],[.7,.3],[.3,.7],[.1,.9]])
# weight of S(a,b) on y: kernel (lower,upper) from 8-tap: offsets. tabulate with l1 of unit
w=np.zeros((n,4))
for j,(a,b) in enumerate(((0,0),(0,1),(1,0),(1,1))):
    U=np.zeros_like(S); U[k,4+by+a,4+bx+b]=1; w[:,j]=l1(U)-(64+128*32768-N*32768)
# which S just below .5 would fix: count for each case if raising all S with frac in [lo,8) -> +1
for lo in (8,7.5,7,6.5,6,5.5,5,4):
    R2=R+((fr>=lo)&(fr<8)); t3=l1(R2); best=min((int(((t3>=c)!=up).sum()),c) for c in np.arange(-1,1,.0625)); print('S up from frac',lo,'wrong',best)
for hi in (8.5,9,10):
    R2=R-((fr<hi)&(fr>=8)); t3=l1(R2); best=min((int(((t3>=c)!=up).sum()),c) for c in np.arange(-1,1,.0625)); print('S down to frac',hi,'wrong',best)
# cases with exactly one S with frac in [4,8): its frac, w, position vs up, where t2 in (-w-.15,-.2)
from collections import defaultdict
H=defaultdict(lambda:[0,0])
for i in range(n):
    c=np.flatnonzero((F4[i]>=4)&(F4[i]<8)); 
    if len(c)!=1: continue
    j=c[0]
    if -w[i,j]-.1<=t2[i]<-.3: H[(round(F4[i,j],2))][int(up[i])]+=1
print('one S in [4,8): frac -> [down, up]'); print(sorted((float(a),b) for a,b in H.items()))
H=defaultdict(lambda:[0,0])
for i in range(n):
    c=np.flatnonzero((F4[i]>=8)&(F4[i]<12)) 
    if len(c)!=1: continue
    j=c[0]
    if -.1<=t2[i]<w[i,j]-.2: H[(round(F4[i,j],2))][int(up[i])]+=1
print('one S in [8,12): [down, up] where its lowering matters'); print(sorted((float(a),b) for a,b in H.items()))
v=np.unique(t2[abs(t2)<.6]); print([(float(a),int((t2==a).sum()),int(up[t2==a].sum())) for a in v])
ok=~((F4>=4)&(F4<=9)).any(1)&(abs(t2)<.6); idx=np.load('/s/out/csB.npz')
np.save('/s/out/okidx.npy',m[ok]); print('unambiguous',ok.sum(),'t2 of ups <0',sorted(np.unique(t2[ok&up&(t2<0)]).tolist()),'downs>-.2',sorted(np.unique(t2[ok&~up&(t2>-.2)]).tolist()))
# dump X00 X01 X10 X11 (S ints), oy ox t2 up
S4=np.stack([R[k,4+by+a,4+bx+b] for a in(0,1) for b in (0,1)],1).astype(np.int64)
np.concatenate([S4[ok],np.stack([oy[ok],ox[ok],N[ok].astype(np.int64),up[ok].astype(np.int64)],1),np.round(t2[ok]*1024).astype(np.int64)[:,None]],1).astype(np.int64).tofile('/s/out/l1.bin')
