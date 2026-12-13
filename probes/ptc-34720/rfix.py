"""Render track 1: page render in closed form with the exact scales (q = round(0.16 x header), HP step = header, units 2^-15 pixel, + 64 = the 1/256
rounding), real arithmetic inside; prints misses (render high, render low) and how far they are from the decision. usage: rfix.py <base>:<pg> ... (Docker)"""
import sys; sys.path[:0]=['/p']
import numpy as np, rbase, rlap
B=rlap.B*1.0; M=rlap.M
def rnd(A,P,hdr,half=64,qs=.16,r=np.round):
    q=r(hdr*qs); nb,mw,_=A.shape; D=np.empty((4*nb,4*mw))
    for i in range(16): D[i//4::4,i%4::4]=A[:,:,i]
    D=rlap.level(D*q,B,M)*1.5625
    P=P.astype(float)*hdr; P[::4,::4]=D
    y=rlap.level(P,B,M)*1.5625          # units 2^-15 px
    return 128*32768+y
if __name__=='__main__':
    for s in sys.argv[1:]:
        b,p=s.rsplit(':',1); d=rbase.load(b,int(p)); m=d['mask']; h=int(d['hdr'])
        y=rnd(d['A'],d['HPP'],h); out=[]
        for nm,yy in (('c64',y+64),('c0',y),('trunc q',rnd(d['A'],d['HPP'],h,r=np.floor)+64)):
            pr=np.clip(np.floor(yy/32768),0,255); e=(pr-d['key'])[m]; out.append((nm,int((e>0).sum()),int((e<0).sum())))
        yy=y+64; fr=yy/32768; e=np.where(m,np.clip(np.floor(fr),0,255)-d['key'],0); bad=e!=0; dist=np.abs(fr-np.round(fr))[bad]*32768
        near=lambda t:(m&(np.abs(fr-np.round(fr))*32768<t)&(fr>0.5)&(fr<255.5)).sum()
        print(d['name'],hex(h),'px',m.sum(),out,'dist of misses in 2^-15 px: max',dist.max(initial=0).round(2),'pixels within 1,2,4:',near(1),near(2),near(4),flush=True)
