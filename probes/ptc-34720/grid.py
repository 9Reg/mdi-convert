import sys,os,struct,itertools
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
                if 0<c<=int(sys.argv[1]): S.append((ci,c,data))
print('samples',len(S))
res=[]
for UP,DN,UQ,DQ in itertools.product([2,3,4],[4,5,6,7],[2,3,4],[2,3,4]):
    rlgr.UP_GR,rlgr.DN_GR,rlgr.UQ_GR,rlgr.DQ_GR=UP,DN,UQ,DQ
    ok=0; lastnz=0
    for ci,c,data in S:
        try: v,u=rlgr.rlgr1(data,c)
        except Exception: continue
        sl=len(data)*8-u
        if 0<=sl<8: ok+=1
        if v[-1]!=0: lastnz+=1
    res.append((ok,lastnz,UP,DN,UQ,DQ))
res.sort(reverse=True)
for r in res[:8]: print(r)
