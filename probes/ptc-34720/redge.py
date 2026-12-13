"""Render track 1: plane edges: pad every level with a mirrored block (odd coefficients negated) or zeros; misses per edge. usage: redge.py <base>:<pg> ... (Docker)"""
import sys; sys.path[:0]=['/p','/s']
import numpy as np, rbase
def pad(P,mode):
    for ax in (0,1):
        P=np.moveaxis(P,ax,0); a,b=P[:4].copy(),P[-4:].copy()
        if mode=='mirror': a[1::2]*=-1; b[1::2]*=-1
        elif mode=='zero': a[:]=0;b[:]=0
        elif mode=='same': pass
        P=np.moveaxis(np.concatenate([a,P,b]),0,ax)
    return P
def level(P,mode):
    P=pad(P.astype(float),mode)
    for ax in (1,0): P=f1(P,ax)
    return P[4:-4,4:-4]/64
def f1(P,ax):
    P=np.moveaxis(P,ax,0); c0,c1,c2,c3=(P[k::4] for k in range(4)); uo,wo,ue,we=c1+c3/2,c3-c1/2,c0,c2
    U=(ue+uo)[1:]; Vv=(ue-uo)[:-1]; T=(we+wo)[1:]; R_=(we-wo)[:-1]
    X0,X1,X2,X3=5*(U+Vv),2*(U-Vv),4*(T+R_),2*(T-R_); a,b=X0+X2,X0-X2; c,d=2*X1/2+X3/2,X1/2-X3
    c,d=2*X1+X3,X1-2*X3
    out=np.zeros(P.shape); n=len(P)
    for k,y in zip((2,3,4,5),(a-c,b-d,b+d,a+c)): out[k::4][:len(y)]=y
    return np.moveaxis(out,0,ax)
def render(A,HPP,h,mode):
    q=np.floor(h*.16+.5); nb,mw,_=A.shape; D=np.empty((4*nb,4*mw))
    for i in range(16): D[i//4::4,i%4::4]=A[:,:,i]
    D=level(D*q,mode); P=HPP.astype(float)*h; P[::4,::4]=D
    return 128+(level(P,mode)+64)/32768
if __name__=='__main__':
    for s in sys.argv[1:]:
        b,p=s.rsplit(':',1); d=rbase.load(b,int(p)); ok=d['nine']&d['grey']&~np.isnan(d['key']); H,W=d['H'],d['W']
        Hp,Wp=d['Hp'],d['Wp']; yy,xx=np.indices((Hp,Wp)); 
        tex=d['tex']
        for mode in ('mirror','zero'):
            x=render(d['A'],d['HPP'],int(d['hdr']),mode); pr=np.clip(np.floor(x),0,255)
            o=[]
            for nm,r in (('bottom',yy<16),('top16',(yy>=H-16)),('left',xx<16),('right16',xx>=W-16),('inner',d['mask'])):
                q=ok&r&tex if nm!='inner' else r; e=abs(pr-d['key'])[q]
                o.append('%s px %d exact %.3f%% max %d'%(nm,e.size,100*(e==0).mean() if e.size else 0,e.max(initial=0)))
            print(d['name'],'plane',(Hp,Wp),'image',(H,W),mode,' | '.join(o),flush=True)
