import sys, os; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pages,struct,zlib
from collections import Counter
A=Counter(); n=Counter(); files={}
for fi,pi,t,h,z in pages.load(sys.argv[1]):
    e=zlib.decompress(z);p=0; c=Counter()
    while p<len(e):
        ty,sz=struct.unpack_from('<II',e,p); c[ty]+=1; p+=sz
    f=h[3]; n[f]+=1; files.setdefault(fi,[]).append((pi,f,h[4]))
    feats=['t%d'%x for x in (37679,37681,37686) if x in t]+['r%d'%x for x in c]
    nrec=struct.unpack_from('<I',e,52)[0]; feats.append('nrec diff %d'%(nrec-sum(c.values())))
    feats.append('zlen hdr %d'%h[6]); feats.append('notext' if not(c[84] or c[108]) else 'text')
    feats.append('unaligned' if len(e)%4 else 'al')
    d=e[108:132]; feats.append('desc '+str(hash(d)%1000))
    for x in feats: A[x,f]+=1
    if f==1 or h[4]: print(fi,pi,'f4',f,'f5',h[4],'tags',[x for x in (37679,37681,37686) if x in t],'sizes',[t[x][1] for x in (37679,37681) if x in t],'recs',sum(c.values()),'img',c[81],c[123],c[77],'txt',c[84],c[108],'poly',c[86],'len',len(e))
for x in sorted({a for a,_ in A}): 
    a,b=A[x,1]/n[1],A[x,3]/n[3]
    if abs(a-b)>.6: print(x,A[x,1],A[x,3])
print(n)
for fi,v in files.items():
    if any(q[1]==1 or q[2] for q in v): print(fi,v)
