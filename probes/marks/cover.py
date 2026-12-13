"""Byte map of one MDI: every range an IFD or a tag points at, and every range nothing points at. Numbers only."""
import struct,sys,collections
SZ={1:1,2:1,3:2,4:4,5:8,6:1,7:1,8:2,9:4,10:8,11:4,12:8,13:4}
def load(path):
    d=open(path,'rb').read(); seen=set(); ifds=[]; off=struct.unpack_from('<I',d,4)[0]
    R=[(0,8,'head')]
    while off and off not in seen and off+2<=len(d) and len(ifds)<10000:
        seen.add(off); n=struct.unpack_from('<H',d,off)[0]
        if n>500 or off+6+12*n>len(d): break
        T={}
        for i in range(n):
            t,ty,c,v=struct.unpack_from('<HHII',d,off+2+12*i); s=SZ.get(ty,1)*c
            p=off+10+12*i if s<=4 else v
            T[t]=(ty,c,p,s)
            if s>4: R.append((p,p+s,'p%d t%d'%(len(ifds),t)))
        R.append((off,off+6+12*n,'p%d ifd'%len(ifds)))
        def ints(t,T=T):
            if t not in T: return []
            ty,c,p,s=T[t]
            return list(struct.unpack_from('<%d%s'%(c,'H' if ty==3 else 'I'),d,p)) if p+s<=len(d) and ty in(3,4) else []
        for o,l in zip(ints(273),ints(279)): R.append((o,o+l,'p%d strip'%len(ifds)))
        ifds.append((off,T,ints)); off=struct.unpack_from('<I',d,off+2+12*n)[0]
    return d,ifds,R
def gaps(d,R):
    e=0;g=[]
    for a,b,_ in sorted(R):
        if a>e: g.append((e,a))
        e=max(e,b)
    if e<len(d): g.append((e,len(d)))
    return g
if __name__=='__main__':
    d,I,R=load(sys.argv[1])
    print(len(d),len(I))
    for i,(o,T,ints) in enumerate(I):
        print(i,o,{t:(ints(t) if t in(254,256,257,259,262,266,322) and len(ints(t))<3 else '%d/%d@%d'%(T[t][0],T[t][1],T[t][2])) for t in sorted(T)})
    for a,b in gaps(d,R): print('gap',a,b-a,d[a:a+16].hex())
    ov=sorted(R)
    for x,y in zip(ov,ov[1:]):
        if y[0]<x[1]: print('overlap',x,y)
