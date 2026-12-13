import sys,os
sys.path.insert(0,os.path.dirname(__file__))
from mdiwalk import pages
from tiles import bands,tiles
from simple import subs
import rlgr
seen=set(); n=0
for pg in pages('/m/reference-34718-1.mdi'):
    if pg['index']!=0: continue
    o,l=pg['strips'][0]; d=pg['data'][o:o+l]
    for b in bands(d):
        for t in tiles(b):
            for ci,(c,data) in enumerate(subs(t)):
                if not (0<c<=16): continue
                v,u=rlgr.rlgr1(data,c); sl=len(data)*8-u
                bits=''.join('{:08b}'.format(x) for x in data)
                key=(ci,c,bits)
                if key in seen: continue
                seen.add(key)
                tag='OK ' if 0<=sl<8 else 'BAD'
                if n<40 and (tag=='BAD' or n%3==0): print(tag,'ch',ci,'c',c,'slack',sl,bits.rstrip('0'),'->',v); n+=1
