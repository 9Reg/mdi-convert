"""step 7: opens a BPGR line stream by its raw bits. For each plane, where the refinement bits of the true line x (or y steps) stand in the stream, as the longest common run of bits; then the search of the
coder's numbers on the top plane of the three x streams. usage: python3 -I -B bpgr_lcs.py <file.mdi> <folder of pos0..2.pkl (blct_dp.py)>   numbers only"""
import sys,os,pickle
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from bpgr_dec import pages,posi
def bits(d): return [(c>>(7-i))&1 for c in d for i in range(8)]
def lcs(a,b):
    best=(0,0,0); prev=[0]*(len(b)+1)
    for i,x in enumerate(a):
        cur=[0]*(len(b)+1)
        for j,y in enumerate(b):
            if x is not None and x==y:
                cur[j+1]=prev[j]+1
                if cur[j+1]>best[0]: best=(cur[j+1],i+1,j+1)
        prev=cur
    return best
def x1(sb,n,kp,L,Up,Dn,Uq):
    out=[];i=pos=0
    while i<n and pos<len(sb)-20:
        k=kp//L
        if not sb[pos]: pos+=1; i+=1<<k; kp+=Up if k else Uq
        else:
            pos+=2; r=0
            for _ in range(min(k,16)): r=2*r+sb[pos]; pos+=1
            i+=r; out.append(i); i+=1; kp=max(0,kp-(Dn if k else 0))
    return out
m=open(sys.argv[1],'rb').read(); CASES=[]
for pg,(o,l) in enumerate(pages(m)):
    s=m[o+24:o+l]; _,_,LB,S=posi(s[s.find(b'POSI'):]); pos,_,R,st=pickle.load(open(f'{sys.argv[2]}/pos{pg}.pkl','rb'))
    P=[pos[k] if pos[k] and not(pg==0 and 250<=k<=412) else None for k in st]            # the ambiguous block left out
    for name,v,(B,n,d) in (('x absolute',[p and p[0] for p in P[1:]],S[2]),('x steps',[a and b and b[0]-a[0] for a,b in zip(P,P[1:])],S[2]),('x right edge',[p and p[0]+p[2] for p in P[1:]],S[2]),('y steps',[a and b and b[1]-a[1] for a,b in zip(P,P[1:])],S[3])):
        sb=bits(d); out=[]
        for b in range(B):
            r=[None if x is None else (abs(x)>>b)&1 for x in v if x is None or abs(x)>>(b+1)]
            if len(r)>=20: q=lcs(r,sb); out.append((b,len(r),q[0],(q[2]-q[1])%8))
        print('page',pg,name,'(plane, refinement bits, longest run found, start mod 8):',out)
    B,n,d=S[2]; CASES.append((bits(d),n,[i for i,p in enumerate(P[1:]) if p and p[0]>>(B-1)]))
res=[]
for L in (4,8,16):
  for Up in range(max(1,L//4),2*L+1):
    for Dn in range(max(1,L//4),int(2.5*L)+1):
      for Uq in range(1,2*L+1):
        for kp0 in range(2*L,3*L,max(1,L//4)):
          sc=0
          for sb,n,T in CASES:
            for a,b in zip(x1(sb,n,kp0,L,Up,Dn,Uq),T):
                if a!=b: break
                sc+=1
          res.append((sc,L,Up,Dn,Uq,kp0))
res.sort(reverse=True); print('top-plane ones found in order, of',sum(len(c[2]) for c in CASES),'; best of',len(res),'settings (score, L, Up, Dn, Uq, start):',res[:6])
