"""Decode the packet arrays of an ISF stroke: Huffman-coded second differences, one algorithm byte before each array (10 iiiiii, i = table).
BITS: bits after the run of ones and its zero, sign in the last bit (tables: S61; 2 and 3 were first found from the data, NOTES)."""
import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from isf import Bad
BITS=[[0,1,2,4,6,8,12,16,24,32],[0,1,1,2,4,8,12,16,24,32],[0,1,1,1,2,4,8,14,22,32],[0,2,2,3,5,8,12,16,24,32],
      [0,3,4,5,8,12,16,24,32],[0,4,6,8,12,16,24,32],[0,6,8,12,16,24,32],[0,7,8,12,16,24,32]]
def bases(T):
    o=[0];b=1
    for t in T[1:]: o.append(b); b+=1<<(t-1)
    return o
BASE=[bases(T) for T in BITS]; LIM=1<<31
def array(d,n,algo):
    """-> values (second differences undone), bytes used (algorithm byte not counted), longest run of ones, last byte's spare bits"""
    if algo>>6!=2 or algo&63>=len(BITS): raise Bad('algorithm %02x'%algo)
    if n>len(d)*8: raise Bad('more points than bits')
    T=BITS[algo&63]; B=BASE[algo&63]; e=len(d)*8; p=0; r=[]; x=dl=top=0
    for _ in range(n):
        q=0
        while p<e and d[p>>3]>>(7-(p&7))&1: p+=1;q+=1
        p+=1
        if q>=len(T): raise Bad('longer prefix than the table %d'%(algo&63))
        if p+T[q]>e: raise Bad('array past the stroke')
        top=max(top,q); v=0
        if q:
            for _ in range(T[q]): v=v*2+(d[p>>3]>>(7-(p&7))&1); p+=1
            m=(v>>1)+B[q]; dl+=-m if v&1 else m
        x+=dl
        if abs(x)>=LIM: raise Bad('value over 31 bits')
        r.append(x)
    return r,(p+7)//8,top,d[p>>3]&((1<<(8-(p&7)))-1) if p&7 else 0
def points(st,ndesc):
    """-> arrays X, Y and one per further property; raises unless the last one ends on the stroke's last byte. algos, spares in st"""
    w=st['raw'];o=0;A=[]; st['algos']=[]; st['top']=[]; st['spare']=0
    for k in range(2+ndesc):
        if o>=len(w): raise Bad('array %d missing'%k)
        a,u,t,sp=array(w[o+1:],st['n'],w[o]); A.append(a); st['algos'].append(w[o]); st['top'].append(t); st['spare']|=sp; o+=1+u
    if o!=len(w): raise Bad('%d bytes after the arrays'%(len(w)-o))
    return A
