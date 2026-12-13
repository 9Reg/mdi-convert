import struct,glob,collections,os
import os; R=os.environ['MEDIA']
F=sorted(glob.glob(R+'/*.mdi'))+sorted(glob.glob(R+'/wild/**/*.mdi',recursive=True))
C=collections.Counter; types=C(); over=C(); dup=0; pages=0; sizes=collections.defaultdict(set); ext=C(); odd=C(); unal=0; mxe=0
dims=collections.defaultdict(list)
SZ={1:1,2:1,3:2,4:4,5:8,6:1,7:1,8:2,9:4,10:8,11:4,12:8}
tot=[]
gap=C()
for fi,f in enumerate(F):
    m=open(f,'rb').read(); n=len(m); o=struct.unpack_from('<I',m,4)[0]; iv=[(0,8,'hdr')]; prev=0; seen=set(); px=0; np=0; nexts=C()
    if m[:4]!=b'EP*\0': odd['magic']+=1; continue
    while o:
        if o in seen or o+6>n: odd['chain']+=1; break
        seen.add(o); odd['inc' if o>prev else 'notinc']+=1; prev=o
        k=struct.unpack_from('<H',m,o)[0]; mxe=max(mxe,k); iv.append((o,o+6+12*k,'ifd')); T={}; last=-1
        for i in range(k):
            t,ty,c,v=struct.unpack_from('<HHII',m,o+2+12*i)
            if t in T: dup+=1
            odd['sorted' if t>last else 'unsorted']+=1; last=t
            sz=SZ.get(ty,0)*c; types[(t,ty,c if t not in(272,305,306,315,37677,37678,37679,37680,37681,37686) else 'n','in' if sz<=4 else 'out')]+=1
            T[t]=(ty,c,v,o+10+12*i,sz)
            if sz<=4 and t in (258,259,256,257): 
                if ty==3 and c==1 and v>>16: odd['upper bytes nonzero']+=1
            if sz>4:
                iv.append((v,v+sz,'val%d'%t)); odd['val before ifd' if v+sz<=o else 'val after ifd']+=1; odd['val in file' if v+sz<=n else 'val OUT']+=1
                if v&1: unal+=1
        g=lambda t:(struct.unpack_from('<H' if T[t][0]==3 else '<I',m,T[t][3])[0])
        so,sl=g(273),g(279); iv.append((so,so+sl,'strip')); odd['strip before ifd' if so+sl<=o else 'strip after']+=1
        W,H,cc=g(256),g(257),g(259); px+=W*H; np+=1; pages+=1
        x=struct.unpack_from('<II',m,T[282][2]); y=struct.unpack_from('<II',m,T[283][2])
        dims[cc].append((W,H,x[0],x[1],sl)); odd['xy same' if x==y else 'xy differ']+=1
        o=struct.unpack_from('<I',m,o+2+12*k)[0]
    tot.append((np,px,n))
    iv.sort(); e=0; en=''
    for a,b,nm in iv:
        if a<e: over[(en,nm)]+=1
        elif a>e: gap[a-e if a-e<8 else '>=8 before '+nm]+=1
        if b>e: e,en=b,nm
    if e<n: gap['tail %d'%(n-e) if n-e<8 else 'tail>=8']+=1
print(len(F),'files',pages,'pages','dups',dup,'max entries',mxe,'unaligned outside values',unal)
print(dict(odd)); print('overlaps',dict(over)); print('gaps',dict(gap))
for k in sorted(types,key=str): print(k,types[k])
print('max pages/px/bytes per file',max(t[0] for t in tot),max(t[1] for t in tot),max(t[2] for t in tot))
for cc,d in dims.items():
    print(cc,len(d),'W',min(x[0] for x in d),max(x[0] for x in d),'H',min(x[1] for x in d),max(x[1] for x in d),'dpi',sorted(set((x[2],x[3]) for x in d)))
print('W<1000:',[x[:4] for x in dims[34720] if x[0]<2177])
# pixel expansion: px / strip bytes
print('max px/stripbyte',{cc:max(x[0]*x[1]/x[4] for x in d) for cc,d in dims.items()})
