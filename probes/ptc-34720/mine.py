# all DC-only streams, all media, by (header, comp, count): length test by max kr (coder.P)
import sys,glob,struct,os; sys.path.insert(0,sys.argv[1])
import coder
from collections import Counter,defaultdict
from mdiwalk import pages
from tiles import bands,tiles
from simple import subs
R=defaultdict(Counter)
import pickle
S=Counter()
for p in sorted(glob.glob(sys.argv[2]+'/*.mdi')):
  for pg in pages(p):
    for o,l in pg['strips'][:1]:
      d=pg['data'][o:o+l]
      if d[:8]!=b'PTC+MSHM': continue
      h=struct.unpack_from('<I',d,48)[0]; H,W=struct.unpack_from('<II',d,60); tw=struct.unpack_from('<H',d,84)[0]
      for bi,b in enumerate(bands(d)):
        T=[t for t in tiles(b) if not isinstance(t,tuple)]
        for ti,t in enumerate(T):
          s=subs(t)
          if not s: continue
          for ci,(c,x) in enumerate(s):
            if c in (8,16) and c==(tw//16>>(1 if ci else 0)): S[(h,tw,ci,c,x)]+=1
pickle.dump(S,open('dconly.pkl','wb'))
for (h,tw,ci,c,x),n in S.items():
    tr=[]
    try: v,_=coder.decode(x,c,coder.P,tr); e=coder.LASTP
    except ValueError: R[(hex(h),tw,ci,c)]['err']+=1; continue
    mk=max(t[3]>>3 for t in tr)
    k1=max([t[3]>>3 for t in tr if t[0]>0] or [0])
    pad=len(x)*8-e
    good= 0<=pad<8 and not any((x[i>>3]>>(7-(i&7)))&1 for i in range(e,len(x)*8))
    R[(hex(h),tw,ci,c)][(k1,good)]+=1
for k in sorted(R): print(k,sorted(R[k].items(),key=str))
