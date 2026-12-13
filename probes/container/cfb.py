import struct,glob,collections,zlib
import os; R=os.environ['MEDIA']
F=sorted(glob.glob(R+'/*.mdi'))+sorted(glob.glob(R+'/wild/**/*.mdi',recursive=True))
C=collections.Counter
def look(c,st,tag):
    u16=lambda o:struct.unpack_from('<H',c,o)[0]; u32=lambda o:struct.unpack_from('<I',c,o)[0]
    st['files']+=1; n=len(c)
    for nm,v in (('sig',c[:8].hex()),('clsid0',c[8:24]==bytes(16)),('minor',hex(u16(24))),('major',u16(26)),('bo',hex(u16(28))),('ss',u16(30)),('ms',u16(32)),('resv0',c[34:40]==bytes(6)),('ndir',u32(40)),('nfat',u32(44)),('txn',u32(52)),('cut',u32(56)),('minifat0',hex(u32(60)) if u32(60)>0xfffffffa else 'sector'),('nminifat',u32(64)),('difat0',hex(u32(68))),('ndifat',u32(72))): st[('H '+nm,v)]+=1
    ss=1<<u16(30); st['size mod sector %d'%(n%ss)]+=1
    nsec=(n-1)//ss  # sectors after header, incl partial
    full=n//ss-1
    dif=list(struct.unpack_from('<109I',c,76)); nf=u32(44)
    st['difat rest free']+=all(x==0xffffffff for x in dif[nf:]); st['dif used regular']+=all(x<=full-1 for x in dif[:nf])
    fat=[]
    for s in dif[:nf]: fat+=struct.unpack_from('<%dI'%(ss//4),c,(s+1)*ss)
    st['FATSECT marks ok']+=all(fat[s]==0xfffffffd for s in dif[:nf])
    used=set(dif[:nf]); cross=0
    def chain(s,t):
        nonlocal cross
        o=[];seen=set()
        while s!=0xfffffffe:
            if s>=len(t) or s in seen: st['BAD chain']+=1; break
            seen.add(s)
            if t is fat:
                if s in used: cross+=1
                used.add(s)
            o.append(s); s=t[s]
        return o
    sec=lambda l:b''.join(c[(x+1)*ss:(x+2)*ss] for x in l)
    dl=chain(u32(48),fat); D=sec(dl); st[('dir sectors',len(dl))]+=1
    E=[D[j:j+128] for j in range(0,len(D),128)]
    r=E[0]; st[('root type',r[66])]+=1; st['root name ok']+= r[:22]=='Root Entry\0'.encode('utf-16le') and struct.unpack_from('<H',r,64)[0]==22
    ml=[]; mf=()
    if u32(64):
        x=chain(u32(60),fat); st['nminifat matches']+= len(x)==u32(64); mf=struct.unpack('<%dI'%(len(x)*ss//4),sec(x))
    rs,rz=struct.unpack_from('<IQ',r,116)
    if rz or rs<0xfffffffa: ml=chain(rs,fat); M=sec(ml); st['ministream chain*ss>=size']+=len(M)>=rz; st['rz mod 64 %d'%(rz%64)]+=1
    else: M=b''; st['no ministream']+=1
    # walk tree
    def tree(i,d):
        if i==0xffffffff: return
        if i>=len(E): st['BAD id']+=1; return
        e=E[i]; l,rr,ch=struct.unpack_from('<III',e,68); ents.append((i,d)); tree(l,d); tree(rr,d)
        if e[66]==1: tree(ch,d+1)
    ents=[]; l,rr,ch=struct.unpack_from('<III',r,68); st['root sib none']+=(l,rr)==(0xffffffff,)*2; tree(ch,1)
    types=C(e[66] for e in E); st[('entries alloc',sum(v for k,v in types.items() if k))]+=1
    st['tree covers all']+= len(ents)==sum(1 for e in E[1:] if e[66]); st[('depth',max([d for _,d in ents],default=0))]+=1
    info=[]
    for i,d in ents:
        e=E[i]; s,z=struct.unpack_from('<IQ',e,116); hi=struct.unpack_from('<I',e,124)[0]; st['hi nonzero']+=hi!=0; st[('type',e[66])]+=1
        nl=struct.unpack_from('<H',e,64)[0]; st['name ok']+= nl%2==0 and 2<=nl<=64
        if e[66]==2:
            z&=0xffffffff; mini=z<u32(56)
            if z==0: st['empty stream, start '+hex(s)]+=1; b=b''
            else:
                cl=chain(s,mf if mini else fat); w=64 if mini else ss
                st['chain sectors == ceil(size)']+= len(cl)==-(-z//w); st['chain sectors != ceil(size)']+= len(cl)!=-(-z//w); b=(b''.join(M[x*64:(x+1)*64] for x in cl) if mini else sec(cl))[:z]
            st['stream mini' if mini else 'stream big']+=1; mx[tag]=max(mx.get(tag,0),z); info.append((i,d,nl,z,b))
    st['cross-linked']+=cross
    return info,E
mx={}
for tg in (37680,37686):
    st=C(); names=C(); sizes=C(); blob=C(); dic=0; nm=C()
    for f in F:
        m=open(f,'rb').read(); o=struct.unpack_from('<I',m,4)[0]; pg=0
        while o:
            k=struct.unpack_from('<H',m,o)[0]
            for i in range(k):
                t,ty,cn,v=struct.unpack_from('<HHII',m,o+2+12*i)
                if t==tg:
                    b=m[v:v+cn]
                    if tg==37686: b=zlib.decompress(b[20:])
                    else: st[('page idx',pg)]+=1
                    sizes[len(b)]+=1
                    try:
                        info,E=look(b,st,tg)
                        st[('n streams',len(info))]+=1
                        for x in info:
                            nm[(x[1],x[2],'DICT' if x[4][:6]==b'\x96\0DICT' else 'contains' if b'DICT' in x[4] else '')]+=1
                        if tg==37686: st['InkStream']+=sum(E[x[0]][:20]=='InkStream\0'.encode('utf-16le') for x in info)
                    except Exception as e: st['EXC '+type(e).__name__+str(e.__traceback__.tb_next and e.__traceback__.tb_next.tb_lineno)]+=1
            o=struct.unpack_from('<I',m,o+2+12*k)[0]; pg+=1
    print('=====',tg,'sizes',sorted(sizes.items())[:8],'...',max(sizes)); 
    for k in sorted(st,key=str): print('  ',k,st[k])
    print('  (depth, name bytes, dict)',dict(nm)); print('  max stream',mx)
