"""Render track 1: where the key's rounding decision flips against rfix.py: share rounded up by distance to the decision. usage: rcur.py <base>:<pg> ... (Docker)"""
import sys; sys.path[:0]=['/p','/s']
import numpy as np, rbase, rfix as fx
from scipy.ndimage import maximum_filter
T=[];U=[];HN=[];PH=[];Q=[]
for s in sys.argv[1:]:
    b,p=s.rsplit(':',1); d=rbase.load(b,int(p)); h=int(d['hdr']); y=fx.rnd(d['A'],d['HPP'],h)+64; fr=y/32768; n=np.round(fr); t=y-n*32768
    sel=d['mask']&(abs(t)<8)&(n>0)&(n<256); up=d['key']>=n; ok=(d['key']==n)|(d['key']==n-1)
    if (sel&~ok).any(): print('odd',(sel&~ok).sum())
    hp=(d['HPP']!=0); nb=maximum_filter(hp.reshape(d['Hp']//4,4,-1,4).any((1,3)),3); hn=np.repeat(np.repeat(nb,4,0),4,1)
    T.append(t[sel]);U.append(up[sel]);HN.append(hn[sel]); ys,xs=np.nonzero(sel); PH.append(np.stack([ys%16,xs%16],1)); Q.append(n[sel])
T,U,HN=map(np.concatenate,(T,U,HN)); PH=np.concatenate(PH)
for nm,g in (('all',T==T),('no HP',~HN),('HP',HN)):
    print(nm,g.sum(),[(round(float(l),1),int(((T>=l)&(T<l+.5)&g).sum()),round(float(U[(T>=l)&(T<l+.5)&g].mean()),2)) for l in np.arange(-5,5,.5) if ((T>=l)&(T<l+.5)&g).any()])
bad=(U!=(T>=0)); 
print('bad phases mod4',np.bincount(PH[bad,0]%4,minlength=4),np.bincount(PH[bad,1]%4,minlength=4))
print('bad phases mod16',np.bincount(PH[bad,0],minlength=16),np.bincount(PH[bad,1],minlength=16))
