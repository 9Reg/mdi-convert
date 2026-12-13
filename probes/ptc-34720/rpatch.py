"""Render track 1: cuts 3 x 3 MB coefficient patches around the pixels within 4.5 units (2^-15 pixel) of the rounding decision of rfix.py: one case per
distinct patch, with the key's answer; input of rround*.py. usage: rpatch.py <out> <base>:<pg> ... (Docker; writes /s/out/<out>.npz; patA = sample-mdi-34720-5 p0,2-9)"""
import sys; sys.path[:0]=['/p','/s']
import numpy as np, rbase, rfix as fx
out=[]
for s in sys.argv[2:]:
    b,p=s.rsplit(':',1); d=rbase.load(b,int(p)); h=int(d['hdr']); y=fx.rnd(d['A'],d['HPP'],h)+64; fr=y/32768; n=np.round(fr); t=y-n*32768
    sel=d['mask']&(abs(t)<4.5)&(n>0)&(n<256); up=d['key']>=n
    seen={}
    for yy,xx in np.argwhere(sel):
        by,bx=yy//16,xx//16; a=d['A'][by-1:by+2,bx-1:bx+2]; hp=d['HPP'][16*by-16:16*by+32,16*bx-16:16*bx+32]
        k=(a.tobytes(),hp.tobytes(),yy%16,xx%16); bad=bool(up[yy,xx])!=(t[yy,xx]>=0)
        seen[k]=(a,hp,yy%16,xx%16,n[yy,xx],up[yy,xx],h,t[yy,xx],bad)
    out+=list(seen.values()); print(s,len(seen),sum(v[8] for v in seen.values()))
np.savez('/s/out/%s.npz'%sys.argv[1],A=np.array([o[0] for o in out]),H=np.array([o[1] for o in out]),y=[o[2] for o in out],x=[o[3] for o in out],n=[o[4] for o in out],up=[o[5] for o in out],hdr=[o[6] for o in out],t=[o[7] for o in out],bad=[o[8] for o in out])
