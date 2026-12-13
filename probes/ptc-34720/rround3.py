"""Render track 1: rround2.py's family on the cases with no HP in the 3 x 3 blocks around the pixel (level 2 and the DC path only). usage: rround3.py (Docker)"""
import sys; sys.argv=[sys.argv[0],'800']+sys.argv[1:]
exec(open('/p/rround2.py').read().split('\n',2)[2].split("def run(c)")[0])
# subset: no HP in the 3x3 blocks
A,H,Y,X,N,UP,HD,TT,BAD=[z[k] for k in('A','H','y','x','n','up','hdr','t','bad')]
near=np.array([H[i,16+4*(Y[i]//4)-4:16+4*(Y[i]//4)+8,16+4*(X[i]//4)-4:16+4*(X[i]//4)+8].any() for i in range(len(Y))])
s=np.flatnonzero(~near&(abs(TT)<3)); u=[]; seen=set()
for i in s:      # distinct D-plane patches
    k=(A[i].tobytes(),Y[i],X[i])
    if k not in seen: seen.add(k); u.append(i)
u=np.array(u); A,H,Y,X,N,UP,HD,TT,BAD=[v[u] for v in (A,H,Y,X,N,UP,HD,TT,BAD)]
def run(c):
    za,zm,ba,sm,da,dm,k2,e2,e1=c
    n=len(A); DD=np.empty((n,12,12),np.int64)
    for i in range(16): DD[:,i//4::4,i%4::4]=A[:,:,:,i]
    Q=np.floor(HD*.16+.5).astype(np.int64); DD=DD*Q[:,None,None]
    def lev(P,zz):
        if zz:
            for a in za: P=Z(P,a,zm)
        for a in (2,1): P=Bf(P,a,'0')
        P=S2(P,sm)
        for a in da: P=D(P,a,dm)
        return P
    DD=sh(lev(DD,1),k2,e2); P=np.zeros(H.shape,np.int64); P[:,::4,::4]=DD
    k=np.arange(n); y=lev(P,0)[k,16+Y,16+X]; f=17+2-k2
    g=f-15
    y={'n':lambda:((128<<15)+sh(y,g,'n')+64)>>15,'f':lambda:((128<<15)+sh(y,g,'f')+64)>>15,'d':lambda:((128<<f)+y+(1<<(f-9)))>>f}[e1]()
    return c,int(((y>=N)!=UP).sum())
if __name__=='__main__':
    C=[(za,zm,0,sm,da,dm,k2,e2,e1) for za in ((2,1),(1,2)) for zm in ('nn','ff','nf','fn','nnx','aa','tt') for sm in ('2n','1n','1f','1c','2f') for da in ((2,1),(1,2)) for dm in ('nn','ff','fn','nf','tt') for k2 in (0,1,2,3) for e2 in ('nft' if k2 else 'f') for e1 in 'nd']
    print('tested',len(u),'bad base',BAD.sum(),'cands',len(C),flush=True)
    with Pool(9) as p: R=p.map(run,C,4)
    R.sort(key=lambda r:r[1])
    for r in R[:10]: print(r)
    from collections import defaultdict
    for j in range(9):
        b=defaultdict(lambda:9**9)
        for c,s_ in R: b[c[j]]=min(b[c[j]],s_)
        print(j,dict(b))
