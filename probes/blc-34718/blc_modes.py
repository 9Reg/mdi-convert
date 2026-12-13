"""step 7: band modes, one-colour band bytes and the padding unit, over every BLC image (pages, RESI, PAGE, DICT). usage: blc_modes.py <blc> <dictstream> <test-media>; counts only"""
import struct,glob,collections,subprocess,sys,re
blc,dic,tm=sys.argv[1:4]; IM=[]
for f in sorted(glob.glob(tm+'/*.mdi')):
    m=open(f,'rb').read(); o=struct.unpack_from('<I',m,4)[0]
    while o:
        n=struct.unpack_from('<H',m,o)[0]; T={}
        for i in range(n):
            t,ty,c,v=struct.unpack_from('<HHII',m,o+2+12*i); T[t]=v if not(ty==3 and c==1) else v&0xffff
        if T.get(259)==34718:
            s=m[T[273]+24:T[273]+T[279]]
            if s[2:6]==b'BLCR': IM.append(('page',s))
            else:
                k=struct.unpack_from('<I',s,44)[0]; off=[struct.unpack_from('<I',s,48+4*i)[0] for i in range(k)]+[len(s)]
                for a,b in zip(off,off[1:]):
                    if s[a:a+4]==b'RESI': IM.append(('RESI',s[a+8:b]))
                    if s[a:a+4]==b'PAGE': IM.append(('PAGE',s[a+9:b]))
        o=struct.unpack_from('<I',m,o+2+12*n)[0]
IM.append(('DICT',open(dic,'rb').read()[36:]))
M=collections.Counter(); one=collections.Counter(); end=collections.defaultdict(collections.Counter)
for kind,b in IM:
    h,w=struct.unpack_from('<II',b,8); raw=bytes(24)+b; open('t.raw','wb').write(struct.pack('<III',w,h,len(raw))+raw+bytes(w*h))
    for pm in (8,1,16,32):
        x=subprocess.run([blc,'./t.raw','VERB=3','PM=%d'%pm],capture_output=True,text=True).stdout.splitlines(); e=re.search(r'end (\d+) of (\d+)',x[-1]); end[kind][(pm,e[1]==e[2])]+=1
        if pm==8:
            for l in x[:-1]:
                q=re.match(r'b(\d+) m(\d) bytes (\d+)-(\d+)',l)
                if q:
                    M[(kind,q[2])]+=1
                    if q[2]>='2': one[(q[2],raw[int(q[3])])]+=1
print(dict(M)); print('one-colour bands by (mode, byte)',dict(one)); print({k:dict(v) for k,v in end.items()})
