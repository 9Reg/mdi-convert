"""Render track 1: search of the integer rounding inside the transform on rpatch.py's patA (a wrong count per candidate). usage: rround.py [cases] (Docker)"""
import sys; sys.path[:0]=['/p','/s']
import numpy as np, itertools
from multiprocessing import Pool
z=np.load('/s/out/patA.npz'); rng=np.random.default_rng(1)
NMAX=int(sys.argv[1]) if len(sys.argv)>1 else 500
at=abs(z['t']); w=np.flatnonzero(z['bad']); g=np.flatnonzero(~z['bad']&(at<3)); q=np.r_[w,rng.permutation(g)[:max(0,NMAX-len(w))]]
A,H,Y,X,N,UP,HD=[z[k][q] for k in('A','H','y','x','n','up','hdr')]
def sh(x,k,m):
    if k==0 or m=='0': return x
    if m=='f': return x>>k
    if m=='n': return (x+(1<<(k-1)))>>k
    return np.where(x<0,-((-x)>>k),x>>k)
def Z(P,ax,m):
    P=np.moveaxis(P,ax,0); o=P.copy(); o[1::4]=P[1::4]+sh(P[3::4],1,m); o[3::4]=P[3::4]-sh(P[1::4],1,m); return np.moveaxis(o,0,ax)
def Bf(P,ax,m):
    P=np.moveaxis(P,ax,0); o=np.zeros_like(P); e,u,f,v=(P[k::4] for k in range(4))
    U,V,T,R=(e+u)[1:],(e-u)[:-1],(f+v)[1:],(f-v)[:-1]
    for k,y in zip((2,3,4,5),(U+V,U-V,T+R,T-R)): o[k::4][:len(y)]=sh(y,1,m)
    return np.moveaxis(o,0,ax)
def S(P,ax,m):
    P=np.moveaxis(P,ax,0); o=P.copy(); x=P[2:-2:4]
    o[2:-2:4]={'a':lambda:x+(x>>2),'f':lambda:(5*x)>>2,'n':lambda:(5*x+2)>>2,'t':lambda:sh(5*x,2,'t'),'c':lambda:x+((x+2)>>2)}[m](); return np.moveaxis(o,0,ax)
def D(P,ax,m):
    P=np.moveaxis(P,ax,0); o=P.copy(); n=len(P); x0,x1,x2,x3=(P[k:n-2:4][:(n-4)//4] for k in (2,3,4,5))
    a,b=x0+x2,x0-x2; c,d=x1+sh(x3,1,m),sh(x1,1,m)-x3
    for k,y in zip((2,3,4,5),(a-c,b-d,b+d,a+c)): o[k::4][:len(y)]=y
    return np.moveaxis(o,0,ax)
def lev(P,c,last=False):
    z,b,s,d,arr,ax,e=c
    if arr=='p':
        for a in ax: P=D(S(Bf(Z(P,a,z),a,b),a,s),a,d)
    else:
        for f,m in ((Z,z),(Bf,b),(S,s),(D,d)):
            for a in ax: P=f(P,a,m)
    if b=='0' and not last: P=sh(P,2,e)
    return P
def run(c):
    n=len(A); DD=np.empty((n,12,12),np.int64)
    for i in range(16): DD[:,i//4::4,i%4::4]=A[:,:,:,i]
    Q=np.floor(HD*.16+.5).astype(np.int64)
    DD=lev(DD*Q[:,None,None],c); P=H.astype(np.int64)*HD[:,None,None]; P[:,::4,::4]=DD
    k=np.arange(n); P=lev(P,c,c[6]=='L' )
    y=P[k,16+Y,16+X]
    if c[6]=='L': return c,None
    return c,int(((128*32768+y+64>=N*32768)!=UP).sum())
if __name__=='__main__':
    C=[(z_,b,s,d,arr,ax,e) for z_ in 'fnt' for b in '0fnt' for s in 'afnt' for d in 'fnt' for arr in 'ps' for ax in ((1,2),(2,1)) for e in ('fnt' if b=='0' else 'f')]
    print('tested',len(q),'bad base',len(w),'cands',len(C),flush=True)
    with Pool(9) as p: R=p.map(run,C,4)
    R.sort(key=lambda r:r[1])
    for r in R[:12]: print(r)
    print(R[len(R)//2],R[-1])
