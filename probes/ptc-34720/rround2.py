"""Render track 1: rround.py's winner family refined (Z / 5/4 / DCT modes, 2-D 25/16, end shifts). usage: rround2.py (Docker)"""
import sys; sys.argv=[sys.argv[0],'800']+sys.argv[1:]
exec(open('/p/rround.py').read().split("if __name__")[0])
def Z(P,ax,m):
    P=np.moveaxis(P,ax,0); o=P.copy(); a,b=P[1::4],P[3::4]
    h=lambda x,q:{'f':x>>1,'n':(x+1)>>1,'t':sh(x,1,'t'),'a':np.sign(x)*((abs(x)+1)>>1)}[q]
    m1,m2=m[0],m[1]                      # modes of +b/2 and -a/2; capital: negate inside
    o[1::4]=a+h(b,m1); o[3::4]=b+h(-a,m2) if len(m)>2 else b-h(a,m2); return np.moveaxis(o,0,ax)
def S2(P,m):                             # 2-D 25/16 on X00, 5/4 on X0j, Xi0
    o=P.copy(); k=slice(2,-2,4)
    f=lambda x,mm:{'f':(5*x)>>2,'n':(5*x+2)>>2,'a':x+(x>>2),'c':x+((x+2)>>2)}[mm]
    for j in range(1,4): s=slice(2+j,-2+j if j<2 else None,4); n=(P.shape[1]-4)//4
    n=(P.shape[1]-4)//4; ix=2+4*np.arange(n)
    for j in range(4):
        for i in range(4):
            if i and j: continue
            v=P[:,(ix+j)[:,None],ix+i]
            w=(25*v+8)>>4 if (i==0 and j==0 and m[0]=='2') else f(f(v,m[1]),m[1]) if i==0 and j==0 else f(v,m[1])
            o[:,(ix+j)[:,None],ix+i]=w
    return o
def D(P,ax,m):
    P=np.moveaxis(P,ax,0); o=P.copy(); n=len(P); x0,x1,x2,x3=(P[k:n-2:4][:(n-4)//4] for k in (2,3,4,5))
    h=lambda x,q:{'f':x>>1,'n':(x+1)>>1,'t':sh(x,1,'t')}[q]
    a,b=x0+x2,x0-x2; c,d=x1+h(x3,m[0]),h(x1,m[1])-x3
    for k,y in zip((2,3,4,5),(a-c,b-d,b+d,a+c)): o[k::4][:len(y)]=y
    return np.moveaxis(o,0,ax)
def run(c):
    zm,za,sm,dm,da,e2,e1=c
    n=len(A); DD=np.empty((n,12,12),np.int64)
    for i in range(16): DD[:,i//4::4,i%4::4]=A[:,:,:,i]
    Q=np.floor(HD*.16+.5).astype(np.int64)
    def lev(P):
        for a in za: P=Z(P,a,zm)
        for a in (2,1): P=Bf(P,a,'0')
        P=S2(P,sm)
        for a in da: P=D(P,a,dm)
        return P
    DD=sh(lev(DD*Q[:,None,None]),2,e2); P=H.astype(np.int64)*HD[:,None,None]; P[:,::4,::4]=DD
    k=np.arange(n); y=lev(P)[k,16+Y,16+X]
    y={'n':lambda:((128<<15)+sh(y,2,'n')+64)>>15,'f':lambda:((128<<15)+sh(y,2,'f')+64)>>15,'d':lambda:((128<<17)+y+256)>>17}[e1]()
    return c,int(((y>=N)!=UP).sum())
if __name__=='__main__':
    C=[(zm,za,sm,dm,da,e2,e1) for zm in ('nn','ff','nf','fn','nnx','ffx','aa','tt') for za in ((2,1),(1,2)) for sm in ('2n','1n','1f','1c','2f') for dm in ('nn','ff','fn','nf','tt') for da in ((2,1),(1,2)) for e2 in 'nf' for e1 in 'nd']
    print('tested',len(q),'bad base',len(w),'cands',len(C),flush=True)
    with Pool(9) as p: R=p.map(run,C,4)
    R.sort(key=lambda r:r[1])
    for r in R[:14]: print(r)
