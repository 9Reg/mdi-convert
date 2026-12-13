"""Render track 1: which linear scales (DC, LP, HP, or per slot) and offset explain every pixel near the rounding decision of rlap.py (linear program on
the decisions). usage: rlin.py 3|31 <base>:<pg> ... (Docker)"""
import sys; sys.path[:0]=['/p']
import numpy as np, rbase, rlap
from scipy.optimize import linprog
np.set_printoptions(linewidth=200,precision=3,suppress=True)
GR=[('DC',),('LP',),('HP',)] if len(sys.argv)>1 and sys.argv[1]=='3' else None
FS=[];Fs=[];E=[]
for s in sys.argv[2:]:
    b,p=s.rsplit(':',1); d=rbase.load(b,int(p)); A=d['A'];P=d['HPP'];st=d['step']
    x=rlap.render(A,P,st); m=d['mask']&d['tex']&(x>.5)&(x<255); f=1-(x-np.floor(x)); sel=m&((f<.005)|(f>.997))
    f=np.where(f>.5,f-1,f); mis=d['key']!=np.floor(x); fs=f[sel]; ms=mis[sel]
    # condition: key rounded up past ceil: effective shift S; f>0: missed iff S>=f ; f<=0 (just above): always up: S>=f
    up=np.where(fs>0,ms,True)
    cols=[]
    Z=np.zeros_like(A); Zp=np.zeros_like(P)
    a=Z.copy(); a[:,:,0]=A[:,:,0]; cols.append((rlap.render(a,Zp,st)-128)[sel])
    if sys.argv[1]=='3':
        a=A.copy(); a[:,:,0]=0; cols.append((rlap.render(a,Zp,st)-128)[sel]); cols.append((rlap.render(Z,P,st)-128)[sel])
    else:
        for i in range(1,16): a=Z.copy(); a[:,:,i]=A[:,:,i]; cols.append((rlap.render(a,Zp,st)-128)[sel])
        for i in range(1,16):
            h=Zp.copy(); h[i//4::4,i%4::4]=P[i//4::4,i%4::4]
            cols.append((rlap.render(Z,h,st)-128)[sel])
    FS.append(np.array(cols).T); Fs.append(fs); E.append(up)
V=np.concatenate(FS);f=np.concatenate(Fs);up=np.concatenate(E)
# remove empty columns, subsample
rng=np.random.default_rng(0); n=min(len(f),12000); q=rng.permutation(len(f))[:n]; V,f,up=V[q],f[q],up[q]
keep=np.abs(V).max(0)>0; V=V[:,keep]; k=V.shape[1]
# variables c, e (scaled 1e-6), slacks ; up: c+V e>=f ; down: c+Ve<f
s=np.where(up,-1.,1.); Aub=np.concatenate([s[:,None]*1e-3,(s[:,None]*V)*1e-6,-np.eye(n)*1e-3],1) if n<4000 else None
from scipy import sparse
Aub=sparse.hstack([sparse.csr_matrix(np.concatenate([s[:,None]*1e-3,(s[:,None]*V)*1e-6],1)),-1e-3*sparse.eye(n)])
r=linprog(np.r_[np.zeros(k+1),np.ones(n)],A_ub=Aub,b_ub=s*f,bounds=[(None,None)]*(k+1)+[(0,None)]*n,method='highs')
w=r.x; sl=w[k+1:]
print('n',n,'up',up.sum(),'violated',(sl>1e-6).sum(),'sum slack(1e-3)',sl.sum(),'max',sl.max(),'c %.4fe-3'%w[0]); 
print('eps(1e-6) kept',np.flatnonzero(keep).tolist()); print(w[1:k+1])
