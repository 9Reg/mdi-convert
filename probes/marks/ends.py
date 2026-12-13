"""Ends of every packet array under a table set: X, Y, pressure; numbers only"""
import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from ink import *; from isf import *
def run(d,n,T):
    p=0;e=len(d)*8; hist={}
    for _ in range(n):
        q=0
        while p<e and d[p>>3]>>(7-(p&7))&1: p+=1;q+=1
        if q>=len(T): return None,hist
        hist[q]=hist.get(q,0)+1; p+=1+T[q]
    return (p+7)//8 if p<=e else None,hist
if __name__=='__main__':
    T2=[0,1,1,1,2,4,8,14]
    for f in sys.argv[1:]:
        for r,b in strokes(nodes(blob(open(f,'rb').read())[2]['InkStream'])[1]):
            for s in parse(b)['strokes']:
                w=s['raw'];o=0;L=[]
                for k in range(3):
                    a=w[o]; e,h=run(w[o+1:],s['n'],T2); L.append(('%02x'%a,len(w)-o-1,e,h))
                    if a!=0x82 or e is None: break
                    o+=1+e
                print(s['n'],len(w),L, w[o:o+12].hex())
