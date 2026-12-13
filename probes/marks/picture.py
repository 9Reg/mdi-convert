"""A picture mark against the key (numpy, Pillow; private inputs): its box, its scaling. Counts only.
usage: picture.py [--rgb <pic.rgb>] <pic.jpg> <page.rgb> <page.diff> (under.c) <W> <dpi> <X> <Y> <Width> <Height> (BoundingRect)
--rgb: the picture as another decoder wrote it (raw 8-bit RGB, rows top first; tests/media_picture.rs writes
zune-jpeg's), scaled instead of Pillow's decode; the two decodes are compared first."""
import sys
import numpy as np
from PIL import Image, JpegImagePlugin
raw=None
if sys.argv[1]=='--rgb': raw=sys.argv[2]; del sys.argv[1:3]
W,dpi,X,Y,bw,bh=map(int,sys.argv[4:]); page=np.fromfile(sys.argv[2],np.uint8).reshape(-1,W,3); K=page.copy()
d=np.fromfile(sys.argv[3],np.dtype([('x','<u4'),('y','<u4'),('p','u1',3),('k','u1',3)])); K[d['y'],d['x']]=d['k']
f=lambda v:(v*dpi*2+1000)//2000
x0,y0,x1,y1=f(X),f(Y),f(X+bw),f(Y+bh); w,h=x1-x0,y1-y0; k=K[y0:y1,x0:x1].astype(int); im=Image.open(sys.argv[1]); J=np.asarray(im).astype(np.int64); n,m=J.shape[:2]
print('sampling (Pillow: 0 4:4:4, 1 4:2:2, 2 4:2:0)',JpegImagePlugin.get_sampling(im),'layers',im.layers,'adobe',im.info.get('adobe'),'icc',len(im.info.get('icc_profile') or b''),'jfif',im.info.get('jfif'))
if raw:
    Z=np.fromfile(raw,np.uint8).astype(np.int64).reshape(n,m,3); e=Z-J
    print('decoder vs Pillow: samples differing %d of %d, largest %d, higher %d lower %d'%((e!=0).sum(),e.size,np.abs(e).max(),(e>0).sum(),(e<0).sum())); J=Z
print('picture',m,n,im.mode,'box',(x0,y0,x1,y1),'px',w*h,'| differing px',len(d),'their box',(d['x'].min(),d['y'].min(),d['x'].max()+1,d['y'].max()+1))
mul=lambda M,A:(M@A.reshape(len(A),-1)).reshape(len(M),*A.shape[1:])
mulx=lambda M,A:np.moveaxis(mul(M,np.moveaxis(A,1,0)),0,1)
def sc(t,r):
    s=np.clip(r,0,255).astype(int)-k; e=np.abs(s); print('%-46s px exact %.2f%% samples wrong %d of %d (high %d low %d) over 1 %d mean %.4f max %d'%(t,100*(e.max(2)==0).mean(),(e>0).sum(),e.size,(s>0).sum(),(s<0).sum(),(e>1).sum(),e.mean(),e.max()),flush=True)
for t in('nearest','bilinear','box','hamming','bicubic','lanczos'): sc('Pillow '+t,np.asarray(im.resize((w,h),getattr(Image.Resampling,t.upper()))))
def area(n,N):
    e=np.arange(n+1)*N/n; i=np.arange(N); M=np.array([np.clip(np.minimum(e[q+1],i+1)-np.maximum(e[q],i),0,None) for q in range(n)]); return M/M.sum(1,keepdims=True)
g=lambda v:np.floor(v+.5); Ax,Ay=area(w,m),area(h,n)
sc('area average, one rounding',g(mulx(Ax,mul(Ay,J)))); sc('area, rows first then columns',g(mulx(Ax,g(mul(Ay,J))))); sc('area, columns (x) rounded first',g(mul(Ay,g(mulx(Ax,J)))))
def overlap(n,N):
    s=(N<<16)//n; e=np.arange(n+1)*s; i=np.arange(N)<<16; return s,np.array([np.clip(np.minimum(e[q+1],i+65536)-np.maximum(e[q],i),0,None) for q in range(n)])
def weights(n,N):
    s,O=overlap(n,N); F=(1<<32)//s; M=np.zeros_like(O)
    for i in range(N):
        Q=np.nonzero(O[:,i])[0]
        for j,q in enumerate(Q): M[q,i]=F-M[Q[0],i] if j else F if O[q,i]==65536 else (O[q,i]*F)>>16
    return M
for t,N2 in(('overlap weights cut to 1/65536',lambda n,N:(overlap(n,N)[1]<<16)//overlap(n,N)[0]),('THE RULE (weights())',weights)):
    sc(t,(mul(N2(h,n),(mulx(N2(w,m),J)+32768)>>16)+32768)>>16)
