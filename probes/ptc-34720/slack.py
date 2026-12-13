import sys,os,struct
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
from tiles import bands,tiles
from simple import subs
from rlgr import rlgr1
rows=[]
for pg in pages('/m/reference-34718-1.mdi'):
    if pg['index']!=0: continue
    o,l=pg['strips'][0]; d=pg['data'][o:o+l]
    for bi,b in enumerate(bands(d)):
        for ti,t in enumerate(tiles(b)):
            for ci,(c,data) in enumerate(subs(t)):
                if c==0: continue
                try: v,used=rlgr1(data,c); rows.append((ci,c,len(data)*8,used,len(data)*8-used,max(abs(x) for x in v)))
                except Exception as e: rows.append((ci,c,len(data)*8,-1,None,None))
import collections
for ci in range(3):
    r=[x for x in rows if x[0]==ci and x[4] is not None]
    print('chan',ci,'n',len(r))
    for lo,hi in [(1,16),(17,64),(65,256),(257,1024),(1025,4096)]:
        rr=[x for x in r if lo<=x[1]<=hi]
        if rr: print('  count %d-%d: n=%d slack median %s  min %s max %s; frac slack in [0,8): %.2f; maxabs median %s'%(lo,hi,len(rr),sorted(x[4] for x in rr)[len(rr)//2],min(x[4] for x in rr),max(x[4] for x in rr),sum(0<=x[4]<8 for x in rr)/len(rr),sorted(x[5] for x in rr)[len(rr)//2]))
