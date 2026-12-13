import sys,os,itertools,random
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
from tiles import bands,tiles
from simple import subs
import rlgr
S=[]
for pg in pages('/m/reference-34718-1.mdi'):
    if pg['index']!=0: continue
    o,l=pg['strips'][0]; d=pg['data'][o:o+l]
    for b in bands(d):
        for t in tiles(b):
            for ci,(c,data) in enumerate(subs(t)):
                if 0<c<=64: S.append((ci,c,data))
random.seed(1); S=random.sample(S,500)
def score():
    ok=0
    for ci,c,data in S:
        try: v,u=rlgr.rlgr1(data,c)
        except Exception: continue
        if 0<=len(data)*8-u<8: ok+=1
    return ok
res=[]
for LS,k0,kr0,KRDN,KRUP in itertools.product([2,3,4],[0,1,2],[0,1,2],[1,2],[1,2]):
  for UP,DN,UQ,DQ in itertools.product([2,3,4,6,8],[4,5,6,8],[2,3,4],[2,3,4]):
    rlgr.P.update(LS=LS,k0=k0,kr0=kr0,KRDN=KRDN,KRUPMIN=KRUP,UP=UP,DN=DN,UQ=UQ,DQ=DQ)
    res.append((score(),dict(rlgr.P)))
res.sort(key=lambda r:-r[0])
for r in res[:10]: print(r)
