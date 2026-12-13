import sys,os,itertools,random
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
from tiles import bands,tiles
from simple import subs
import rlgr
from score import ok
S=[]
for pg in pages('/m/reference-34718-1.mdi'):
    if pg['index']!=0: continue
    o,l=pg['strips'][0]; d=pg['data'][o:o+l]
    for b in bands(d):
        for t in tiles(b):
            for ci,(c,data) in enumerate(subs(t)):
                if 0<c<=int(sys.argv[1]): S.append((ci,c,data))
random.seed(1); S=random.sample(S,min(len(S),int(sys.argv[2])))
print('default', sum(ok(d,c) for ci,c,d in S), len(S))
res=[]
for LS,k0,kr0 in itertools.product([2,3,4],[0,1,2],[0,1,2]):
  for UP,DN,UQ,DQ in itertools.product([2,3,4,6,8],[4,5,6,8],[2,3,4],[2,3,4]):
    rlgr.P.update(LS=LS,k0=k0,kr0=kr0,UP=UP,DN=DN,UQ=UQ,DQ=DQ)
    res.append((sum(ok(d,c) for ci,c,d in S),dict(rlgr.P)))
res.sort(key=lambda r:-r[0])
for r in res[:6]: print(r)
