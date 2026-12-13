# controls: each constant of ptcdec.C moved, distinct streams of the given files. usage: ctl.py <nth> <mdi> ...
import sys; sys.path.insert(0,'.')
from ptcdec import *
from multiprocessing import Pool
def job(a):
    name,c=a; ok=0
    for cnt,m,x in L: ok+=passes(x,cnt,m,c)
    return name,ok,len(L)
L=[]
for p in sys.argv[2:]: L+=sorted({(c,m,x) for h,ci,kd,m,c,x in walk(p)})
L=L[::int(sys.argv[1])]
if __name__=='__main__':
    V=[('rule',dict(C))]
    for k,v in C.items():
        for d in (-1,1)+((-16,16) if k=='kmax' else ())+((-8,8) if k=='krmax' else ()):
            V.append(('%s %d->%d'%(k,v,v+d),dict(C,**{k:v+d})))
    with Pool(8) as P:
        for r in P.imap(job,V): print(*r,flush=True)
