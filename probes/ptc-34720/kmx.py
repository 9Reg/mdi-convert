import sys; sys.path.insert(0,'.')
from ptcdec import *
from multiprocessing import Pool
def job(p):
    L={(c,m,x) for h,ci,kd,m,c,x in walk(p)}
    R=[0]*5
    V=[dict(C),dict(C,kmax=1000),dict(C,kp0=9),dict(C,kp0=10),dict(C,kmax=176)]
    diff=0
    for c,m,x in L:
        if c-16*m<1500 and c<1500: 
            for i in (2,3):
                R[i]+=not passes(x,c,m,V[i])
            continue
        for i,v in enumerate(V): R[i]+=not passes(x,c,m,v)
    return p.split('/')[-1],len(L),R
if __name__=='__main__':
    with Pool(8) as P:
        for r in P.imap_unordered(job,sys.argv[1:]): print(*r,flush=True)
