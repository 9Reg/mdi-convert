"""Render track 2: near-decision cases of every judged page (edges left out): 3 x 3 macroblocks of DC / LP and 3 x 3 blocks of HP around each pixel within 4.5 units
(2^-15 pixel) of rfix.py's decision, class 0 DC only, 1 DC / LP only, 2 with HP, with the key's answer; /s/out/<out>.npz and .bin (int32 rows for rpass.c / rcell.c).
usage: rcases.py <out> <base>:<pg> ...   (Docker)"""
import sys; sys.path[:0]=['/p','/s']
import numpy as np, rbase, rfix as fx
from multiprocessing import Pool
def one(s):
    b,p=s.rsplit(':',1); d=rbase.load(b,int(p)); h=int(d['hdr']); y=fx.rnd(d['A'],d['HPP'],h)+64; fr=y/32768; n=np.round(fr); t=y-n*32768
    H_,W_=d['key'].shape; m=d['nine']&d['grey']&~np.isnan(d['key']); m[:16]=m[-16:]=False; m[:,:16]=m[:,-16:]=False; sel=m&(abs(t)<4.5)&(n>0)&(n<256); up=d['key']>=n; ok=(d['key']==n)|(d['key']==n-1); seen={}
    for yy,xx in np.argwhere(sel&ok):
        by,bx=yy//16,xx//16; a=d['A'][by-1:by+2,bx-1:bx+2]; qy,qx=yy//4*4,xx//4*4; H=d['HPP'][qy-4:qy+8,qx-4:qx+8]
        k=(a.tobytes(),H.tobytes(),yy%16,xx%16); bad=bool(up[yy,xx])!=(t[yy,xx]>=0)
        c=0 if not a[:,:,1:].any() and not H.any() else 1 if not H.any() else 3 if not a[:,:,1:].any() and np.ptp(a[:,:,0])==0 else 2
        seen[k]=(a,H,yy%16,xx%16,n[yy,xx],up[yy,xx],h,t[yy,xx],bad,c)
    v=list(seen.values()); print(d['name'],hex(h),len(v),'bad',sum(x[8] for x in v),'class n',[sum(x[9]==c for x in v) for c in range(4)],'bad',[sum(x[9]==c and x[8] for x in v) for c in range(4)],flush=True)
    return v
if __name__=='__main__':
    with Pool(6) as p: R=p.map(one,sys.argv[2:],1)
    out=[]; G=[]
    for s,v in zip(sys.argv[2:],R): out+=v; G+=[s]*len(v)
    np.savez('/s/out/%s.npz'%sys.argv[1],A=np.array([o[0] for o in out]),H=np.array([o[1] for o in out]),**{k:np.array([o[j] for o in out]) for j,k in zip(range(2,10),('y','x','n','up','hdr','t','bad','cls'))},pg=np.array(G))
    z = dict(np.load('/s/out/%s.npz' % sys.argv[1])); n = len(z['y']); pgs = sorted(set(z['pg'])); pi = np.array([pgs.index(p) for p in z['pg']])
    hd = np.stack([z['cls'], z['bad'], z['y'], z['x'], z['n'], z['up'], z['hdr'], np.round(z['t'] * 1000), pi], 1).astype(np.int32)
    np.concatenate([hd, z['A'].reshape(n, -1).astype(np.int32), z['H'].reshape(n, -1).astype(np.int32)], 1).tofile('/s/out/%s.bin' % sys.argv[1])
