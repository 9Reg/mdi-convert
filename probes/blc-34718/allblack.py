"""Bands `10 0` (all black): their pixels against the converter's key, and the control: the same page with the fill of those bands white.
Every BLCR page of one file; counts only. Host (macOS tiffutil unpacks the key's G4 pages into the scratch folder, removed after each page).
usage: python3 -I -B allblack.py <blc.c> <file.mdi> <key.tif> <scratch folder>"""
import struct,subprocess,sys,os,re
src,mdi,tif,work=sys.argv[1:5]
def dirs(d):
    o=struct.unpack_from('<I',d,4)[0]
    while o:
        k=struct.unpack_from('<H',d,o)[0]; T={}
        for i in range(k):
            t,ty,c,v=struct.unpack_from('<HHII',d,o+2+12*i); T[t]=(c,v&0xffff if ty==3 and c==1 else v)
        yield T; o=struct.unpack_from('<I',d,o+2+12*k)[0]
t=open(src).read(); a='fl[y]=!w; memset(im+(long)y*P,!w,P);'; assert t.count(a)==1
open(work+'/ab_inv.c','w').write(t.replace(a,'fl[y]=0; memset(im+(long)y*P,0,P);'))   # 10 1 as it was, 10 0 drawn white
for c,o in((src,'ab_as'),(work+'/ab_inv.c','ab_inv')): subprocess.run(['cc','-O2','-w','-o',work+'/'+o,c],check=True)
def key(n,W,H):
    x,y=work+'/ab_x.tif',work+'/ab_y.tif'
    subprocess.run(['tiffutil','-extract',str(n),tif,'-out',x],check=True,capture_output=True); subprocess.run(['tiffutil','-none',x,'-out',y],check=True,capture_output=True)
    d=open(y,'rb').read(); e='<' if d[:2]==b'II' else '>'; o=struct.unpack_from(e+'I',d,4)[0]; T={}
    for i in range(struct.unpack_from(e+'H',d,o)[0]):
        q=o+2+12*i; g,ty,c=struct.unpack_from(e+'HHI',d,q); s={3:2,4:4}.get(ty,1); f=e+str(c)+{3:'H',4:'I'}.get(ty,'B')
        if ty in(3,4): T[g]=struct.unpack_from(f,d,q+8 if s*c<=4 else struct.unpack_from(e+'I',d,q+8)[0])
    assert (T[256][0],T[257][0])==(W,H) and T[259][0]==1 and T[258][0]==8 and T[277][0]==1
    b=b''.join(d[p:p+l] for p,l in zip(T[273],T[279])); os.remove(x); os.remove(y)
    assert len(b)>=W*H and set(b[:W*H])<={0,255}   # tiffutil writes 8 bits a pixel
    return bytearray((v>0)==(T[262][0]==0) for v in b[:W*H])   # 1 = black
tot=[0]*4
for n,T in enumerate(dirs(open(mdi,'rb').read())):
    d=open(mdi,'rb').read(); s=d[T[273][1]:T[273][1]+T[279][1]]
    if T[259][1]!=34718 or s[26:30]!=b'BLCR': continue
    W,H=T[256][1],T[257][1]; K=key(n,W,H); raw=work+'/ab.raw'; open(raw,'wb').write(struct.pack('<III',W,H,len(s))+s+K); R={}
    for x in('ab_as','ab_inv'):
        o=subprocess.run([work+'/'+x,raw,'VERB=3'],env={'DUMP':work+'/ab.out'},capture_output=True,text=True).stdout
        m=re.search(r'end (\d+) of (\d+)',o); B=[tuple(map(int,q)) for q in re.findall(r'^b(\d+) m(\d) bytes (\d+)-\d+ bad (\d+)',o,re.M)]
        im=open(work+'/ab.out','rb').read(); df=[i for i in range(W*H) if im[i]!=K[i]]
        R[x]=(m[1]==m[2],B,len(df),sum(1 for i in df if i%W%2 or i//W%2),sum(im[i] for i in df))
    os.remove(raw); os.remove(work+'/ab.out'); blk=[b for b,m,p,_ in R['ab_as'][1] if m>=2 and not s[p]>>5&1]
    print('page',n,W,H,'bands',len(R['ab_as'][1]),'one-colour white',sum(m>=2 for b,m,p,_ in R['ab_as'][1])-len(blk),'black',blk,
          '| ends exactly: black',R['ab_as'][0],'white',R['ab_inv'][0],'| px off the key: black',R['ab_as'][2],'(not even/even %d, black in the decode only %d)'%R['ab_as'][3:5],'white',R['ab_inv'][2])
    for b in blk:
        y0,y1=b*60,min(H,b*60+60); n0=(y1-y0)*W; k=sum(K[y0*W:y1*W]); print('   band',b,'rows',y0,y1,'px',n0,'black in key',k); tot[0]+=n0; tot[1]+=k
print('bands 10 0: px',tot[0],'black in the key',tot[1])
for x in('ab_inv.c','ab_as','ab_inv'): os.remove(work+'/'+x)
