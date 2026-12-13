import sys,os,struct
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
from tiles import bands,tiles
from simple import subs
from rlgr import rlgr1
p=sys.argv[1]; idx=int(sys.argv[2])
import collections
st=collections.Counter(); ex=[]
for pg in pages(p):
    if pg['index']!=idx: continue
    o,l=pg['strips'][0]; d=pg['data'][o:o+l]
    for bi,b in enumerate(bands(d)):
        for ti,t in enumerate(tiles(b)):
            for ci,(c,data) in enumerate(subs(t)):
                if c==0: continue
                try: v,used=rlgr1(data,c); slack=len(data)*8-used
                except Exception as e: st[(ci,'err')]+=1; continue
                st[(ci, 'ok' if 0<=slack<8 else ('short' if slack>=8 else 'over'))]+=1
                if len(ex)<6 and ci==0 and bi==40: ex.append((bi,ti,c,len(data),used,v[:24]))
print(sorted(st.items()))
for e in ex: print(e)
