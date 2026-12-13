import sys, os; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pages,struct,zlib
from collections import Counter,defaultdict
C=Counter(); Px=defaultdict(set); L=open(sys.argv[2]).read().split('\n')
def K(*a): C[a]+=1; Px[a].add((fi,pi))
cl=lambda c:'black' if c==0 else 'white' if c==0xffffff else 'other'
for fi,pi,t,h,z in pages.load(sys.argv[1]):
    e=zlib.decompress(z);p=0;tc=0;bk=0xffffff;st=[];o={};b=None;hist=[];pua=Counter();npua=0;faces=set();fo={};cur=None;codes=set();rp=13
    while p<len(e):
        ty,sz=struct.unpack_from('<II',e,p); r=e[p:p+sz]; p+=sz; u=struct.unpack_from('<%dI'%(min(sz,124)//4),r)
        if ty==24: tc=u[2]&0xffffff
        elif ty==25: bk=u[2]&0xffffff
        elif ty==33: st.append((tc,bk,b,cur))
        elif ty==34: tc,bk,b,cur=st.pop()
        elif ty==93: o[u[2]]=sum(bin(x).count('1') for x in r[u[6]:u[6]+32:4])
        elif ty==39: o[u[2]]=None
        elif ty==40: o.pop(u[2],None)
        elif ty==37:
            if u[2] in o: b=o[u[2]]
            elif u[2] in fo: cur=fo[u[2]]
            elif u[2]&0x80000000 and u[2]&15<6: b=None
        elif ty==82: fo[u[2]]=hash(r[40:104])
        elif ty in (43,86) and b is not None: K('mono use',{43:'RECTANGLE',86:'POLYGON16'}[ty],'ones',b,'text',cl(tc),'bk',cl(bk))
        elif ty==84 and u[11] and not u[13]&16:
            cu=struct.unpack_from('<%dH'%u[11],r,u[12])
            for c in cu:
                if 0xf020<=c<=0xf0ff: pua[c-0xf000]+=1; npua+=1; codes.add((cur,c))
        hist.append((ty,u[10] if ty in (76,77) else u[17] if ty==81 else None))
    inv=[i for i,x in enumerate(hist) if x==(81,0x660046)]
    if inv: print('between the XORs:',[x[0] for x in hist[inv[0]:inv[-1]+1]][:40])
    if npua>200 and 37679 in t:
        d=open(L[fi],'rb').read(); a,n=t[37679]; tx=d[a+6:a+n].decode('cp1252','replace')
        T=Counter(ord(c) for c in tx if c.isalnum() and ord(c)<128); Q=Counter({c:n for c,n in pua.items() if chr(c).isalnum() and c<128})
        s=sum((T&Q).values())/max(1,sum(T.values())); K('PUA low byte against 37679: shared share of its letters, tenths',int(s*10))
    elif npua: K('PUA page, few codes or no 37679')
    if npua:
        K('PUA page: share of codes in A-Za-z0-9 and space, tenths',int(10*sum(n for c,n in pua.items() if chr(c).isalnum() and c<128 or c==32)/npua))
for a in sorted(C,key=str): print(C[a],len(Px[a]),len({x[0] for x in Px[a]}),'|',*a)
